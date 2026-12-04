//! A 2560x1440 SDR output for the supported Series X retail image (the game,
//! 1.0.2.1): the title presents at 3840x2160 on Series X, its scene drawn at
//! 2560x1440 and scaled up by its own temporal pass. With 1440p asked for
//! (`VICTORY_NATIVE_1440P=1`) the title's own settings get what Series S's
//! preset gives them, with a 2560x1440 output, and the UI memory pool and the
//! temporal scene scale are patched before the image is mapped. The SDR
//! display mode stays at stock 3840x2160, as Series S keeps it. The title then
//! makes a 1440p output, lays its UI and pause map out on the 3840x2160 size
//! they are authored for, scales them onto the 2560x1440 targets, and runs no
//! 4K pass.
//!
//! Ported from another VIctory fork (`apps/victory/src/native_1440p.rs`,
//! GPL-3.0-or-later) through the ROCKSTCHE engine, its native 1440p part and
//! the FidelityFX path at a given scale. Every field is checked against the
//! stock bytes first: another build is refused, not patched.

use anyhow::{Context, Result, ensure};
use victory_loader::PreparedImage;

/// Whether `bytes` are the stock ones whose BLAKE3 hash (hex) is `hash`.
fn same(bytes: &[u8], hash: &str) -> bool {
    blake3::hash(bytes).to_hex().as_str() == hash
}

pub(super) const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
pub(super) const WIDTH: u32 = 2560;
pub(super) const HEIGHT: u32 = 1440;
const SDR_MODE: u32 = 0x0615_c100;
const STOCK_SDR_MODE: &str = "abfb5438d8153b6a0b8d08f33f4f0066e5383925b55aacc5f669131f3f51d4cf";
const LEGACY_UI_WIDTH: u32 = 3840;
const LEGACY_UI_HEIGHT: u32 = 2160;
/// The UI memory pool's size in the UI setup at `0x247AD10`: `mov ecx,
/// 0x4000000`, the Series X value.
const UI_POOL: u32 = 0x0247_ad4a;
/// Two 3840x2160 legacy UI surfaces and two 2560x1440 UI targets (64 KiB
/// tiled RGBA8), rounded to 2 MiB: what the ROCKSTCHE engine computes.
const UI_POOL_SIZE: u32 = 0x05e0_0000;
/// The 1080p UI targets use less space. The title requires the pool's unused
/// tail to be smaller than 2 MiB, so round its 0x050a0000 use up to 2 MiB.
const UI_POOL_SIZE_1080P: u32 = 0x0520_0000;
const TEMPORAL_SCALE: u32 = 0x028f_1e7e;
/// The settings collection's copy (`0x1D70750`): its last store of the video
/// block and the `vzeroupper` after it (11 bytes).
const SETTINGS_COPY: u32 = 0x01d7_0b98;
const STOCK_SETTINGS_COPY: &str = "9d8829e6720f7624fd7004b8905ccfd6e1d9c6610ec186100f8350e091344038";
const SETTINGS_COPY_LEN: usize = 11;
/// Padding (`int3`) between two functions, inside the mapped code.
const SETTINGS_CAVE: u32 = 0x055f_f285;
const SETTINGS_CAVE_LEN: usize = 59;

fn settings_cave_bytes(width: u32, height: u32) -> Result<Vec<u8>> {
    let pair = |w: u32, h: u32| (u64::from(h) << 32 | u64::from(w)).to_le_bytes();
    let mut cave = Vec::with_capacity(SETTINGS_CAVE_LEN);
    cave.extend_from_slice(&[0xc5, 0xfe, 0x7f, 0x86, 0x38, 0x06, 0, 0]); // vmovdqu [rsi+0x638], ymm0
    cave.extend_from_slice(&[0xc6, 0x86, 0x38, 0x06, 0, 0, 0x01]); // mov byte [rsi+0x638], 1
    cave.extend_from_slice(&[0x48, 0xb8]); // mov rax, legacy size
    cave.extend_from_slice(&pair(LEGACY_UI_WIDTH, LEGACY_UI_HEIGHT));
    cave.extend_from_slice(&[0x48, 0x89, 0x86, 0x3c, 0x06, 0, 0]); // mov [rsi+0x63c], rax
    cave.extend_from_slice(&[0x48, 0xb8]); // mov rax, output size
    cave.extend_from_slice(&pair(width, height));
    cave.extend_from_slice(&[0x48, 0x89, 0x86, 0x54, 0x06, 0, 0]); // mov [rsi+0x654], rax
    cave.extend_from_slice(&[0xc5, 0xf8, 0x77]); // vzeroupper
    let back = i64::from(SETTINGS_COPY) + SETTINGS_COPY_LEN as i64 - (i64::from(SETTINGS_CAVE) + cave.len() as i64 + 5);
    cave.push(0xe9); // jmp back
    cave.extend_from_slice(&i32::try_from(back)?.to_le_bytes());
    ensure!(cave.len() <= SETTINGS_CAVE_LEN, "settings cave code too long");
    Ok(cave)
}

fn settings_copy_bytes() -> Result<[u8; SETTINGS_COPY_LEN]> {
    let mut site = [0x90; SETTINGS_COPY_LEN];
    site[0] = 0xe9;
    let to = i64::from(SETTINGS_CAVE) - (i64::from(SETTINGS_COPY) + 5);
    site[1..5].copy_from_slice(&i32::try_from(to)?.to_le_bytes());
    Ok(site)
}

/// Patches `image` for a 2560x1440 output with the scene drawn at 2560x1440.
pub(super) fn prepare(image: &mut PreparedImage) -> Result<()> {
    prepare_output(image, WIDTH, HEIGHT)
}

/// Draws the scene at the requested output size while retaining the legacy UI layout.
pub(super) fn prepare_output(image: &mut PreparedImage, width: u32, height: u32) -> Result<()> {
    ensure!(
        image.original_hash.to_hex().as_str() == RETAIL_BUILD,
        "native output is only known for the retail build {RETAIL_BUILD}"
    );
    ensure!(same(&field::<16>(image, SDR_MODE)?[..], STOCK_SDR_MODE), "unexpected Series X SDR mode");
    let pool = field::<5>(image, UI_POOL)?;
    ensure!(*pool == [0xb9, 0, 0, 0, 4], "unexpected Series X UI pool size");
    let pool_size = if (width, height) == (1920, 1080) {
        UI_POOL_SIZE_1080P
    } else {
        UI_POOL_SIZE
    };
    pool[1..].copy_from_slice(&pool_size.to_le_bytes());
    let site = field::<SETTINGS_COPY_LEN>(image, SETTINGS_COPY)?;
    ensure!(same(&site[..], STOCK_SETTINGS_COPY), "unexpected settings copy");
    let cave = field::<SETTINGS_CAVE_LEN>(image, SETTINGS_CAVE)?;
    ensure!(cave.iter().all(|b| *b == 0xcc), "settings cave is not free padding");
    let code = settings_cave_bytes(width, height)?;
    cave[..code.len()].copy_from_slice(&code);
    *field::<SETTINGS_COPY_LEN>(image, SETTINGS_COPY)? = settings_copy_bytes()?;
    let scale = field::<4>(image, TEMPORAL_SCALE)?;
    ensure!(*scale == (2.0f32 / 3.0).to_le_bytes(), "unexpected Series X temporal scene scale");
    *scale = 1.0f32.to_le_bytes();
    Ok(())
}

const RENDERER_SELECTION: u32 = 0x007e_9421;
const STOCK_RENDERER_SELECTION: &str = "f0633abf37df17124108b1e37be64645bd4b2412b0524c2f89334f22bd948464";
const UPSCALER_SIZING: u32 = 0x028e_f69a;
const STOCK_UPSCALER_SIZING: &str = "2ae2ac102d12ca003cb218413ef018e4dba68fc2003654a30c1743e13a820ffd";
const NATIVE_LOAD: u32 = 0x028e_f6a8;
const STOCK_NATIVE_LOAD: &str = "2579c24601d173b086a8136edf54ffd82720e6bf186f9139274bb09a45ddadf5";
const SCALED_LOAD: u32 = 0x028e_f6b2;
const STOCK_SCALED_LOAD: &str = "e218882c95d2e16163a409d55b3451519414eb87c4d6220785dc09852d4e14f4";
const UPSCALER_SCALE: u32 = 0x0615_d95c;

/// The title renders through its FidelityFX path (renderer 7) with the scene
/// at `scale` of the output, FidelityFX quality mode `ffx_mode`; after
/// [`prepare`] the output is 1440p, so the PC FSR scales the scene to it.
pub(super) fn prepare_upscaler(image: &mut PreparedImage, ffx_mode: u8, scale: f32) -> Result<()> {
    ensure!(
        image.original_hash.to_hex().as_str() == RETAIL_BUILD,
        "the upscaler path is only known for the retail build {RETAIL_BUILD}"
    );
    ensure!(same(&field::<8>(image, RENDERER_SELECTION)?[..], STOCK_RENDERER_SELECTION), "unexpected renderer selection");
    ensure!(same(&field::<14>(image, UPSCALER_SIZING)?[..], STOCK_UPSCALER_SIZING), "unexpected upscaler render size selection");
    ensure!(same(&field::<10>(image, NATIVE_LOAD)?[..], STOCK_NATIVE_LOAD), "unexpected upscaler native scale load");
    ensure!(same(&field::<8>(image, SCALED_LOAD)?[..], STOCK_SCALED_LOAD), "unexpected upscaler scaled load");
    ensure!(*field::<4>(image, UPSCALER_SCALE)? == (2.0f32 / 3.0).to_le_bytes(), "unexpected upscaler scale");
    *field::<8>(image, RENDERER_SELECTION)? = [0xb8, 7, 0, 0, 0, 0x90, 0x90, 0x90];
    *field::<14>(image, UPSCALER_SIZING)? = [0xb8, ffx_mode, 0, 0, 0, 0x41, 0x89, 0x86, 0x90, 0, 0, 0, 0xeb, 0x0a];
    if scale != 2.0 / 3.0 {
        let literal = NATIVE_LOAD + 4;
        *field::<4>(image, literal)? = scale.to_le_bytes();
        let displacement = literal as i32 - (SCALED_LOAD as i32 + 8);
        *field::<4>(image, SCALED_LOAD + 4)? = displacement.to_le_bytes();
    }
    *field::<4>(image, TEMPORAL_SCALE)? = scale.to_le_bytes();
    Ok(())
}

fn field<const N: usize>(image: &mut PreparedImage, rva: u32) -> Result<&mut [u8; N]> {
    let offset = image.info.rva_to_file_offset(rva).context("display profile field missing")? as usize;
    image
        .bytes
        .get_mut(offset..offset + N)
        .context("incomplete display profile field")?
        .try_into()
        .context("invalid display profile field length")
}
