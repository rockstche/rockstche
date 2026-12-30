//! Adapted from another port of the same code, GPL-3 (see ORIGENS.md).
//!
//! The screen effects left out at the settings' request (each kept unless asked): the
//! composite's vignette (the `F10` `vignette` row, `ROCKSTCHE_VIGNETTE=0`), the screen gradient
//! behind the dark screen edges (`dark_edges`, `ROCKSTCHE_DARK_EDGES=0`; in the composite and in the
//! local-exposure grid's copy of it together), depth of field (`depth_of_field`,
//! `ROCKSTCHE_DEPTH_OF_FIELD=0`: the circle of confusion each depth of field program works out is
//! made 0), and heat haze (`heat_haze`, `ROCKSTCHE_HEAT_HAZE=0`: takes the built-in zero-heat-haze
//! skip path in `PS_EarlyComposite_HeatHaze_*` and `CS_*ApplyDiffusionInScattering_HeatHaze`
//! while keeping atmospheric in-scattering intact). `rockstche-gpu`'s `shader_cache` takes them
//! from the settings and sets them around each translation ([`with_postfx_strips`]).
//!
//! The console code is patched before translation, and only where a program has exactly the
//! shape looked for; any other is left as it is.

use super::Container;
use crate::dxbc::FourCC;
use crate::gfx10::{self, Fields, Operand};
use crate::native::{HwStage, NativeProgram};

/// Which effects a translation leaves out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Strips {
    pub vignette: bool,
    pub gradient: bool,
    pub dof: bool,
    pub heat_haze: bool,
    // rr-raw:begin
    // added:begin
    pub film_grain: bool,
    /// The sun's shadow traced at half a ray a pixel at least ([`shadow_rate`]).
    pub sun_shadow_half: bool,
    /// The same, at a whole ray a pixel everywhere.
    pub sun_shadow_full: bool,
    // added:end
    // rr-raw:end
}

impl Strips {
    pub fn any(self) -> bool {
        self != Strips::default()
    }
}

thread_local! {
    /// What this thread's translations leave out.
    static STRIPS: std::cell::Cell<Strips> = const {
        std::cell::Cell::new(Strips {
            vignette: false,
            gradient: false,
            dof: false,
            heat_haze: false,
            // rr-raw:begin
            // added:begin
            film_grain: false,
            sun_shadow_half: false,
            sun_shadow_full: false,
            // added:end
            // rr-raw:end
        })
    };
}

/// `s_cbranch_scc1 +83` and the `s_branch +83` that replaces it.
const GUARD: u32 = 0xbf85_0053;
const ALWAYS: u32 = 0xbf82_0053;

/// Runs `f` with `strips` left out of what it translates. The strips before
/// are put back when `f` returns or unwinds.
pub fn with_postfx_strips<R>(strips: Strips, f: impl FnOnce() -> R) -> R {
    struct Restore(Strips);
    impl Drop for Restore {
        fn drop(&mut self) {
            STRIPS.set(self.0);
        }
    }
    let _restore = Restore(STRIPS.replace(strips));
    f()
}

/// The vignette's guard (`PS_Composite*` and `PS_LateComposite` share an
/// inline `ApplyVignette` block behind one constant): `s_buffer_load_dwordx4 s[d:d+3], _, 544` ; `s_waitcnt` ;
/// `s_cmp_eq_u32 s[d+3], 0` ; `s_cbranch_scc1 +83`. The branch's byte offset.
fn vignette_branch(native: &NativeProgram) -> Option<(usize, u32)> {
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    insns.windows(4).find_map(|w| {
        let [load, wait, cmp, branch] = w else {
            return None;
        };
        if load.name() != Some("s_buffer_load_dwordx4")
            || wait.name() != Some("s_waitcnt")
            || cmp.name() != Some("s_cmp_eq_u32")
            || branch.name() != Some("s_cbranch_scc1")
            || branch.words.first().copied() != Some(GUARD)
        {
            return None;
        }
        let Fields::Smem {
            data: Some(Operand::Scalar { code: d, dwords: 4 }),
            offset: 544,
            ..
        } = load.fields(native.wave64)
        else {
            return None;
        };
        let Fields::Sop { src, .. } = cmp.fields(native.wave64) else {
            return None;
        };
        let weight = [
            Operand::Scalar {
                code: d.saturating_add(3),
                dwords: 1,
            },
            Operand::Const(128),
        ];
        (src.as_slice() == weight).then_some((branch.offset, ALWAYS))
    })
}

/// Adapted from another port of the same code, GPL-3 (see ORIGENS.md). In
/// `PS_Composite*_97148495` a colour from top to bottom (constants from 0x290, sixteen dwords;
/// lerps on the pixel's height, `v_fmac_f32 g, x, v5`) and one from left to right (from 0x2d0;
/// lerps on its width, `..., v4`) are made at the pixel's place, and before the first
/// `s_cbranch_scc1` after the second load the scene's colour is multiplied by both, a channel
/// at a time, in six one-word `v_mul_legacy_f32` (in a row in some variants, among other
/// instructions in others): `a = gv * c` (`gv` last written by a lerp on v5, `c` not) and `a' =
/// a * gh` (`a` last written by one of those, `gh` by a lerp on v4). Returns the six
/// instructions' byte offsets and their replacements, the same multiplies by 1.0 (`a = 1.0 *
/// c`, `a' = 1.0 * a`), so the colour goes on unchanged. Anything else (not three of each, a
/// product taken twice) is left alone.
fn find_postfx_gradient_muls(native: &NativeProgram) -> Option<[(usize, u32); 6]> {
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let load16 = |i: &gfx10::Instruction, at: i32| {
        i.name() == Some("s_buffer_load_dwordx16")
            && matches!(i.fields(native.wave64), Fields::Smem { data: Some(Operand::Scalar { dwords: 16, .. }), offset, .. } if offset == at)
    };
    let start = insns.iter().position(|i| load16(i, 0x290))?;
    let horizontal = start + insns[start..].iter().position(|i| load16(i, 0x2d0))?;
    let end = horizontal
        + insns[horizontal..]
            .iter()
            .position(|i| i.name() == Some("s_cbranch_scc1"))?;
    let last_writer = |k: usize, r: u32| (start..k).rev().find(|&j| writes_vgpr(&insns[j], r));
    let lerp_on = |k: usize, r: u32, uv: u32| {
        last_writer(k, r).is_some_and(|j| matches!(insns[j].words.as_slice(), &[w] if w >> 25 == 0x2b && (w >> 9) & 0xff == uv))
    };
    // (vdst, vsrc1, src0 as a VGPR) of a one-word VOP2 v_mul_legacy_f32.
    let mul = |i: &gfx10::Instruction| -> Option<(u32, u32, u32)> {
        let &[w] = i.words.as_slice() else {
            return None;
        };
        let src0 = w & 0x1ff;
        (i.name() == Some("v_mul_legacy_f32") && w >> 25 == 0x07 && src0 >= 256)
            .then(|| ((w >> 17) & 0xff, (w >> 9) & 0xff, src0 - 256))
    };
    let mut firsts: Vec<(usize, u32, u32)> = Vec::new();
    let mut seconds: Vec<(usize, u32, u32, usize)> = Vec::new();
    for k in horizontal..end {
        let Some((d, s1, s0)) = mul(&insns[k]) else {
            continue;
        };
        let pair = [(s0, s1), (s1, s0)];
        if let Some(&(_, c)) = pair
            .iter()
            .find(|&&(g, c)| lerp_on(k, g, 5) && !lerp_on(k, c, 5))
        {
            firsts.push((k, d, c));
        } else if let Some((a, j)) = pair.iter().find_map(|&(a, h)| {
            let j = last_writer(k, a)?;
            (lerp_on(k, h, 4) && firsts.iter().any(|f| f.0 == j)).then_some((a, j))
        }) {
            seconds.push((k, d, a, j));
        }
    }
    if firsts.len() != 3 || seconds.len() != 3 {
        return None;
    }
    let mut paired: Vec<usize> = seconds.iter().map(|s| s.3).collect();
    paired.sort_unstable();
    paired.dedup();
    if paired.len() != 3 {
        return None;
    }
    const ONE: u32 = 0xf2; // the inline constant 1.0
    let op = |vdst: u32, vsrc1: u32| 0x0e00_0000 | (vdst << 17) | (vsrc1 << 9) | ONE;
    let mut out = [(0, 0); 6];
    for (n, (k, d, src)) in firsts
        .iter()
        .copied()
        .chain(seconds.iter().map(|&(k, d, a, _)| (k, d, a)))
        .enumerate()
    {
        out[n] = (insns[k].offset, op(d, src));
    }
    Some(out)
}

/// The local-exposure grid's copy of the screen gradient: the PostFX
/// composite picks its local exposure out of a bilateral grid by the
/// brightness of its colour after the gradient, and
/// `BilateralGrid:CS_ComputeLuminanceBilateralGrid_fd055897` builds that grid
/// from the scene multiplied by the same gradient (worked out again from the
/// same constants and lerped on the pixel's place). With the gradient taken
/// out of the composite alone the brightness looked up is not the one the
/// grid was built from: blocks of the grid's size, lighter or darker, show
/// wherever bright and dark meet (the sky at trees, poles, clouds and the
/// sun; seen 2026-11-30). So it is taken out here too: three
/// `v_mul_legacy_f32 a = g * c` (`c` last written by an image sample, `g` by
/// a one-word `v_fmac_f32` lerp on one register) and three `a' = a * h` (`a`
/// one of those products, `h` a lerp on another register) in the program,
/// made multiplies by 1.0 as in [`find_postfx_gradient_muls`]. Anything else
/// is left alone.
fn find_grid_gradient_muls(native: &NativeProgram) -> Option<[(usize, u32); 6]> {
    if native.stage != HwStage::Cs {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let last_writer = |k: usize, r: u32| (0..k).rev().find(|&j| writes_vgpr(&insns[j], r));
    // The register a one-word `v_fmac_f32` that last wrote `r` lerps on.
    let lerp_on = |k: usize, r: u32| {
        last_writer(k, r).and_then(|j| match insns[j].words.as_slice() {
            &[w] if w >> 25 == 0x2b => Some((w >> 9) & 0xff),
            _ => None,
        })
    };
    let sampled = |k: usize, r: u32| {
        last_writer(k, r).is_some_and(|j| insns[j].words.first().is_some_and(|w| w >> 26 == 0x3c))
    };
    let mul = |i: &gfx10::Instruction| -> Option<(u32, u32, u32)> {
        let &[w] = i.words.as_slice() else {
            return None;
        };
        let src0 = w & 0x1ff;
        (i.name() == Some("v_mul_legacy_f32") && w >> 25 == 0x07 && src0 >= 256)
            .then(|| ((w >> 17) & 0xff, (w >> 9) & 0xff, src0 - 256))
    };
    // (index, vdst, colour, lerp register) and (index, vdst, product, its first's index, lerp register).
    let mut firsts: Vec<(usize, u32, u32, u32)> = Vec::new();
    let mut seconds: Vec<(usize, u32, u32, usize, u32)> = Vec::new();
    for k in 0..insns.len() {
        let Some((d, s1, s0)) = mul(&insns[k]) else {
            continue;
        };
        let pair = [(s0, s1), (s1, s0)];
        if let Some((c, x)) = pair
            .iter()
            .find_map(|&(g, c)| Some((c, lerp_on(k, g).filter(|_| sampled(k, c))?)))
        {
            firsts.push((k, d, c, x));
        } else if let Some((a, j, y)) = pair.iter().find_map(|&(a, h)| {
            let j = last_writer(k, a)?;
            firsts.iter().any(|f| f.0 == j).then_some(())?;
            Some((a, j, lerp_on(k, h)?))
        }) {
            seconds.push((k, d, a, j, y));
        }
    }
    if firsts.len() != 3 || seconds.len() != 3 {
        return None;
    }
    let (x, y) = (firsts[0].3, seconds[0].4);
    if x == y || firsts.iter().any(|f| f.3 != x) || seconds.iter().any(|s| s.4 != y) {
        return None;
    }
    let mut paired: Vec<usize> = seconds.iter().map(|s| s.3).collect();
    paired.sort_unstable();
    paired.dedup();
    if paired.len() != 3 {
        return None;
    }
    const ONE: u32 = 0xf2; // the inline constant 1.0
    let op = |vdst: u32, vsrc1: u32| 0x0e00_0000 | (vdst << 17) | (vsrc1 << 9) | ONE;
    let mut out = [(0, 0); 6];
    for (n, (k, d, src)) in firsts
        .iter()
        .map(|&(k, d, c, _)| (k, d, c))
        .chain(seconds.iter().map(|&(k, d, a, _, _)| (k, d, a)))
        .enumerate()
    {
        out[n] = (insns[k].offset, op(d, src));
    }
    Some(out)
}

/// Whether `i` may write VGPR `r` (by encoding; memory loads counted as
/// writing four registers, so that a doubt never makes a match).
fn writes_vgpr(i: &gfx10::Instruction, r: u32) -> bool {
    let Some(&w) = i.words.first() else {
        return false;
    };
    let w1 = i.words.get(1).copied().unwrap_or(0);
    let span = |base: u32, n: u32| (base..base + n).contains(&r);
    if w >> 31 == 0 {
        // VOP2, VOP1 (0x3f; v_readfirstlane writes an SGPR), VOPC (0x3e: VCC).
        return match w >> 25 {
            0x3e => false,
            0x3f => (w >> 9) & 0xff != 2 && (w >> 17) & 0xff == r,
            _ => (w >> 17) & 0xff == r,
        };
    }
    match w >> 26 {
        0x35 => (w >> 16) & 0x3ff >= 0x100 && w & 0xff == r, // VOP3 (compares write SGPRs)
        0x33 => w & 0xff == r,                               // VOP3P
        0x32 => (w >> 18) & 0xff == r,                       // VINTRP
        0x3c => span((w1 >> 8) & 0xff, ((w >> 8) & 0xf).count_ones().max(1)), // MIMG
        0x38 => span((w1 >> 8) & 0xff, 4),                   // MUBUF / MTBUF
        0x36 | 0x37 => span(w1 >> 24, 4),                    // DS, FLAT / GLOBAL
        _ => false,
    }
}

/// The gradient multiplies [`apply`] makes into multiplies by 1.0
/// in `native`: the composite's or the grid's.
fn gradient_muls(native: &NativeProgram) -> Option<[(usize, u32); 6]> {
    find_postfx_gradient_muls(native).or_else(|| find_grid_gradient_muls(native))
}

/// Depth of field (`ROCKSTCHE_DEPTH_OF_FIELD=0`): the programs that need a pixel's
/// circle of confusion work it out inline and end with a clamp to 23 pixels,
/// `v_med3_f32 coc, x, low, 23.0`, `low` being -23.0 (`s_mov_b32 low, -23.0`
/// earlier) or, where one side only is wanted, 0. Each such clamp becomes
/// `v_mov_b32 coc, 0` and two `s_nop` (the same three dwords): everything is
/// in focus. The branches that skip the sum already give 0. Seen in
/// `PS_CopyColorAndCoC`, `PS_DownsampleColorAndCoC`, the tile
/// classifications, the `DOFAware` temporal resolves and some composites.
fn dof_clamps(native: &NativeProgram) -> Vec<(usize, u32)> {
    const MAX: u32 = 0x41b8_0000; // 23.0
    const MIN: u32 = 0xc1b8_0000; // -23.0
    const LITERAL: u32 = 0xff;
    const ZERO: u32 = 0x80; // the inline constant 0
    const NOP: u32 = 0xbf80_0000;
    if !matches!(native.stage, HwStage::Ps | HwStage::Cs) {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    let mut lows: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for i in &insns {
        match *i.words.as_slice() {
            // s_mov_b32 s<d>, -23.0
            [w, MIN] if w & 0xff80_ffff == 0xbe80_03ff => lows.push((w >> 16) & 0x7f),
            // v_med3_f32, no abs, clamp or output modifiers
            [w0, w1, MAX] if w0 >> 8 == 0x00d5_5700 && w1 >> 27 == 0 => {
                let (low, high) = ((w1 >> 9) & 0x1ff, (w1 >> 18) & 0x1ff);
                if high == LITERAL && (low == ZERO || lows.contains(&low)) {
                    let mov = 0x7e00_0200 | ((w0 & 0xff) << 17) | ZERO;
                    out.extend([(i.offset, mov), (i.offset + 4, NOP), (i.offset + 8, NOP)]);
                }
            }
            _ => {}
        }
    }
    out
}

/// Heat haze (`ROCKSTCHE_HEAT_HAZE=0`) in `PS_EarlyComposite_HeatHaze_*`: the
/// four early-composite variants (`Simple`, `Double`, and their `Downsample`
/// counterparts) test the heat-haze intensity constants at CB offset `0x118`,
/// preload the undistorted `(uv.x, uv.y)` into the export VGPRs, and guard
/// the entire 8-sample spherical-noise UV distortion block with
/// `s_cbranch_vccnz +rel16`. Turning that conditional branch into an
/// unconditional `s_branch +rel16` takes the shader's own built-in no-haze
/// fast path, exporting clean undistorted UVs while leaving the rest of the
/// early composite intact.
fn early_composite_heat_haze_branch(native: &NativeProgram) -> Option<(usize, u32)> {
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    insns.windows(11).find_map(|w| {
        let [load, wait, or, cmp, csel, mov_f, vcmp, mov_y, mov_x, andn2, branch] = w else {
            return None;
        };
        if load.name() != Some("s_buffer_load_dwordx2")
            || wait.name() != Some("s_waitcnt")
            || or.name() != Some("s_or_b32")
            || cmp.name() != Some("s_cmp_lg_u32")
            || csel.name() != Some("s_cselect_b32")
            || mov_f.name() != Some("v_mov_b32")
            || vcmp.name() != Some("v_cmp_eq_u32")
            || mov_y.name() != Some("v_mov_b32")
            || mov_x.name() != Some("v_mov_b32")
            || andn2.name() != Some("s_andn2_b64")
            || branch.name() != Some("s_cbranch_vccnz")
        {
            return None;
        }
        let Fields::Smem {
            data: Some(Operand::Scalar { dwords: 2, .. }),
            offset: 0x118,
            ..
        } = load.fields(native.wave64)
        else {
            return None;
        };
        let &[word] = branch.words.as_slice() else {
            return None;
        };
        let rel = word & 0xffff;
        if word >> 16 != 0xbf87 || rel == 0 || rel >= 0x8000 {
            return None;
        }
        Some((branch.offset, 0xbf82_0000 | rel))
    })
}

/// Heat haze (`ROCKSTCHE_HEAT_HAZE=0`) in `CS_ApplyDiffusionInScattering_HeatHaze`
/// and `CS_IndirectApplyDiffusionInScattering_HeatHaze`: both compute shaders
/// split lanes into a "no heat haze" `if` branch (`v_mov_b32 v<h>, 0;
/// s_waitcnt vmcnt(0)`) and a heat-haze `else` branch (`s_andn2_b64 exec,
/// s[save], exec; s_cbranch_execz +rel`) containing the 6-sample spherical
/// noise distortion guarded by the `1e-5` (`0x3727c5ac`) amplitude threshold,
/// followed by the atmospheric sky/in-scattering pass. Making every active
/// lane take the `if` branch (`s_and_saveexec_b64 s[d:d+1], vcc` ->
/// `s_mov_b64 s[d:d+1], exec`, or `v_cmpx_eq_u32 exec, 0, v<m>` -> `s_nop`)
/// zeros the haze factor, skips the entire heat-haze distortion & motion
/// perturbation block, preserves `vcc`, and leaves sky/atmosphere scattering
/// untouched.
fn scattering_heat_haze_guard(native: &NativeProgram) -> Option<(usize, u32)> {
    const THRESHOLD: u32 = 0x3727_c5ac; // 1e-5f heat-haze amplitude threshold
    const NOP: u32 = 0xbf80_0000;
    if native.stage != HwStage::Cs {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let has_threshold = insns.iter().any(|i| {
        i.name() == Some("v_cmpx_lt_f32") && matches!(i.words.as_slice(), [_, THRESHOLD])
    });
    if !has_threshold {
        return None;
    }
    insns.windows(6).find_map(|w| {
        let [guard, skip_if, zero, wait, flip, skip_else] = w else {
            return None;
        };
        if skip_if.name() != Some("s_cbranch_execz")
            || skip_if.words.first().copied() != Some(0xbf88_0002)
            || zero.name() != Some("v_mov_b32")
            || !matches!(zero.words.as_slice(), &[z] if z & 0xfe01_ffff == 0x7e00_0280)
            || wait.name() != Some("s_waitcnt")
            || flip.name() != Some("s_andn2_b64")
            || skip_else.name() != Some("s_cbranch_execz")
        {
            return None;
        }
        let &[else_w] = skip_else.words.as_slice() else {
            return None;
        };
        let rel = else_w & 0xffff;
        if else_w >> 16 != 0xbf88 || rel < 0x100 || rel >= 0x8000 {
            return None;
        }
        let &[gw] = guard.words.as_slice() else {
            return None;
        };
        if guard.name() == Some("s_and_saveexec_b64") && gw & 0xff80_ffff == 0xbe80_246a {
            let sdst = (gw >> 16) & 0x7f;
            // s_mov_b64 s[sdst:sdst+1], exec (preserves vcc and keeps all active lanes in `if`)
            return Some((guard.offset, 0xbe80_047e | (sdst << 16)));
        }
        if guard.name() == Some("v_cmpx_eq_u32") && gw & 0xfffe_00ff == 0x7da4_0080 {
            // exec already equals the saved mask (from the prior s_mov_b64 s[save], exec)
            return Some((guard.offset, NOP));
        }
        None
    })
}

/// Heat haze patch for either early-composite pixel shaders or atmospheric
/// scattering compute shaders.
fn heat_haze_patch(native: &NativeProgram) -> Option<(usize, u32)> {
    early_composite_heat_haze_branch(native).or_else(|| scattering_heat_haze_guard(native))
}

// rr-raw:begin
// added:begin
/// Film grain (`ROCKSTCHE_FILM_GRAIN=0`) in `PS_CompositeNoise*`: the final
/// composite of a scene whose timecycle asks for grain samples a noise
/// picture stretched over the screen (its coordinates times 1.6 and 0.9,
/// moved every frame), takes 0.5 from it and adds that, times the light and
/// the timecycle's strength, to the pixel's colour before the tonemap. The
/// `v_add_f32 n, -0.5, n` behind the `image_sample n, dmask:0x8` becomes
/// `v_mov_b32 n, 0`: the colour goes on as `PS_Composite*`, the same program
/// without grain, has it.
fn film_grain_offset(native: &NativeProgram) -> Option<(usize, u32)> {
    const SCALE_X: u32 = 0x3fcc_cccd; // 1.6
    const SCALE_Y: u32 = 0x3f66_6666; // 0.9
    const MINUS_HALF: u32 = 0xf1; // the inline constant -0.5
    const ZERO: u32 = 0x80; // the inline constant 0
    const NEAR: usize = 32;
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let scaled = |from: &[gfx10::Instruction], by: u32| {
        from.iter()
            .any(|i| i.name() == Some("v_mul_legacy_f32") && i.words.get(1) == Some(&by))
    };
    let mut found = insns.iter().enumerate().filter_map(|(k, sample)| {
        // image_sample, dmask 0x8, 2D: one channel (alpha) into v<n>.
        let &[w0, w1] = sample.words.as_slice() else {
            return None;
        };
        if sample.name() != Some("image_sample") || (w0 >> 8) & 0xf != 0x8 || (w0 >> 3) & 0x7 != 1 {
            return None;
        }
        let n = (w1 >> 8) & 0xff;
        let before = &insns[k.saturating_sub(NEAR)..k];
        if !scaled(before, SCALE_X) || !scaled(before, SCALE_Y) {
            return None;
        }
        // v_add_f32 v<n>, -0.5, v<n>, the first to write v<n>.
        let next = insns[k + 1..].iter().take(4).find(|i| writes_vgpr(i, n))?;
        let add = 0x0600_0000 | n << 17 | n << 9 | MINUS_HALF;
        (next.words.as_slice() == [add]).then_some((next.offset, 0x7e00_0200 | n << 17 | ZERO))
    });
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

/// The rate of the sun's traced shadow. Each 16x16 tile of the picture carries a level in bits 4
/// and 5: a ray for every pixel (0), every 2nd (1), 4th (2) or 8th (3), the others keeping what
/// they had. `CS_ShadowTileClassify` picks it by how much of the sun is left through the air at
/// the tile's distance, `CS_ShadowTileBalanceRTCost` raises it by what the sun is worth there. So
/// the shadow under a car some way off is whole again only every 4 to 8 frames: it stands still,
/// then jumps. The words are the levels each program gives, by offset, as stored; `half` keeps
/// level 1 as the cheapest, `full` gives level 0 alone.
const SHADOW_RATES: [(&[u8], usize, &[(usize, u32, u32, u32)]); 2] = [
    (
        b"CS_ShadowTileClassify",
        0x2a8c,
        &[
            (0x2990, 0x0001_2080, 0x0001_2080, 0x0001_0080), // v_cndmask_b32 v3, 0, 16
            (0x29a8, 0x0001_4080, 0x0001_2080, 0x0001_0080), // v_cndmask_b32 v8, 0, 32
            (0x2a50, 0x0001_6080, 0x0001_2080, 0x0001_0080), // v_cndmask_b32 v3, 0, 48
            (0x2a58, 0x01a9_2080, 0x01a9_2080, 0x01a9_0080), // v_cndmask_b32 v2, 0, 16
        ],
    ),
    (
        b"CS_ShadowTileBalanceRTCost",
        0x2cd4,
        &[
            (0x2ca0, 0x3800_0690, 0x3800_0690, 0x3800_0680), // v_or_b32 v0, 16, v3
            (0x2cb4, 0x3802_00a0, 0x3802_0090, 0x3802_0080), // v_or_b32 v1, 32, v0
        ],
    ),
];

/// The words of [`SHADOW_RATES`] for `native`, when it is one of the two to the last of them.
fn shadow_rate(native: &NativeProgram, full: bool) -> Option<Vec<(usize, u32)>> {
    if native.stage != HwStage::Cs {
        return None;
    }
    let word = |at: usize| native.code.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    SHADOW_RATES.iter().find_map(|&(_, end, words)| {
        (word(end - 4) == Some(0xbf81_0000) && words.iter().all(|&(at, was, ..)| word(at) == Some(was)))
            .then(|| words.iter().map(|&(at, _, half, whole)| (at, if full { whole } else { half })).collect())
    })
}

/// The dither over the finished picture, left out with the film grain. `PS_Composite*` adds
/// `(2 n - 1) / 255` to the colour, n a blue-noise picture's pixel, another one every frame,
/// into a 10-bit target; `PS_CopyDithering` then adds the same n the same way to make 8 bits of
/// it: 2 levels up or down in all, on every pixel, where half a level is all that hides the
/// steps. The `v_fma_f32 v, n, 2.0, -1.0` behind the load of the strength (byte 0x180 of the
/// constants, 0x18c in the copy) becomes `n * 1.0 - 0.5` in the first and 0 in the second.
fn dither_offset(native: &NativeProgram) -> Option<(usize, u32)> {
    const AT_COMPOSITE: u32 = 0xfa00_0180;
    const AT_COPY: u32 = 0xfa00_018c;
    // The operand word of v_fma_f32 without the register of n: sources 1 and 2.
    const WHOLE: u32 = 0xf3 << 18 | 0xf4 << 9; // 2.0, -1.0
    const HALF: u32 = 0xf1 << 18 | 0xf2 << 9; // 1.0, -0.5
    const NONE: u32 = 0x80 << 18 | 0x80 << 9; // 0, 0
    const NEAR: usize = 24;
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let mut found = insns.iter().enumerate().filter_map(|(k, load)| {
        let now = match (load.name(), load.words.get(1)) {
            (Some("s_buffer_load_dwordx4"), Some(&AT_COMPOSITE)) => HALF,
            (Some("s_buffer_load_dword"), Some(&AT_COPY)) => NONE,
            _ => return None,
        };
        let noise = insns[k + 1..].iter().take(NEAR).find(|i| {
            i.name() == Some("v_fma_f32") && i.words.get(1).is_some_and(|w| w & !0x1ff == WHOLE)
        })?;
        Some((noise.offset + 4, now | noise.words[1] & 0x1ff))
    });
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

/// `CS_DepthProcessingHBO`, the one program that moves the depth by the material's height.
const HEIGHT_LEN: usize = 7_424;
const HEIGHT_FNV: u64 = 0x7c6d_ae8c_1b0c_607b;

/// The ordered dither of the material's height, left out with the film grain. The height is 8
/// bits in the G-buffer, dithered by a level or two so its steps do not show; the program above
/// moves the depth by it, and the contact shadows marched on that depth take the dither for
/// relief: one lit pixel in ten or twenty of a smooth sign or a car's paint loses half its
/// light, others the next frame. Where the program waits for its four samples of a 2x2 quad
/// (0x118) it now goes by the free words after its end: each height gives up its difference
/// from the quad's mean, 2.5 levels at most. Real relief, above that, stays.
///
/// v14, v20 and v21 are written before they are read from 0x11c on (0x11c, 0x12c, 0x124).
fn height_words() -> Vec<(usize, u32)> {
    const WAIT_AT: usize = 0x118;
    const FREE_AT: usize = 0x1c3c;
    const LEVELS: f32 = 2.5 / 255.0;
    let v = |r: u32| 0x100 | r;
    let vop2 = |op: u32, d: u32, a: u32, b: u32| op << 25 | d << 17 | b << 9 | a;
    let (add, sub, mul) = (0x03, 0x04, 0x08);
    let branch = |from: usize, to: usize| {
        let words = (to as i64 - from as i64 - 4) / 4;
        0xbf82_0000 | u32::from(words as i16 as u16)
    };
    let mut code = vec![
        0xbf8c_3f70,                 // s_waitcnt vmcnt(0)
        vop2(add, 14, v(36), 37),    // v14 = v36 + v37
        vop2(add, 20, v(38), 39),    // v20 = v38 + v39
        vop2(add, 14, v(14), 20),    // v14 = v14 + v20
        vop2(mul, 14, 0xff, 14),     // v14 = 0.25 * v14, the quad's mean
        0.25f32.to_bits(),
        0x7e00_0200 | 21 << 17 | 0xff, // v21 = the most taken off
        LEVELS.to_bits(),
    ];
    for h in 36..40 {
        code.extend([
            vop2(sub, 20, v(h), 14),                               // v20 = h - mean
            0xd557_0000 | 20,                                      // v20 = med3(v20, -v21, v21)
            1 << 30 | v(21) << 18 | v(21) << 9 | v(20),
            vop2(sub, h, v(h), 20),                                // h = h - v20
        ]);
    }
    code.push(branch(FREE_AT + 4 * code.len(), WAIT_AT + 4));
    let mut out = vec![(WAIT_AT, branch(WAIT_AT, FREE_AT))];
    out.extend(code.into_iter().enumerate().map(|(k, w)| (FREE_AT + 4 * k, w)));
    out
}

/// [`height_words`] for that program, with the words of the code rules it has
/// ([`super::by_hash`]): keyed by the code as stored, they do not apply to the changed one.
fn height_dither(native: &NativeProgram) -> Option<Vec<(usize, u32)>> {
    let code = &native.code;
    if native.stage != HwStage::Cs
        || code.len() != HEIGHT_LEN
        || super::by_hash::code_key(code) != HEIGHT_FNV
    {
        return None;
    }
    let mut out = height_words();
    for rule in super::by_hash::code_rules(code) {
        out.extend((rule.from..rule.to).step_by(4).zip(rule.words.iter().copied()));
    }
    Some(out)
}

/// A tiled shadow program whose contact march is averaged with the lanes around it
/// ([`contact_words`]): its code, and the places in it.
struct Contact {
    len: usize,
    fnv: u64,
    /// A `v_nop` every lane inside the target passes before the lanes part.
    nop: usize,
    /// The two places (one per path) with `s_load_dwordx4 s[0:3], s[4:5], 0x880`, before the first
    /// step of the march and behind every other use of `start`, the pixel's start.
    first: [usize; 2],
    start: u32,
    /// Where the march of each path begins: the registers of its v and of its depth.
    from: [[u32; 2]; 2],
    /// `s_load_dwordx4 s[0:3], ..., 0x80`: the target's size, its 1 / height at 0x50.
    size: u32,
    /// The two places (one per path) that multiply the shadow by the contact march's light, each
    /// `v_mul_legacy_f32 shadow, light, shadow`.
    mul: [usize; 2],
    light: u32,
    shadow: u32,
    /// The `s_waitcnt` where the lanes meet again.
    meet: usize,
    /// Loads into s20 the least light a shadow leaves (dword 0x58 of the constants at +0x120).
    least: &'static [u32],
}

const CONTACT: [Contact; 2] = [
    // CS_ShadowRenderTiledMisc
    Contact {
        len: 21_952,
        fnv: 0x0917_a771_dab2_234e,
        nop: 0x1d8,
        first: [0x1be0, 0x3df8],
        start: 9,
        from: [[5, 23], [5, 24]],
        size: 0xf408_001e, // from s[60:61]
        mul: [0x31d4, 0x53e8],
        light: 5,
        shadow: 3,
        meet: 0x540c,
        least: &[0xf420_0516, 0xfa00_0058], // s_buffer_load_dword s20, s[44:47], 0x58
    },
    // CS_ShadowRenderTiledMiscAlpha
    Contact {
        len: 33_152,
        fnv: 0x63a5_6f99_2e2f_3a19,
        nop: 0x200,
        first: [0x31d4, 0x69ac],
        start: 23,
        from: [[6, 25], [6, 25]],
        size: 0xf408_0028, // from s[80:81]
        mul: [0x47d8, 0x7fb0],
        light: 7,
        shadow: 8,
        meet: 0x7ff4,
        least: &[
            0xf408_0428, 0xfa00_0120, // s_load_dwordx4 s[16:19], s[80:81], 0x120
            0xbf8c_c07f,              // s_waitcnt lgkmcnt(0)
            0xf420_0508, 0xfa00_0058, // s_buffer_load_dword s20, s[16:19], 0x58
        ],
    },
];

/// The sun's contact shadows without their grain. The programs march the depth in 12 steps from a
/// start that differs from pixel to pixel and from frame to frame, and each step behind something
/// halves the light: on skin under hair one pixel meets no strand and the next four, which the
/// upscaler cannot average on what moves.
///
/// The starts are dealt out: each of 4 x 2 pixels takes another eighth of the step, and the
/// title's own noise only its place in that eighth. Each also marches from another row, 3 above to
/// 3 below its own, where that is the same surface: the eight of them see eight rows, and two
/// pairs of rows six in common. The eighths move on with every frame, so that the upscaler takes
/// the mean of what is left. The light of the march is kept apart (v200, -1 where there was
/// none) until the lanes meet, and there each takes the mean of the lanes around it on the same
/// surface, every eighth with the same weight. A wave is 16 x 4 pixels:
/// `v_permlane16_b32` reads the lane's own row, `v_permlanex16_b32` the other one of the pair, and
/// past a row's end they read the pixel four the other way, which has the same eighth. The shadow
/// map's own edges stay as they are.
///
/// v200 to v215 are not the program's; s8 to s23 are written again behind `meet`.
#[rustfmt::skip]
fn contact_words(at: &Contact) -> Vec<(usize, u32)> {
    const LIGHT: u32 = 200;
    const DEPTH: u32 = 201;
    const NEAR: u32 = 202;
    const SEEN: u32 = 203;
    let v = |r: u32| 0x100 | r;
    let vop2 = |op: u32, d: u32, a: u32, b: u32| op << 25 | d << 17 | b << 9 | a;
    let mov = |d: u32, a: u32| 0x7e00_0200 | d << 17 | a;
    let s_mov = |d: u32| 0xbe80_03ff | d << 16;
    let shl_or = |d: u32, a: u32, c: u32| [0xd76f_0000 | d, v(c) << 18 | 0x82 << 9 | v(a)]; // d = a << 2 | c
    let (pick, add, sub, mul_legacy, mul) = (0x01, 0x03, 0x04, 0x07, 0x08);
    let (shl, and, xor, add_int, fmac) = (0x1a, 0x1b, 0x1d, 0x25, 0x2b);
    let branch = |from: usize, to: usize| {
        let words = (to as i64 - from as i64 - 4) / 4;
        0xbf82_0000 | u32::from(words as i16 as u16)
    };
    let lit = |x: f32| x.to_bits();
    // The lane (0-15) that each of a row reads for the pixel `by` to its right, as two selectors.
    let lanes = |by: i32| {
        let all = (0..16).fold(0u64, |all, x: i32| {
            let to = x + by;
            let to = if to < 0 { to + 4 } else if to > 15 { to - 4 } else { to };
            all | (to as u64) << (4 * x)
        });
        [all as u32, (all >> 32) as u32]
    };
    let mut out = vec![
        (at.nop, mov(LIGHT, 0xf3)), // v200 = -1.0
        (at.mul[0], mov(LIGHT, v(at.light))),
        (at.mul[1], mov(LIGHT, v(at.light))),
        (at.meet, branch(at.meet, at.len)),
    ];

    let seen = 0x7c06_0080 | LIGHT << 9; // v_cmp_le_f32 vcc, 0, v200
    let mut code = vec![0xf40c_0202, 0xfa00_0540]; // s_load_dwordx8 s[8:15], s[4:5], 0x540: the depth
    code.extend(at.least);
    code.extend([
        0xbf8c_c07f,                                // s_waitcnt lgkmcnt(0)
        0xf000_1108, 2 << 16 | DEPTH << 8,          // image_load v201, v[0:1], s[8:15]
        0xbf8c_3f70,                                // s_waitcnt vmcnt(0)
        vop2(and, DEPTH, 0xff, DEPTH), 0x7fff_ffff, // (its sign is a mark)
        vop2(mul, NEAR, 0xff, DEPTH), lit(0.015),   // as far as the surface goes
        seen,
        vop2(pick, SEEN, 0x80, DEPTH),              // the depth, 0 without a march
        mov(207, v(LIGHT)),                         // the sum, and its weight
        mov(208, 0xf2),
    ]);
    // (s8 to s15 and s22, s23: a pair for each place in the row)
    let places = [(-2, 8, 0.5f32), (-1, 10, 1.0), (0, 22, 1.0), (1, 12, 1.0), (2, 14, 0.5)];
    for (by, s, _) in places {
        let [low, high] = lanes(by);
        code.extend([s_mov(s), low, s_mov(s + 1), high]);
    }
    for (op, own) in [(0xd777_0000u32, true), (0xd778_0000, false)] {
        for (by, s, weight) in places {
            if own && by == 0 {
                continue;
            }
            let (to, word) = (s + 1 << 18 | s << 9, lit(weight));
            code.extend([
                op | 209, to | v(LIGHT),
                op | 210, to | v(SEEN),
                vop2(sub, 211, v(210), DEPTH),
                0xd401_016a, NEAR + 0x100 << 9 | v(211), // v_cmp_lt_f32 vcc, abs(v211), v202
                0xd501_0000 | 212, 0x01a9_e480,          // v_cndmask_b32 v212, 0, 1.0, vcc
                vop2(fmac, 208, 0xff, 212), word,
                vop2(mul_legacy, 213, v(212), 209),      // (0 whatever a lane outside holds)
                vop2(fmac, 207, 0xff, 213), word,
            ]);
        }
    }
    let s = at.shadow;
    code.extend([
        0x7e00_5400 | 208 << 17 | v(208), // v_rcp_f32 v208, v208
        vop2(mul, 207, v(207), 208),
        seen,
        vop2(pick, 207, 0xf2, 207),       // 1.0 without a march
        vop2(sub, 208, 0xf2, 207),
        vop2(mul, s, v(s), 207),          // the shadow holds s20 already: s20 + (shadow - s20) * light
        vop2(fmac, s, 20, 208),
        0xbf8c_c07f,                      // s_waitcnt lgkmcnt(0), the word the branch took
    ]);
    code.push(branch(at.len + 4 * code.len(), at.meet + 4));

    for (first, [row, deep]) in at.first.into_iter().zip(at.from) {
        out.push((first, branch(first, at.len + 4 * code.len())));
        // (s0 to s3 and s8 to s15 are written again before they are read)
        code.extend([
            0xf40c_0202, 0xfa00_0540,                       // s_load_dwordx8 s[8:15], s[4:5], 0x540
            at.size, 0xfa00_0080,
            0xbf8c_c07f,                                    // s_waitcnt lgkmcnt(0)
            0xf420_0000, 0xfa00_0050,                       // s_buffer_load_dword s0, s[0:3], 0x50
            vop2(and, 212, 0x83, 0),                        // x & 3
            vop2(shl, 212, 0x81, 212),
            vop2(add_int, 212, 0xc3, 212),                  // -3, -1, 1, 3
            0x7e00_0b00 | 215 << 17 | 212,                  // v_cvt_f32_i32 v215, v212
            mov(211, v(0)),
            vop2(add_int, 212, v(1), 212),
            0xf000_1108, 2 << 16 | 213 << 8,                // image_load v213, v[0:1], s[8:15]
            0xf000_1108, 2 << 16 | 214 << 8 | 211,          // image_load v214, v[211:212], s[8:15]
            0xbf8c_0000,                                    // s_waitcnt, all
            vop2(and, 213, 0xff, 213), 0x7fff_ffff,
            vop2(and, 214, 0xff, 214), 0x7fff_ffff,
            vop2(sub, 214, v(214), 213),
            vop2(mul, 213, 0xff, 213), lit(0.015),
            0xd401_0102, v(213) << 9 | v(214),              // v_cmp_lt_f32 s[2:3], abs(v214), v213
            0xd501_0000 | 214, 2 << 18 | v(214) << 9 | 0x80, // the step in depth to that row, or none
            0xd501_0000 | 215, 2 << 18 | v(215) << 9 | 0x80, // and the rows
            vop2(add, deep, v(deep), 214),
            vop2(fmac, row, 0, 215),                        // v += rows * s0
        ]);
        code.extend([
            0xf408_0002, 0xfa00_0140,            // s_load_dwordx4 s[0:3], s[4:5], 0x140
            0xbf8c_c07f,                         // s_waitcnt lgkmcnt(0)
            0xf420_0000, 0xfa00_05f0,            // s_buffer_load_dword s0, s[0:3], 0x5f0: the frame
            0xbf8c_c07f,
            0xd746_0000 | 211, 0x81 << 9,        // v_lshl_add_u32 v211, s0, 1, s0: three times it
            0xf408_0002, 0xfa00_0880,            // the load the branch took
        ]);
        code.extend([vop2(and, 209, 0x81, 0), vop2(and, 210, 0x82, 0)]); // x & 1, x & 2
        code.extend(shl_or(209, 209, 210));      // 0, 4, 2, 6 along a row
        code.push(vop2(and, 210, 0x81, 1));      // y & 1
        code.extend(shl_or(210, 210, 210));
        code.extend([
            vop2(xor, 209, v(209), 210),         // and 5, 1, 7, 3 along the next
            vop2(add_int, 209, v(209), 211),     // (each frame other ones)
            vop2(and, 209, 0x87, 209),
            0x7e00_0d00 | 209 << 17 | 209,       // v_cvt_f32_u32 v209, v209
            vop2(add, at.start, v(at.start), 209),
            vop2(mul, at.start, 0xff, at.start), lit(0.125),
        ]);
        code.push(branch(at.len + 4 * code.len(), first + 8));
    }
    out.extend(code.into_iter().enumerate().map(|(k, w)| (at.len + 4 * k, w)));
    out
}

/// [`contact_words`] for the programs of [`CONTACT`], as [`height_dither`]. On AMD alone: the
/// program runs there in waves of 64, as the console's.
fn contact_grain(native: &NativeProgram) -> Option<Vec<(usize, u32)>> {
    let code = &native.code;
    let at = CONTACT.iter().find(|c| c.len == code.len())?;
    if native.stage != HwStage::Cs
        || !super::host_is_amd()
        || super::by_hash::code_key(code) != at.fnv
    {
        return None;
    }
    let mut out = contact_words(at);
    for rule in super::by_hash::code_rules(code) {
        out.extend((rule.from..rule.to).step_by(4).zip(rule.words.iter().copied()));
    }
    Some(out)
}

// added:end
// rr-raw:end
/// Whether a code rule by hash applies to `native` on this host
/// ([`super::by_hash`]): such a program is left as it is, as the rule is
/// keyed by the code as stored, which a strip would change.
fn ruled(native: &NativeProgram) -> bool {
    super::by_hash::code_rules(&native.code).next().is_some()
}

/// Every word `strips` changes in `native`: byte offset and replacement.
/// All are found in the program as it was.
fn patches(native: &NativeProgram, strips: Strips) -> Vec<(usize, u32)> {
    // rr-raw:begin
    // added:begin
    if strips.film_grain
        && let Some(words) = height_dither(native).or_else(|| contact_grain(native))
    {
        return words;
    }
    // added:end
    // rr-raw:end
    let mut out = Vec::new();
    if !strips.any() || ruled(native) {
        return out;
    }
    if strips.vignette {
        out.extend(vignette_branch(native));
    }
    if strips.gradient {
        out.extend(gradient_muls(native).into_iter().flatten());
    }
    if strips.dof {
        out.extend(dof_clamps(native));
    }
    if strips.heat_haze {
        out.extend(heat_haze_patch(native));
    }
    // rr-raw:begin
    // added:begin
    if strips.film_grain {
        out.extend(film_grain_offset(native));
        out.extend(dither_offset(native));
    }
    if strips.sun_shadow_half || strips.sun_shadow_full {
        out.extend(shadow_rate(native, strips.sun_shadow_full).into_iter().flatten());
    }
    // added:end
    // rr-raw:end
    out
}

/// Patches `native` with what [`with_postfx_strips`] asks.
pub(super) fn apply(native: &mut NativeProgram) {
    let found = patches(native, STRIPS.get());
    // rr-raw:begin
    // added:begin
    // (words behind the program's end)
    if let Some(end) = found.iter().map(|&(at, _)| at + 4).max().filter(|&end| end > native.code.len()) {
        native.code.resize(end, 0);
    }
    // added:end
    // rr-raw:end
    for &(at, word) in &found {
        native.code[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
}

/// Which of `asked` change something in the program of `container`: the
/// composite's, or for the gradient also the local-exposure grid's compute
/// program that carries a copy of it.
pub fn postfx_strips_for(container: &[u8], asked: Strips) -> Strips {
    const GRID: &[u8] = b"ComputeLuminanceBilateralGrid";
    let none = Strips::default();
    // (cheap tests first: this is asked of every shader while an effect is left out)
    let composite = container.len() <= 16_384 && container.windows(9).any(|w| w == b"Composite");
    let grid = asked.gradient
        && container.len() <= 65_536
        && container.windows(GRID.len()).any(|w| w == GRID);
    // (the names of the programs that work out a circle of confusion)
    const DOF: [&[u8]; 5] = [
        b"CoC",
        b"DOF",
        b"Composite",
        b"TileDownsample",
        b"Downsample8x8",
    ];
    let dof = asked.dof
        && container.len() <= 16_384
        && DOF
            .iter()
            .any(|n| container.windows(n.len()).any(|w| w == *n));
    let heat_haze = asked.heat_haze
        && container.len() <= 16_384
        && container.windows(8).any(|w| w == b"HeatHaze");
    // rr-raw:begin
    // added:begin
    // (the copy to 8 bits has nothing the other strips look for)
    const COPY: &[u8] = b"CopyDithering";
    let composite = composite
        || asked.film_grain
            && container.len() <= 4_096
            && container.windows(COPY.len()).any(|w| w == COPY);
    const HEIGHT: &[u8] = b"CS_DepthProcessingHBO";
    const TILED: &[u8] = b"CS_ShadowRenderTiledMisc";
    let height = asked.film_grain
        && container.len() <= 16_384
        && [HEIGHT, TILED].iter().any(|n| container.windows(n.len()).any(|w| w == *n));
    let film_grain = asked.film_grain && composite;
    // added:end
    // rr-raw:end
    // rr-raw:begin
    // added:begin
    let rates = (asked.sun_shadow_half || asked.sun_shadow_full)
        && (8_192..=12_288).contains(&container.len())
        && SHADOW_RATES.iter().any(|(n, ..)| container.windows(n.len()).any(|w| w == *n));
    let heat_haze = heat_haze || height || rates;
    // added:end
    // rr-raw:end
    if !asked.any() || !composite && !grid && !dof && !heat_haze {
        return none;
    }
    let Ok(c) = Container::parse(container) else {
        return none;
    };
    let Some(dxil) = c.part(FourCC::DXIL) else {
        return none;
    };
    let Ok(programs) = crate::native_programs(dxil.data) else {
        return none;
    };
    // (a program a code rule applies to is left as it is: [`patches`])
    let has =
        |find: &dyn Fn(&NativeProgram) -> bool| programs.iter().filter(|p| !ruled(p)).any(find);
    Strips {
        vignette: asked.vignette && composite && has(&|p| vignette_branch(p).is_some()),
        gradient: asked.gradient
            && has(&|p| {
                composite && find_postfx_gradient_muls(p).is_some()
                    || grid && find_grid_gradient_muls(p).is_some()
            }),
        dof: dof && has(&|p| !dof_clamps(p).is_empty()),
        heat_haze: heat_haze && has(&|p| heat_haze_patch(p).is_some()),
        // rr-raw:begin
        // added:begin
        film_grain: film_grain && has(&|p| film_grain_offset(p).is_some() || dither_offset(p).is_some())
            || height && programs.iter().any(|p| height_dither(p).is_some() || contact_grain(p).is_some()),
        sun_shadow_half: asked.sun_shadow_half && rates && has(&|p| shadow_rate(p, false).is_some()),
        sun_shadow_full: asked.sun_shadow_full && rates && has(&|p| shadow_rate(p, true).is_some()),
        // added:end
        // rr-raw:end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hand-written programs of the shapes looked for.
    const ENDPGM: u32 = 0xbf81_0000;
    const NOP: u32 = 0xbf80_0000;
    const WAIT: u32 = 0xbf8c_0000;
    const SCC1: u32 = 0xbf85_0000;
    const VIGNETTE: Strips = Strips {
        vignette: true,
        gradient: false,
        dof: false,
        heat_haze: false,
        // rr-raw:begin
        // added:begin
        film_grain: false,
        sun_shadow_half: false,
        sun_shadow_full: false,
        // added:end
        // rr-raw:end
    };
    const GRADIENT: Strips = Strips {
        vignette: false,
        gradient: true,
        dof: false,
        heat_haze: false,
        // rr-raw:begin
        // added:begin
        film_grain: false,
        sun_shadow_half: false,
        sun_shadow_full: false,
        // added:end
        // rr-raw:end
    };
    const DOF: Strips = Strips {
        vignette: false,
        gradient: false,
        dof: true,
        heat_haze: false,
        // rr-raw:begin
        // added:begin
        film_grain: false,
        sun_shadow_half: false,
        sun_shadow_full: false,
        // added:end
        // rr-raw:end
    };
    const HEAT_HAZE: Strips = Strips {
        vignette: false,
        gradient: false,
        dof: false,
        heat_haze: true,
        // rr-raw:begin
        // added:begin
        film_grain: false,
        sun_shadow_half: false,
        sun_shadow_full: false,
    };
    const FILM_GRAIN: Strips = Strips {
        vignette: false,
        gradient: false,
        dof: false,
        heat_haze: false,
        film_grain: true,
        sun_shadow_half: false,
        sun_shadow_full: false,
        // added:end
        // rr-raw:end
    };
    const ALL: Strips = Strips {
        vignette: true,
        gradient: true,
        dof: true,
        heat_haze: true,
        // rr-raw:begin
        // added:begin
        film_grain: true,
        sun_shadow_half: false,
        sun_shadow_full: false,
        // added:end
        // rr-raw:end
    };

    /// `s_mov_b32 s8, -23.0` ; `v_med3_f32 v1, v2, s8, 23.0` ;
    /// `v_med3_f32 v7, v7, 0, 23.0` ; one from s9, which holds no -23.0.
    fn clamps() -> NativeProgram {
        #[rustfmt::skip]
        let words = [
            0xbe88_03ff, 0xc1b8_0000,
            0xd557_0001, 0x03fc_1102, 0x41b8_0000,
            0xd557_0007, 0x03fd_0107, 0x41b8_0000,
            0xd557_0002, 0x03fc_1302, 0x41b8_0000,
            ENDPGM,
        ];
        program(HwStage::Ps, &words)
    }

    #[test]
    fn the_circle_of_confusion_clamps_become_zero() {
        let mut p = clamps();
        let found = patches(&p, DOF);
        assert_eq!(
            found,
            [
                (8, 0x7e02_0280),
                (12, NOP),
                (16, NOP),
                (20, 0x7e0e_0280),
                (24, NOP),
                (28, NOP)
            ]
        );
        assert!(patches(&p, VIGNETTE).is_empty());
        with_postfx_strips(DOF, || apply(&mut p));
        assert_eq!(names(&p, &[found[0], found[3]]), ["v_mov_b32"; 2]);
    }

    fn program(stage: HwStage, words: &[u32]) -> NativeProgram {
        NativeProgram {
            stage,
            wave64: true,
            vgprs: 64,
            layout: Vec::new(),
            used: Vec::new(),
            io: Default::default(),
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    }

    /// `s_buffer_load_dwordx4` (op 10) or `x16` (op 12) into `s[sdata..]`.
    fn load(op: u32, sdata: u32, offset: u32) -> [u32; 2] {
        [0xf400_0000 | op << 18 | sdata << 6, 0xfa00_0000 | offset]
    }

    /// A guard: the load, the wait, `s_cmp_eq_u32 s11, 0`, a branch of
    /// `skip` dwords, and room for it to land in.
    fn guarded(offset: u32, skip: u32) -> NativeProgram {
        let mut words = load(10, 8, offset).to_vec();
        words.extend([WAIT, 0xbf06_800b, SCC1 | skip]);
        words.resize(words.len() + skip as usize, NOP);
        words.push(ENDPGM);
        program(HwStage::Ps, &words)
    }

    /// One-word VOP2 with a VGPR `src0`: `v_mul_legacy_f32` 7, `v_fmac_f32` 43.
    fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
        op << 25 | vdst << 17 | vsrc1 << 9 | (256 + src0)
    }

    /// The composite's gradient: lerps on v5 into v10..13 and on v4 into
    /// v13..16, the colour v0..3 multiplied by both.
    fn composite() -> NativeProgram {
        let mut words = load(12, 16, 0x290).to_vec();
        words.extend(load(12, 32, 0x2d0));
        words.push(WAIT);
        for c in 0..3 {
            words.push(vop2(43, 10 + c, 20, 5));
            words.push(vop2(43, 13 + c, 21, 4));
        }
        for c in 0..3 {
            words.push(vop2(7, 30 + c, 10 + c, c));
            words.push(vop2(7, 33 + c, 30 + c, 13 + c));
        }
        words.extend([SCC1, ENDPGM]);
        program(HwStage::Ps, &words)
    }

    /// The grid's copy: the colour sampled into v0..3 (`image_sample`),
    /// lerps on v40 and v41.
    fn grid() -> NativeProgram {
        let mut words = vec![0xf080_0708, 0x0000_0008, WAIT];
        for c in 0..3 {
            words.push(vop2(43, 10 + c, 20, 40));
            words.push(vop2(43, 13 + c, 21, 41));
        }
        for c in 0..3 {
            words.push(vop2(7, 30 + c, 10 + c, c));
            words.push(vop2(7, 33 + c, 30 + c, 13 + c));
        }
        words.push(ENDPGM);
        program(HwStage::Cs, &words)
    }

    fn names(p: &NativeProgram, at: &[(usize, u32)]) -> Vec<&'static str> {
        let insns = gfx10::decode(&p.code).unwrap();
        at.iter()
            .map(|&(a, _)| {
                insns
                    .iter()
                    .find(|i| i.offset == a)
                    .unwrap()
                    .name()
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn the_vignette_guard_becomes_a_branch_only_when_asked() {
        let mut p = guarded(544, 83);
        let original = p.code.clone();
        apply(&mut p);
        // Adapted from another port of the same code, GPL-3 (see ORIGENS.md).
        with_postfx_strips(GRADIENT, || apply(&mut p));
        with_postfx_strips(DOF, || apply(&mut p));
        assert_eq!(p.code, original);
        with_postfx_strips(VIGNETTE, || apply(&mut p));
        assert_eq!(p.code[16..20], ALWAYS.to_le_bytes());
        assert_eq!(p.code[..16], original[..16]);
        assert_eq!(p.code[20..], original[20..]);
        assert_eq!(gfx10::decode(&p.code).unwrap()[3].name(), Some("s_branch"));
        assert!(patches(&guarded(540, 83), VIGNETTE).is_empty());
    }

    #[test]
    fn the_gradient_multiplies_become_multiplies_by_one() {
        for mut p in [composite(), grid()] {
            let found = patches(&p, GRADIENT);
            assert_eq!(found.len(), 6);
            assert_eq!(names(&p, &found), ["v_mul_legacy_f32"; 6]);
            // src0 is the inline 1.0, vsrc1 what was multiplied.
            assert!(found.iter().all(|&(_, w)| w & 0x1ff == 0xf2));
            let sources: Vec<u32> = found.iter().map(|&(_, w)| (w >> 9) & 0xff).collect();
            assert_eq!(sources, [0, 1, 2, 30, 31, 32]);
            with_postfx_strips(GRADIENT, || apply(&mut p));
            for &(at, w) in &found {
                assert_eq!(p.code[at..at + 4], w.to_le_bytes());
            }
            assert_eq!(names(&p, &found), ["v_mul_legacy_f32"; 6]);
        }
    }

    #[test]
    fn a_gradient_short_of_three_channels_is_left_alone() {
        let mut p = grid();
        // The last multiply becomes `s_nop`.
        let last = p.code.len() - 8;
        p.code[last..last + 4].copy_from_slice(&NOP.to_le_bytes());
        assert!(patches(&p, GRADIENT).is_empty());
    }

    #[test]
    fn nothing_is_stripped_from_what_is_no_container() {
        assert_eq!(postfx_strips_for(b"Composite", ALL), Strips::default());
        assert_eq!(
            postfx_strips_for(b"ComputeLuminanceBilateralGrid", ALL),
            Strips::default()
        );
    }

    #[test]
    fn nothing_changes_without_a_strip() {
        for mut p in [guarded(544, 83), composite(), grid(), clamps()] {
            let original = p.code.clone();
            assert!(patches(&p, Strips::default()).is_empty());
            // Neither outside any scope (this thread's default) nor inside one that asks nothing.
            apply(&mut p);
            with_postfx_strips(Strips::default(), || apply(&mut p));
            assert_eq!(p.code, original);
        }
        let none = Strips::default();
        assert_eq!(
            postfx_strips_for(b"Composite CoC DOF ComputeLuminanceBilateralGrid", none),
            none
        );
    }

    #[test]
    fn each_strip_patches_only_its_own_shape() {
        // (the matchers of one effect find nothing in another's program)
        assert!(
            patches(
                &guarded(544, 83),
                Strips {
                    vignette: false,
                    ..ALL
                }
            )
            .is_empty()
        );
        assert!(
            patches(
                &composite(),
                Strips {
                    gradient: false,
                    ..ALL
                }
            )
            .is_empty()
        );
        assert!(
            patches(
                &grid(),
                Strips {
                    gradient: false,
                    ..ALL
                }
            )
            .is_empty()
        );
        assert!(patches(&clamps(), Strips { dof: false, ..ALL }).is_empty());
        // The same programs, a stage they do not run at: nothing.
        let mut ps_grid = grid();
        ps_grid.stage = HwStage::Ps;
        let mut cs_composite = composite();
        cs_composite.stage = HwStage::Cs;
        let mut cs_guard = guarded(544, 83);
        cs_guard.stage = HwStage::Cs;
        let mut vs_clamps = clamps();
        vs_clamps.stage = HwStage::Vs;
        for p in [ps_grid, cs_composite, cs_guard, vs_clamps] {
            assert!(patches(&p, ALL).is_empty());
        }
    }

    #[test]
    fn the_strips_are_put_back() {
        let mut p = composite();
        let original = p.code.clone();
        with_postfx_strips(ALL, || {
            assert_eq!(STRIPS.get(), ALL);
            apply(&mut p);
        });
        assert_eq!(
            p.code
                .chunks(4)
                .zip(original.chunks(4))
                .filter(|(a, b)| a != b)
                .count(),
            6
        );
        assert_eq!(STRIPS.get(), Strips::default());
        // Put back when the translation unwinds too.
        let unwound = std::panic::catch_unwind(|| {
            with_postfx_strips(ALL, || -> usize { panic!("a translation that panics") })
        });
        assert!(unwound.is_err());
        assert_eq!(STRIPS.get(), Strips::default());
        // And nested: the outer strips again after the inner scope.
        with_postfx_strips(DOF, || {
            with_postfx_strips(VIGNETTE, || assert_eq!(STRIPS.get(), VIGNETTE));
            assert_eq!(STRIPS.get(), DOF);
        });
    }

    #[test]
    // rr-raw:begin
    // added:begin
    fn the_film_grain_becomes_zero_only_when_asked() {
        // As in PS_CompositeNoise: the two scales, the sample's alpha into v0, the wait, the -0.5.
        let grain = |sample: u32, add: u32| {
            #[rustfmt::skip]
            let words = [
                0x0e00_08ff, 0x3fcc_cccd, // v_mul_legacy_f32 v0, 1.6, v4
                0x0e02_0aff, 0x3f66_6666, // v_mul_legacy_f32 v1, 0.9, v5
                sample, 0x006d_0000,      // image_sample v0, v[0:1], ..., dmask:0x8 2D
                0x0e02_1cf0,              // v_mul_legacy_f32 v1, 0.5, v14 (some variants)
                WAIT,
                add,                      // v_add_f32 v0, -0.5, v0
                0x0e2a_1b00,              // v_mul_legacy_f32 v21, v0, v13
                ENDPGM,
            ];
            program(HwStage::Ps, &words)
        };
        let mut p = grain(0xf080_0808, 0x0600_00f1);
        let original = p.code.clone();
        with_postfx_strips(Strips { film_grain: false, ..ALL }, || apply(&mut p));
        assert_eq!(p.code, original);
        let found = patches(&p, FILM_GRAIN);
        assert_eq!(found, [(32, 0x7e00_0280)]);
        with_postfx_strips(FILM_GRAIN, || apply(&mut p));
        assert_eq!(names(&p, &found), ["v_mov_b32"]);
        assert_eq!(p.code[..32], original[..32]);
        assert_eq!(p.code[36..], original[36..]);
        // Another channel, another constant or another stage: left alone.
        assert!(patches(&grain(0xf080_0108, 0x0600_00f1), FILM_GRAIN).is_empty());
        assert!(patches(&grain(0xf080_0808, 0x0600_00f3), FILM_GRAIN).is_empty());
        let mut cs = grain(0xf080_0808, 0x0600_00f1);
        cs.stage = HwStage::Cs;
        assert!(patches(&cs, FILM_GRAIN).is_empty());
    }

    #[test]
    fn the_shadow_rate_changes_only_the_levels_and_only_when_asked() {
        for (_, end, words) in SHADOW_RATES {
            let mut code = vec![NOP; end / 4];
            code[end / 4 - 1] = ENDPGM;
            for &(at, was, ..) in words {
                code[at / 4] = was;
            }
            let p = program(HwStage::Cs, &code);
            assert!(patches(&p, Strips { film_grain: true, ..Strips::default() }).is_empty());
            let half = patches(&p, Strips { sun_shadow_half: true, ..Strips::default() });
            let full = patches(&p, Strips { sun_shadow_full: true, ..Strips::default() });
            assert_eq!(half, words.iter().map(|w| (w.0, w.2)).collect::<Vec<_>>());
            assert_eq!(full, words.iter().map(|w| (w.0, w.3)).collect::<Vec<_>>());
            // One word off: another program, left alone.
            code[words[0].0 / 4] ^= 1;
            assert!(shadow_rate(&program(HwStage::Cs, &code), true).is_none());
        }
    }

    #[test]
    fn the_dither_is_half_a_level_and_added_once_with_the_film_grain_left_out() {
        // As in PS_Composite and PS_CopyDithering: the strength, the noise's pixel, 2 n - 1.
        let dither = |load: [u32; 2], fma: [u32; 2]| {
            #[rustfmt::skip]
            let words = [
                0xd54b_000f, 0x03cd_e90f, // v_fma_f32 v15, v15, 2.0, -1.0 (the bloom's own)
                load[0], load[1],
                0xf000_1128, 0x0009_0201, // image_load v2, v[1:3], ..., 2D array
                WAIT,
                fma[0], fma[1],
                ENDPGM,
            ];
            program(HwStage::Ps, &words)
        };
        // s_buffer_load_dwordx4 s[0:3], s[52:55], 0x180 ; v_fma_f32 v2, v2, 2.0, -1.0
        let p = dither([0xf428_001a, 0xfa00_0180], [0xd54b_0002, 0x03cd_e902]);
        assert!(patches(&p, Strips { film_grain: false, ..ALL }).is_empty());
        assert_eq!(patches(&p, FILM_GRAIN), [(32, 0x03c5_e502)]); // v2, 1.0, -0.5
        // s_buffer_load_dword s0, s[20:23], 0x18c ; v_fma_f32 v11, v0, 2.0, -1.0
        let p = dither([0xf420_000a, 0xfa00_018c], [0xd54b_000b, 0x03cd_e900]);
        assert_eq!(patches(&p, FILM_GRAIN), [(32, 0x0201_0100)]); // v0, 0, 0
        // Another constant, or another sum: left alone.
        for (load, fma) in [
            ([0xf428_001a, 0xfa00_0190], [0xd54b_0002, 0x03cd_e902]),
            ([0xf428_001a, 0xfa00_0180], [0xd54b_0002, 0x03c5_e502]),
        ] {
            assert!(patches(&dither(load, fma), FILM_GRAIN).is_empty());
        }
    }

    #[test]
    fn the_heights_dither_goes_by_the_free_words_and_back() {
        let words = height_words();
        assert!(words.iter().all(|&(at, _)| at == 0x118 || (0x1c3c..HEIGHT_LEN).contains(&at)));
        let mut code = vec![NOP; HEIGHT_LEN / 4];
        code[0x1c38 / 4] = ENDPGM;
        let mut p = program(HwStage::Cs, &code);
        // (another code than the title's: left alone)
        assert!(height_dither(&p).is_none() && patches(&p, FILM_GRAIN).is_empty());
        for &(at, word) in &words {
            p.code[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        let insns = gfx10::decode(&p.code).expect("decodes");
        let block: Vec<_> = insns.iter().filter(|i| i.offset > 0x1c38).collect();
        let names: Vec<_> = block.iter().map(|i| i.name().unwrap_or("?")).collect();
        let mut want = vec!["s_waitcnt", "v_add_f32", "v_add_f32", "v_add_f32", "v_mul_f32", "v_mov_b32"];
        for _ in 0..4 {
            want.extend(["v_sub_f32", "v_med3_f32", "v_sub_f32"]);
        }
        want.push("s_branch");
        assert_eq!(names, want);
        // Every other word is still reached, so the last branch comes back behind the first.
        assert!(insns.iter().any(|i| i.offset == 0x11c) && insns.iter().any(|i| i.offset == 0x1c38));
    }

    #[test]
    fn the_contact_marches_mean_goes_behind_the_program_and_back() {
        for at in &CONTACT {
            let words = contact_words(at);
            let mut code = vec![NOP; at.len / 4];
            code[at.len / 4 - 1] = ENDPGM;
            let mut p = program(HwStage::Cs, &code);
            // (another code than the title's: left alone)
            assert!(contact_grain(&p).is_none() && patches(&p, FILM_GRAIN).is_empty());
            p.code.resize(words.iter().map(|w| w.0 + 4).max().unwrap(), 0);
            for &(at, word) in &words {
                p.code[at..at + 4].copy_from_slice(&word.to_le_bytes());
            }
            let insns = gfx10::decode(&p.code).expect("decodes");
            let name = |at: usize| insns.iter().find(|i| i.offset == at).and_then(|i| i.name());
            assert_eq!(at.first.map(name), [Some("s_branch"); 2]);
            assert_eq!([at.nop, at.mul[0], at.mul[1]].map(name), [Some("v_mov_b32"); 3]);
            assert_eq!(name(at.meet), Some("s_branch"));
            assert!(name(at.meet + 4).is_some());
            let block: Vec<_> = insns.iter().filter(|i| i.offset >= at.len).collect();
            let count = |n: &str| block.iter().filter(|i| i.name() == Some(n)).count();
            assert_eq!((count("v_permlane16_b32"), count("v_permlanex16_b32")), (8, 10));
            assert_eq!((count("v_cmp_lt_f32"), count("image_load"), count("s_branch")), (11, 5, 3));
            assert_eq!(block.last().and_then(|i| i.name()), Some("s_branch"));
        }
    }

    #[test]
    #[ignore = "requires ROCKSTCHE_TEST_CONTACT_FILES, the title's CS_ShadowRenderTiledMisc and ...MiscAlpha as .cdxil, ';' between"]
    fn the_contact_programs_validate_with_dxil() {
        let files = std::env::var("ROCKSTCHE_TEST_CONTACT_FILES").expect("set ROCKSTCHE_TEST_CONTACT_FILES");
        let path = super::super::validator::Validator::default_path().expect("dxil.dll");
        let mut validator = super::super::validator::Validator::load(Some(&path)).expect("load dxil.dll");
        super::super::set_host_amd(true);
        for file in files.split(';') {
            let bytes = std::fs::read(file).expect("read container");
            assert_eq!(postfx_strips_for(&bytes, FILM_GRAIN), FILM_GRAIN);
            assert_eq!(postfx_strips_for(&bytes, Strips { film_grain: false, ..ALL }), Strips::default());
            let base = super::super::translate(&bytes).expect("translates");
            let mut patched = with_postfx_strips(FILM_GRAIN, || super::super::translate(&bytes).expect("translates"));
            assert_ne!(base.dxil, patched.dxil);
            validator.validate(&mut patched.dxil).expect("valid");
            eprintln!("VALIDATED {} -> {}", base.dxil.len(), patched.dxil.len());
            // (for ROCKSTCHE_SHADER_REPLACE, to try a change without another build)
            if let Ok(folder) = std::env::var("ROCKSTCHE_TEST_CONTACT_OUT") {
                let name = std::path::Path::new(file).with_extension("dxil");
                std::fs::write(std::path::Path::new(&folder).join(name.file_name().unwrap()), &patched.dxil).unwrap();
            }
        }
    }

    #[test]
    #[ignore = "requires ROCKSTCHE_TEST_HEIGHT_FILE, the title's CS_DepthProcessingHBO as a .cdxil"]
    fn the_height_program_validates_with_dxil() {
        let file = std::env::var("ROCKSTCHE_TEST_HEIGHT_FILE").expect("set ROCKSTCHE_TEST_HEIGHT_FILE");
        let bytes = std::fs::read(file).expect("read container");
        let path = super::super::validator::Validator::default_path().expect("dxil.dll");
        let mut validator = super::super::validator::Validator::load(Some(&path)).expect("load dxil.dll");
        assert_eq!(postfx_strips_for(&bytes, FILM_GRAIN), FILM_GRAIN);
        assert_eq!(postfx_strips_for(&bytes, Strips { film_grain: false, ..ALL }), Strips::default());
        let base = super::super::translate(&bytes).expect("translates");
        let mut patched = with_postfx_strips(FILM_GRAIN, || super::super::translate(&bytes).expect("translates"));
        assert_ne!(base.dxil, patched.dxil);
        validator.validate(&mut patched.dxil).expect("valid");
        eprintln!("VALIDATED {} -> {}", base.dxil.len(), patched.dxil.len());
    }

    #[test]
    // added:end
    // rr-raw:end
    fn heat_haze_guards_skip_only_when_asked() {
        let padded = |stage: HwStage, head: &[u32], skip: usize| {
            let mut words = head.to_vec();
            words.resize(words.len() + skip, NOP);
            words.push(ENDPGM);
            program(stage, &words)
        };

        // EarlyComposite_HeatHaze guard: s_buffer_load_dwordx2 @ 0x118 -> s_cbranch_vccnz +0x12a.
        let mut ps = padded(
            HwStage::Ps,
            &[
                0xf424_0016,
                0xfa00_0118, // s_buffer_load_dwordx2 s[0:1], s[44:47], 0x118
                WAIT,
                0x8800_0100, // s_or_b32 s0, s0, s1
                0xbf07_8000, // s_cmp_lg_u32 s0, 0
                0x8500_80c1, // s_cselect_b32 s0, -1, 0
                0x7e0a_0200, // v_mov_b32 v5, s0
                0x7d84_0ac1, // v_cmp_eq_u32 vcc, -1, v5
                0x7e0a_0302, // v_mov_b32 v5, v2
                0x7e0e_0300, // v_mov_b32 v7, v0
                0x8aea_6a7e, // s_andn2_b64 vcc, exec, vcc
                0xbf87_012a, // s_cbranch_vccnz +0x12a
            ],
            0x12a,
        );
        assert!(patches(&ps, Strips { heat_haze: false, ..ALL }).is_empty());
        let found = patches(&ps, HEAT_HAZE);
        assert_eq!(found, [(44, 0xbf82_012a)]);
        with_postfx_strips(HEAT_HAZE, || apply(&mut ps));
        assert_eq!(names(&ps, &found), ["s_branch"]);

        // CS_ApplyDiffusionInScattering_HeatHaze guard: s_and_saveexec_b64 s[74:75], vcc -> s_mov_b64 s[74:75], exec.
        let mut cs_direct = padded(
            HwStage::Cs,
            &[
                0xbeca_246a, // s_and_saveexec_b64 s[74:75], vcc
                0xbf88_0002, // s_cbranch_execz +2
                0x7e12_0280, // v_mov_b32 v9, 0
                0xbf8c_3f70, // s_waitcnt vmcnt(0)
                0x8afe_7e4a, // s_andn2_b64 exec, s[74:75], exec
                0xbf88_015e, // s_cbranch_execz +0x15e
                0x7c22_24ff,
                0x3727_c5ac, // v_cmpx_lt_f32 exec, 1e-5, v18
            ],
            0x15e,
        );
        assert!(patches(&cs_direct, Strips { heat_haze: false, ..ALL }).is_empty());
        let found = patches(&cs_direct, HEAT_HAZE);
        assert_eq!(found, [(0, 0xbeca_047e)]);
        with_postfx_strips(HEAT_HAZE, || apply(&mut cs_direct));
        assert_eq!(names(&cs_direct, &found), ["s_mov_b64"]);

        // CS_IndirectApplyDiffusionInScattering_HeatHaze guard: v_cmpx_eq_u32 exec, 0, v8 -> s_nop.
        let mut cs_indirect = padded(
            HwStage::Cs,
            &[
                0x7da4_1080, // v_cmpx_eq_u32 exec, 0, v8
                0xbf88_0002, // s_cbranch_execz +2
                0x7e14_0280, // v_mov_b32 v10, 0
                0xbf8c_3f70, // s_waitcnt vmcnt(0)
                0x8afe_7e4a, // s_andn2_b64 exec, s[74:75], exec
                0xbf88_015d, // s_cbranch_execz +0x15d
                0x7c22_26ff,
                0x3727_c5ac, // v_cmpx_lt_f32 exec, 1e-5, v19
            ],
            0x15d,
        );
        assert!(patches(&cs_indirect, Strips { heat_haze: false, ..ALL }).is_empty());
        let found = patches(&cs_indirect, HEAT_HAZE);
        assert_eq!(found, [(0, NOP)]);
        with_postfx_strips(HEAT_HAZE, || apply(&mut cs_indirect));
        assert_eq!(names(&cs_indirect, &found), ["s_nop"]);
    }

    #[test]
    #[ignore = "requires ROCKSTCHE_TEST_HEATHAZE_DIR with unpacked game .cdxil containers"]
    fn heat_haze_containers_validate_with_dxil() {
        let dir = std::env::var("ROCKSTCHE_TEST_HEATHAZE_DIR")
            .expect("set ROCKSTCHE_TEST_HEATHAZE_DIR to a directory of .cdxil containers");
        let path = super::super::validator::Validator::default_path()
            .expect("dxil.dll not found via Windows SDK default_path");
        let mut validator =
            super::super::validator::Validator::load(Some(&path)).expect("load dxil.dll");
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .expect("read_dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "cdxil"))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        let mut matched = 0usize;
        let mut skipped = 0usize;
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let bytes = std::fs::read(entry.path()).expect("read container");
            let strips = postfx_strips_for(&bytes, HEAT_HAZE);
            if strips.heat_haze {
                matched += 1;
                let base = super::super::translate(&bytes).expect("baseline translate");
                let mut patched = with_postfx_strips(HEAT_HAZE, || {
                    super::super::translate(&bytes).expect("patched translate")
                });
                assert_ne!(base.dxil, patched.dxil, "{name}: patch did not change DXIL");
                validator
                    .validate(&mut patched.dxil)
                    .unwrap_or_else(|e| panic!("{name}: dxil.dll validation failed: {e}"));
                eprintln!(
                    "VALIDATED {name}: base={}B -> patched={}B (dxil.dll OK)",
                    base.dxil.len(),
                    patched.dxil.len()
                );
            } else {
                skipped += 1;
                eprintln!("SKIPPED   {name}: heat_haze=false");
            }
        }
        assert_eq!(matched, 6, "expected 6 matched HeatHaze containers");
        assert_eq!(skipped, 3, "expected 3 skipped HeatHaze mask containers");
    }
}
