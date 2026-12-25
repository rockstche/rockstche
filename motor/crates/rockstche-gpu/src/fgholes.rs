//! The holes of AMD's frame interpolation, filled. Where thin things move over a bright ground (a
//! head's hair over a sunlit street) the analytic interpolation (FSR 3.1, what a card without FSR
//! 4's frame generation runs) leaves single pixels of the ground inside the outline, in the
//! generated pictures only: white dots that flicker along the hair. A pass of ours after the
//! generation takes each pixel with darker ones on all sides close by, which the title's own
//! picture shows nothing like nearby, to the colour around it. `ROCKSTCHE_FG_HOLES=0` leaves them.

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const HLSL: &str = include_str!("fgholes.hlsl");

/// Descriptor sets used in turn: a list still on the card never has its own rewritten.
const TURNS: u32 = 12;

pub(crate) fn on() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let on = std::env::var("ROCKSTCHE_FG_HOLES").as_deref().map(str::trim) != Ok("0");
        tracing::info!(on, "FSR frame generation: the holes of the generated pictures are filled (ROCKSTCHE_FG_HOLES)");
        on
    });
    *ON
}

pub(crate) struct Holes {
    root: ID3D12RootSignature,
    fill: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    /// The generated picture as it came, at rest to be read.
    copy: ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    turn: AtomicU32,
}

// SAFETY: host objects, which are free-threaded; used by who holds the presenting side.
unsafe impl Send for Holes {}
// SAFETY: as above.
unsafe impl Sync for Holes {}

fn range(kind: D3D12_DESCRIPTOR_RANGE_TYPE, count: u32, at: u32) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    }
}

impl Holes {
    /// For generated pictures of `size` and `format`.
    pub(crate) fn make(size: [u32; 2], format: DXGI_FORMAT) -> Result<Holes, String> {
        let said = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let device = &crate::host::host().ok_or("no host")?.device;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let copy = crate::dlssfg::texture(&desc, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE).ok_or("no texture")?;
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 2, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1, 2)];
        let parameters = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 3 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let near = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_POINT,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let layout = D3D12_ROOT_SIGNATURE_DESC {
            NumStaticSamplers: 1,
            pStaticSamplers: &near,
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            ..Default::default()
        };
        let mut blob = None;
        // SAFETY: descriptions that live until the calls return, and the blob's own bytes.
        let root: ID3D12RootSignature = unsafe {
            D3D12SerializeRootSignature(&layout, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).map_err(said("the root signature"))?;
            let blob = blob.ok_or("an empty root signature")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            device.CreateRootSignature(0, bytes).map_err(said("the root signature"))?
        };
        #[cfg(test)]
        let source = std::env::var("ROCKSTCHE_TEST_HLSL").ok().map(|p| std::fs::read_to_string(p).unwrap());
        #[cfg(test)]
        let source = source.as_deref().unwrap_or(HLSL);
        #[cfg(not(test))]
        let source = HLSL;
        let code = crate::host::compile(source, windows::core::s!("fill"), windows::core::s!("cs_5_1")).map_err(said("the shader"))?;
        let mut pipeline = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        // SAFETY: a description and code that live until the call returns; then the reference it took.
        let fill = unsafe {
            let made = device.CreateComputePipelineState(&pipeline);
            ManuallyDrop::drop(&mut pipeline.pRootSignature);
            made.map_err(said("the pipeline"))?
        };
        // SAFETY: plain creation.
        let heap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: TURNS * 3,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(said("the descriptors"))?;
        Ok(Holes { root, fill, heap, copy, size, format, turn: AtomicU32::new(0) })
    }

    /// Records the filling of `generated` (in the unordered access state, and left in it) on
    /// `list`; `next`: the title's picture after it, readable by compute shaders.
    pub(crate) fn fill(&self, list: &ID3D12GraphicsCommandList, generated: &ID3D12Resource, next: &ID3D12Resource) {
        use crate::host::transition;
        let Some(host) = crate::host::host() else { return };
        let at = self.turn.fetch_add(1, Relaxed) % TURNS * 3;
        let seen = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: self.format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        let written = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: self.format,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let linear = u32::from(self.format == DXGI_FORMAT_R16G16B16A16_FLOAT);
        let constants = [self.size[0], self.size[1], linear];
        const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        // SAFETY: descriptor slots no list on the card uses (they go round), an open list of
        // ours, and textures in the states said, left in them.
        unsafe {
            let step = host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let first = self.heap.GetCPUDescriptorHandleForHeapStart();
            let slot = |k: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first.ptr + ((at + k) * step) as usize };
            host.device.CreateShaderResourceView(&self.copy, Some(&seen), slot(0));
            host.device.CreateShaderResourceView(next, Some(&seen), slot(1));
            host.device.CreateUnorderedAccessView(generated, None, Some(&written), slot(2));
            list.ResourceBarrier(&[
                transition(generated, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE),
                transition(&self.copy, READ, D3D12_RESOURCE_STATE_COPY_DEST),
            ]);
            list.CopyResource(&self.copy, generated);
            list.ResourceBarrier(&[
                transition(generated, D3D12_RESOURCE_STATE_COPY_SOURCE, WRITE),
                transition(&self.copy, D3D12_RESOURCE_STATE_COPY_DEST, READ),
            ]);
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.fill);
            list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            let table = self.heap.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(at * step);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: table });
            list.Dispatch(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `generated` (`size` pixels wide and high) after the pass, run `times` over, and its milliseconds.
    fn filled(generated: &[[u8; 4]], next: &[[u8; 4]], size: [usize; 2], times: u32) -> (Vec<[u8; 4]>, f64) {
        let host = crate::host::host().expect("a D3D12 host");
        let device = &host.device;
        let desc = |flags| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: size[0] as u64,
            Height: size[1] as u32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        let buffer = |kind| {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: (size[0] * size[1] * 4) as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let state = if kind == D3D12_HEAP_TYPE_UPLOAD { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
            made.unwrap()
        };
        let mapped = |b: &ID3D12Resource| {
            let mut at = std::ptr::null_mut();
            // SAFETY: a buffer of the host's memory.
            unsafe { b.Map(0, None, Some(&mut at)) }.unwrap();
            at.cast::<[u8; 4]>()
        };
        let flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let ours = crate::dlssfg::texture(&desc(flags), D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
        let titles = crate::dlssfg::texture(&desc(flags), D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
        let (up, up_next, back) = (buffer(D3D12_HEAP_TYPE_UPLOAD), buffer(D3D12_HEAP_TYPE_UPLOAD), buffer(D3D12_HEAP_TYPE_READBACK));
        let whole = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(r.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let rows = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(r.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        Width: size[0] as u32,
                        Height: size[1] as u32,
                        Depth: 1,
                        RowPitch: (size[0] * 4) as u32,
                    },
                },
            },
        };
        let holes_pass = Holes::make(size.map(|n| n as u32), DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
        // SAFETY: plain D3D12 calls on objects made here, waited for before they end.
        unsafe {
            mapped(&up).copy_from_nonoverlapping(generated.as_ptr(), generated.len());
            mapped(&up_next).copy_from_nonoverlapping(next.as_ptr(), next.len());
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                .unwrap();
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            list.CopyTextureRegion(&whole(&ours), 0, 0, 0, &rows(&up), None);
            list.CopyTextureRegion(&whole(&titles), 0, 0, 0, &rows(&up_next), None);
            list.ResourceBarrier(&[
                crate::host::transition(&ours, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                crate::host::transition(&titles, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            ]);
            let mut stamps: Option<ID3D12QueryHeap> = None;
            device
                .CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut stamps)
                .unwrap();
            let stamps = stamps.unwrap();
            list.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            for _ in 0..times {
                holes_pass.fill(&list, &ours, &titles);
            }
            list.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            let taken = buffer(D3D12_HEAP_TYPE_READBACK);
            list.ResolveQueryData(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &taken, 0);
            list.ResourceBarrier(&[crate::host::transition(
                &ours,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            list.CopyTextureRegion(&rows(&back), 0, 0, 0, &whole(&ours), None);
            list.Close().unwrap();
            use windows::core::Interface;
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            let at = mapped(&taken).cast::<u64>();
            let ms = (*at.add(1) - *at) as f64 * 1000.0 / queue.GetTimestampFrequency().unwrap() as f64;
            (std::slice::from_raw_parts(mapped(&back), size[0] * size[1]).to_vec(), ms / f64::from(times))
        }
    }

    /// On the card: white dots in dark hair that only the generated picture has are filled;
    /// a light the title's picture has too, a long line, and the ground beside stay.
    #[test]
    #[ignore = "requires hardware D3D12"]
    fn holes_are_filled_and_the_titles_own_details_stay() {
        const SIZE: usize = 256;
        const HAIR: [u8; 4] = [30, 22, 18, 255];
        const GROUND: [u8; 4] = [190, 170, 140, 255];
        let mut next: Vec<[u8; 4]> = (0..SIZE * SIZE).map(|i| if i % SIZE < 200 { HAIR } else { GROUND }).collect();
        next[60 * SIZE + 60] = GROUND; // a light of the title's own
        let mut generated = next.clone();
        let holes = [(100, 100), (101, 100), (150, 40), (190, 200)];
        for (x, y) in holes {
            generated[y * SIZE + x] = GROUND;
        }
        for y in 20..230 {
            generated[y * SIZE + 30] = GROUND; // a line, as a moving wall's edge
        }
        let (read, _) = filled(&generated, &next, [SIZE; 2], 1);
        let mut wanted = generated.clone();
        for (x, y) in holes {
            wanted[y * SIZE + x] = HAIR;
        }
        let wrong: Vec<_> = (0..SIZE * SIZE)
            .filter(|&i| (0..3).any(|c| read[i][c].abs_diff(wanted[i][c]) > 1))
            .map(|i| (i % SIZE, i / SIZE, read[i], wanted[i]))
            .collect();
        assert!(wrong.is_empty(), "{} wrong, the first {:?}", wrong.len(), &wrong[..wrong.len().min(8)]);
    }

    /// What the pass costs and does to pictures of the game (`ROCKSTCHE_TEST_PICTURES`: a folder with
    /// generated.rgba and next.rgba, 3840x2160; the filled one is written beside them).
    #[test]
    #[ignore = "requires hardware D3D12 and pictures of the game"]
    fn what_filling_the_games_pictures_costs() {
        let Ok(folder) = std::env::var("ROCKSTCHE_TEST_PICTURES") else { return };
        let picture = |name: &str| -> Vec<[u8; 4]> {
            let bytes = std::fs::read(format!("{folder}/{name}")).unwrap();
            bytes.chunks_exact(4).map(|p| p.try_into().unwrap()).collect()
        };
        let (generated, next) = (picture("generated.rgba"), picture("next.rgba"));
        let (_, ms) = filled(&generated, &next, [3840, 2160], 1000);
        let (read, _) = filled(&generated, &next, [3840, 2160], 1);
        std::fs::write(format!("{folder}/filled.rgba"), read.concat()).unwrap();
        println!("the pass: {ms:.3} ms");
    }
}
