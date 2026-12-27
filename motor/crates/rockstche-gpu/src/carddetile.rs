//! Textures' bytes detiled on the card.
//!
//! The title keeps its textures tiled in its own memory, and a host copy
//! takes rows. The processor used to rearrange every byte into upload
//! memory; here it only copies the tiled bytes there, and a compute shader
//! rearranges them into a buffer in the card's memory, from which the
//! texture is filled, in the same list ([`Work::record`]). The arithmetic
//! is `rockstche_formats::texture::Layout::detile`'s
//! (`Layout::pieces`); what it does not cover stays with the processor.
//!
//! `ROCKSTCHE_CARD_DETILE=0`: the processor detiles all.

use std::sync::{Mutex, OnceLock};

use rockstche_formats::texture::{Layout, Piece};
use windows::Win32::Graphics::Direct3D12::*;

/// Below this many tiled bytes the processor is done before the card has its commands.
const SMALLEST: usize = 128 << 10;
/// The buffers in the card's memory the rows go through are of this size, or of one texture's.
const BLOCK: u64 = 16 << 20;
/// `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`.
const PLACEMENT: u64 = 512;
/// The buffers kept while nothing uses them.
const KEPT: usize = 2;
const CONSTANTS: usize = 11;

const SHADER: &str = r#"
cbuffer Piece : register(b0) {
    uint src; uint dst; uint pitch; uint width; uint height;
    uint x0; uint y0; uint blocks; uint x_bits; uint y_bits; uint logs;
};
ByteAddressBuffer tiled : register(t0);
RWByteAddressBuffer rows : register(u0);
uint spread(uint c, uint bits, uint n) {
    uint r = 0u;
    [loop] for (uint i = 0u; i < n; i++) r |= ((c >> i) & 1u) << ((bits >> (4u * i)) & 15u);
    return r;
}
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint element = logs >> 24, block = (logs >> 16) & 255u;
    uint yn = (logs >> 8) & 255u, xn = logs & 255u;
    uint per = 16u >> element, first = id.x * per;
    if (id.y >= height || first >= width) return;
    uint y = id.y + y0;
    uint row = src + (((y >> yn) * blocks) << block) + spread(y & ((1u << yn) - 1u), y_bits, yn);
    uint4 v = uint4(0u, 0u, 0u, 0u);
    uint n = min(per, width - first);
    [loop] for (uint i = 0u; i < n; i++) {
        uint x = first + i + x0;
        uint at = row + ((x >> xn) << block) + spread(x & ((1u << xn) - 1u), x_bits, xn);
        if (element == 4u) {
            v = tiled.Load4(at);
        } else if (element == 3u) {
            uint2 two = tiled.Load2(at);
            if (i == 0u) v.xy = two; else v.zw = two;
        } else {
            uint size = 1u << element;
            uint one = tiled.Load(at & ~3u) >> ((at & 3u) * 8u);
            if (size < 4u) one &= (1u << (size * 8u)) - 1u;
            uint to = i * size;
            uint4 lane = (uint4)(uint4(0u, 1u, 2u, 3u) == (to >> 2u).xxxx);
            v |= lane * (one << ((to & 3u) * 8u));
        }
    }
    rows.Store4(dst + id.y * pitch + id.x * 16u, v);
}
"#;

/// Tiled bytes in upload memory that the card has to detile.
#[derive(Clone, Debug)]
pub(crate) struct Tiled {
    /// Where the bytes start in the upload buffer.
    at: u64,
    /// Per piece the shader's constants, `src` from the bytes' start and
    /// `dst` from the rows' start.
    pieces: Vec<[u32; CONSTANTS]>,
    /// The bytes of the rows.
    total: u64,
}

impl Tiled {
    /// With the bytes at `at` of the upload buffer.
    pub(crate) fn lying_at(self, at: u64) -> Tiled {
        Tiled { at, ..self }
    }

    /// The pieces of `more`, of the same bytes and rows, with these.
    pub(crate) fn join(&mut self, more: Tiled) {
        self.pieces.extend(more.pieces);
    }
}

/// What the shader needs to do as `crate::texture::detile_into` of the same
/// arguments with `len` tiled bytes, whose rows take `total` bytes: `None`
/// where it cannot, or the processor is as well off.
pub(crate) fn plan<'a>(
    layout: &Layout,
    len: usize,
    total: u64,
    parts: impl IntoIterator<Item = &'a crate::texture::Part>,
) -> Option<Tiled> {
    if len < SMALLEST || len as u64 > u64::from(u32::MAX) || total > u64::from(u32::MAX) {
        return None;
    }
    let mut pieces = Vec::new();
    for p in parts {
        let f = &p.footprint.Footprint;
        let slab = u64::from(f.RowPitch) * u64::from(p.rows);
        for (z, piece) in layout.pieces(len as u64, p.mip, p.slice)?.into_iter().enumerate() {
            let dst = p.footprint.Offset + z as u64 * slab;
            pieces.push(constants(&piece, f.RowPitch, u32::try_from(dst).ok()?)?);
        }
    }
    (!pieces.is_empty()).then_some(Tiled { at: 0, pieces, total })
}

fn constants(p: &Piece, pitch: u32, dst: u32) -> Option<[u32; CONSTANTS]> {
    // Sixteen bytes are written at a time: the rows' padding takes the rest.
    if !dst.is_multiple_of(16) || !pitch.is_multiple_of(16) || (p.width << p.element_log2) > pitch {
        return None;
    }
    let logs = p.x_bits.1 | p.y_bits.1 << 8 | p.block_log2 << 16 | p.element_log2 << 24;
    let src = u32::try_from(p.tiled).ok()?;
    Some([src, dst, pitch, p.width, p.height, p.x, p.y, p.blocks, p.x_bits.0, p.y_bits.0, logs])
}

/// The shader and its root signature.
pub(crate) struct Work {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

impl Work {
    fn new(device: &ID3D12Device) -> windows::core::Result<Work> {
        use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
        let root = crate::host::root_signature_from_params(
            device,
            &[
                crate::host::root_param_constants(0, CONSTANTS as u32),
                crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
                crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            ],
        )?;
        let (mut code, mut errors) = (None, None);
        // SAFETY: the source and names live through the calls; the out
        // pointers are ours; the blob's own bytes.
        unsafe {
            let made = D3DCompile(
                SHADER.as_ptr().cast(),
                SHADER.len(),
                windows::core::s!("card detile"),
                None,
                None,
                windows::core::s!("main"),
                windows::core::s!("cs_5_1"),
                0,
                0,
                &mut code,
                Some(&mut errors),
            );
            if let (Err(_), Some(e)) = (&made, &errors) {
                let text = std::slice::from_raw_parts(e.GetBufferPointer().cast::<u8>(), e.GetBufferSize());
                tracing::warn!("card detile: its shader did not compile: {}", String::from_utf8_lossy(text));
            }
            made?;
            let code = code.ok_or_else(windows::core::Error::empty)?;
            let pso = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.GetBufferPointer(), BytecodeLength: code.GetBufferSize() },
                ..Default::default()
            })?;
            Ok(Work { root, pso })
        }
    }

    /// Records into `list` the detiling of `tiled` from `from` into the
    /// rows at `to` + `base`, a buffer shaders may write now.
    ///
    /// # Safety
    /// An open list of ours; live buffers that hold what `tiled` says, until
    /// the list has run.
    unsafe fn record(&self, list: &ID3D12GraphicsCommandList, from: &ID3D12Resource, tiled: &Tiled, to: &ID3D12Resource, base: u64) {
        // SAFETY: the caller's.
        unsafe {
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            list.SetComputeRootShaderResourceView(1, from.GetGPUVirtualAddress() + tiled.at);
            list.SetComputeRootUnorderedAccessView(2, to.GetGPUVirtualAddress() + base);
            for p in &tiled.pieces {
                list.SetComputeRoot32BitConstants(0, CONSTANTS as u32, p.as_ptr().cast(), 0);
                let (width, height, element) = (p[3], p[4], p[10] >> 24);
                list.Dispatch((width << element).div_ceil(16 * 8), height.div_ceil(8), 1);
            }
        }
    }
}

/// The shader, made at the first ask; `None` if it could not be.
fn work() -> Option<&'static Work> {
    static WORK: OnceLock<Option<Work>> = OnceLock::new();
    WORK.get_or_init(|| {
        let host = crate::host::host()?;
        match Work::new(&host.device) {
            Ok(work) => Some(work),
            Err(e) => {
                tracing::warn!(error = %e, "textures: detiled by the processor; the card's shader could not be made");
                None
            }
        }
    })
    .as_ref()
}

/// Whether the card detiles what is read now.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = *ON.get_or_init(|| {
        let on = std::env::var("ROCKSTCHE_CARD_DETILE").map_or(true, |v| v.trim() != "0") && work().is_some();
        tracing::info!(on, "textures: detiled on the card (ROCKSTCHE_CARD_DETILE)");
        on
    });
    on && crate::texevents::spread()
}

/// A buffer in the card's memory rows go through, filled from its start.
struct Block {
    buffer: ID3D12Resource,
    size: u64,
    used: u64,
    /// The last submission with a list that uses it.
    last: u64,
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Block {}

static BLOCKS: Mutex<Vec<Block>> = Mutex::new(Vec::new());

/// `len` bytes in the card's memory for the lists ahead of submission `number`.
fn cut(len: u64, number: u64) -> Option<(ID3D12Resource, u64)> {
    let len = len.next_multiple_of(PLACEMENT);
    let mut blocks = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    let finished = crate::host::finished();
    for b in blocks.iter_mut().filter(|b| b.last <= finished) {
        b.used = 0;
    }
    if !blocks.iter().any(|b| b.size - b.used >= len) {
        let size = len.max(BLOCK);
        let buffer = crate::host::host()?.uav_buffer(crate::hostmem::Pool::Upload, size)?;
        crate::host::name(&buffer, || "textures detiled on the card".into());
        // Those too small for this one and out of use go first.
        let mut idle = blocks.iter().filter(|b| b.used == 0).count();
        blocks.retain(|b| {
            let go = b.used == 0 && idle > KEPT;
            idle -= usize::from(go);
            !go
        });
        blocks.push(Block { buffer, size, used: 0, last: number });
    }
    let b = blocks.iter_mut().find(|b| b.size - b.used >= len)?;
    let at = b.used;
    b.used += len;
    b.last = b.last.max(number);
    Some((b.buffer.clone(), at))
}

/// Records into `list`, which goes ahead of submission `number`, the
/// detiling of each upload that needs it, and says where each one's rows
/// are, ready to be copied from (`None`: it has none, or no memory for them).
///
/// # Safety
/// An open list of ours; upload buffers that live until `number` has finished.
pub(crate) unsafe fn send(
    list: &ID3D12GraphicsCommandList,
    number: u64,
    uploads: &[Option<(&ID3D12Resource, &Tiled)>],
) -> Vec<Option<(ID3D12Resource, u64)>> {
    let mut written: Vec<ID3D12Resource> = Vec::new();
    let rows = uploads
        .iter()
        .map(|upload| {
            let (from, tiled) = (*upload)?;
            let work = work()?;
            let Some((to, base)) = cut(tiled.total, number) else {
                tracing::warn!(bytes = tiled.total, "textures: no memory on the card to detile one; it stays as it was");
                return None;
            };
            // SAFETY: the caller's; the block is ours until `number` has finished.
            unsafe { work.record(list, from, tiled, &to, base) };
            crate::submitzones::tally(crate::submitzones::Tally::OnCard, 1);
            crate::submitzones::tally(crate::submitzones::Tally::OnCardBytes, tiled.total);
            if !written.contains(&to) {
                written.push(to.clone());
            }
            Some((to, base))
        })
        .collect();
    // (A buffer is in the common state again after each execution, and the
    // shader's write takes it from there by itself.)
    let barriers: Vec<D3D12_RESOURCE_BARRIER> = written
        .iter()
        .map(|b| crate::host::transition(b, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE))
        .collect();
    if !barriers.is_empty() {
        // SAFETY: live buffers of ours.
        unsafe { list.ResourceBarrier(&barriers) };
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use rockstche_formats::texture::{Desc, Dimension, Swizzle};

    fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, size: u64, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: if heap.Type == D3D12_HEAP_TYPE_DEFAULT {
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
            } else {
                D3D12_RESOURCE_FLAG_NONE
            },
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
        made.expect("a buffer")
    }

    /// The parts of every subresource of `layout`, and the rows' bytes.
    fn parts(layout: &Layout) -> (Vec<crate::texture::Part>, u64) {
        let slices = if layout.desc.dimension == Dimension::Tex3d { 1 } else { layout.slices };
        let (mut parts, mut total) = (Vec::new(), 0u64);
        for slice in 0..slices {
            for (mip, m) in layout.mips.iter().enumerate() {
                let pitch = (m.width * layout.desc.element_bytes).next_multiple_of(256);
                let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: total, ..Default::default() };
                footprint.Footprint.RowPitch = pitch;
                footprint.Footprint.Depth = m.depth;
                parts.push(crate::texture::Part { mip: mip as u32, slice, footprint, rows: m.height });
                total = (total + u64::from(pitch) * u64::from(m.height) * u64::from(m.depth)).next_multiple_of(PLACEMENT);
            }
        }
        (parts, total)
    }

    /// Every swizzle mode, element size and kind of texture the arithmetic
    /// covers comes out of the shader as out of the processor's detiling.
    #[test]
    #[ignore = "requires a D3D12 device"]
    fn the_card_detiles_as_the_processor_does() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::core::Interface;
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: plain device creation on the default adapter.
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device) }.expect("a device");
        let device = device.expect("a device");
        let work = Work::new(&device).expect("the shader");
        // SAFETY: plain D3D12 calls on objects made here, waited for below.
        let (queue, allocator, fence) = unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            (queue, allocator, fence)
        };
        let shapes = [
            (Dimension::Tex2d, 1024, 512, 1, 11),
            (Dimension::Tex2d, 700, 1300, 1, 5),
            (Dimension::Tex2d, 512, 512, 6, 10),
            (Dimension::Tex2d, 2048, 2048, 1, 12),
            (Dimension::Tex3d, 128, 128, 64, 1),
            (Dimension::Tex3d, 64, 100, 40, 4),
        ];
        let (mut compared, mut left, mut n) = (0, 0, 0u64);
        for swizzle in 0..32 {
            for (element_bytes, block) in [(1, 1), (2, 1), (4, 1), (8, 1), (16, 1), (8, 4), (16, 4)] {
                for (dimension, width, height, depth, mips) in shapes {
                    let desc = Desc { dimension, width, height, depth, mips, element_bytes, block, samples: 1, swizzle: Swizzle(swizzle) };
                    let Ok(layout) = Layout::new(&desc) else { continue };
                    if !layout.addressable() || layout.size > 256 << 20 {
                        continue;
                    }
                    let (parts, total) = parts(&layout);
                    let Some(tiled) = plan(&layout, layout.size as usize, total, &parts) else {
                        left += 1;
                        println!("left: {:?} swizzle {swizzle}, {element_bytes} bytes, {width}x{height}x{depth}, {} KB", dimension, layout.size >> 10);
                        continue;
                    };
                    let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(swizzle) << 32 ^ layout.size;
                    let bytes: Vec<u8> = (0..layout.size / 8)
                        .flat_map(|_| {
                            seed ^= seed << 13;
                            seed ^= seed >> 7;
                            seed ^= seed << 17;
                            seed.to_le_bytes()
                        })
                        .collect();
                    let mut expected = vec![0u8; total as usize];
                    assert!(crate::texture::detile_into(&layout, &bytes, expected.as_mut_ptr(), &parts), "{desc:?}");
                    let up = buffer(&device, D3D12_HEAP_TYPE_UPLOAD, layout.size, D3D12_RESOURCE_STATE_GENERIC_READ);
                    let rows = buffer(&device, D3D12_HEAP_TYPE_DEFAULT, total, D3D12_RESOURCE_STATE_COMMON);
                    let back = buffer(&device, D3D12_HEAP_TYPE_READBACK, total, D3D12_RESOURCE_STATE_COPY_DEST);
                    // SAFETY: as above; the mappings hold the bytes copied.
                    let got = unsafe {
                        let mut at = std::ptr::null_mut();
                        up.Map(0, None, Some(&mut at)).expect("mapped");
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
                        allocator.Reset().expect("reset");
                        let list: ID3D12GraphicsCommandList =
                            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
                        work.record(&list, &up, &tiled, &rows, 0);
                        list.ResourceBarrier(&[crate::host::transition(
                            &rows,
                            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                        )]);
                        list.CopyBufferRegion(&back, 0, &rows, 0, total);
                        list.Close().expect("closed");
                        queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
                        n += 1;
                        queue.Signal(&fence, n).expect("a signal");
                        fence.SetEventOnCompletion(n, windows::Win32::Foundation::HANDLE::default()).expect("a wait");
                        device.GetDeviceRemovedReason().expect("the device stays");
                        back.Map(0, None, Some(&mut at)).expect("mapped");
                        std::slice::from_raw_parts(at.cast::<u8>(), total as usize).to_vec()
                    };
                    for p in &parts {
                        let row = layout.mips[p.mip as usize].width as usize * element_bytes as usize;
                        for y in 0..p.rows as usize * p.footprint.Footprint.Depth as usize {
                            let at = p.footprint.Offset as usize + y * p.footprint.Footprint.RowPitch as usize;
                            assert!(got[at..at + row] == expected[at..at + row], "{desc:?} mip {} slice {} row {y}", p.mip, p.slice);
                        }
                    }
                    compared += 1;
                }
            }
        }
        println!("{compared} textures the same, {left} left to the processor");
        assert!(compared > 100);
    }
}
