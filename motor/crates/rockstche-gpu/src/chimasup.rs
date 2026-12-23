//! Opt-in replacement for the FSR dispatch in Quality (1.5 times), at the title's output sizes.
//! The DirectML graphs run the FP16 network; the HLSL passes marshal its tensors.

use std::mem::{ManuallyDrop, size_of};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::chimasfg::rede::upscaler::{Network, Weights};
use crate::host::HostList;

const HISTORY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const SHADER: &str = include_str!("chimasup/upscaler.hlsl");
/// The shader's own buffers: the exposure, the nearest surfaces, the last frame's, the history's age.
const BUFFERS: usize = 4;

/// The shader's text; the tests may bring another (`ROCKSTCHE_CHIMASUP_HLSL`).
fn source() -> std::borrow::Cow<'static, str> {
    #[cfg(test)]
    if let Some(text) = std::env::var_os("ROCKSTCHE_CHIMASUP_HLSL").and_then(|p| std::fs::read_to_string(p).ok()) {
        return text.into();
    }
    SHADER.into()
}

type Result<T> = std::result::Result<T, String>;

fn e<T>(r: windows::core::Result<T>, label: &str) -> Result<T> {
    r.map_err(|error| format!("{label}: {error}"))
}

fn weights() -> Option<&'static Weights> {
    static WEIGHTS: OnceLock<Option<Weights>> = OnceLock::new();
    WEIGHTS
        .get_or_init(|| {
            let path = std::env::current_exe().ok()?.with_file_name("chimasup.bin");
            match std::fs::read(&path)
                .map_err(|err| err.to_string())
                .and_then(|bytes| Weights::read(&bytes))
            {
                Ok(weights) => Some(weights),
                Err(error) => {
                    tracing::warn!(file = %path.display(), %error, "Chimas Upscaler: usando FSR");
                    None
                }
            }
        })
        .as_ref()
}

/// Asked for (the F10 menu's entry; `ROCKSTCHE_CHIMAS_UPSCALER` at the start), from any
/// thread at any time: the next dispatch follows it.
static ASKED: AtomicBool = AtomicBool::new(false);
/// The last dispatch was the network's (for the performance panel).
static RAN: AtomicBool = AtomicBool::new(false);

/// Asks for it, or for FSR again.
pub fn ask(on: bool) {
    ASKED.store(on, Relaxed);
}

/// It upscaled the last frame.
pub fn runs() -> bool {
    RAN.load(Relaxed)
}

/// The network's grid for an output, when the render is two thirds of it
/// (each side to the title's 16 pixels).
fn cells(render: [u32; 2], output: [u32; 2]) -> Option<[u32; 2]> {
    let fits = (0..2).all(|i| {
        render[i] >= 480 && output[i] <= 3840 && (render[i] as f32 - output[i] as f32 / 1.5).abs() <= 8.5
    });
    fits.then(|| output.map(|side| side.div_ceil(3).next_multiple_of(4)))
}

pub(crate) struct Frame {
    pub(crate) render: [u32; 2],
    pub(crate) output: [u32; 2],
    pub(crate) jitter: [f32; 2],
    pub(crate) vectors_scale: [f32; 2],
    pub(crate) vectors_at_output: bool,
    pub(crate) reset: bool,
    pub(crate) depth_inverted: bool,
    /// 0 (off) to 1.
    pub(crate) sharpness: f32,
}

#[derive(Default)]
pub(crate) struct Upscaler {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    network: Option<Arc<Context>>,
    has_history: bool,
    failed: bool,
    /// FSR's own history is from before the network's frames.
    fsr_behind: bool,
}

struct Context {
    render: [u32; 2],
    output: [u32; 2],
    cells: [u32; 2],
    net: Network,
    root: ID3D12RootSignature,
    shaders: [ID3D12PipelineState; 8],
    history: ID3D12Resource,
    buffers: [ID3D12Resource; BUFFERS],
    cf: u32,
    c1: u32,
    sign: f32,
}

// SAFETY: these are D3D12/DirectML free-threaded objects. Recording and
// history sequencing use the owning FSR context's mutex and graphics queue.
unsafe impl Send for Context {}
unsafe impl Sync for Context {}

fn texture_support(dev: &ID3D12Device, format: DXGI_FORMAT, first: u32, second: u32) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    unsafe {
        dev.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            size_of::<D3D12_FEATURE_DATA_FORMAT_SUPPORT>() as u32,
        )
    }
    .is_ok()
        && support.Support1.0 as u32 & first == first
        && support.Support2.0 as u32 & second == second
}

fn view_formats(resources: [&ID3D12Resource; 4], render: [u32; 2], output: [u32; 2]) -> Option<[DXGI_FORMAT; 4]> {
    let info = resources.map(|r| unsafe { r.GetDesc() });
    for (i, d) in info.iter().enumerate() {
        let expected = if i == 3 { output } else { render };
        if d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || d.SampleDesc.Count != 1
            || d.DepthOrArraySize != 1
            || d.Width < u64::from(expected[0])
            || d.Height < expected[1]
            || (i == 3 && (d.Width != u64::from(expected[0]) || d.Height != expected[1]))
            || (i < 3 && d.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE))
            || (i == 3 && !d.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS))
        {
            return None;
        }
    }
    let color_view = |format| match format {
        DXGI_FORMAT_R16G16B16A16_TYPELESS => Some(DXGI_FORMAT_R16G16B16A16_FLOAT),
        DXGI_FORMAT_R32G32B32A32_TYPELESS => Some(DXGI_FORMAT_R32G32B32A32_FLOAT),
        DXGI_FORMAT_R8G8B8A8_TYPELESS => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
        DXGI_FORMAT_R10G10B10A2_TYPELESS => Some(DXGI_FORMAT_R10G10B10A2_UNORM),
        DXGI_FORMAT_R16G16B16A16_FLOAT
        | DXGI_FORMAT_R32G32B32A32_FLOAT
        | DXGI_FORMAT_R11G11B10_FLOAT
        | DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R10G10B10A2_UNORM => Some(format),
        _ => None,
    };
    let depth = match info[1].Format {
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_UNORM => DXGI_FORMAT_R16_UNORM,
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS => {
            DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS
        }
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_R24_UNORM_X8_TYPELESS => {
            DXGI_FORMAT_R24_UNORM_X8_TYPELESS
        }
        _ => return None,
    };
    let motion = match info[2].Format {
        DXGI_FORMAT_R16G16_FLOAT | DXGI_FORMAT_R32G32_FLOAT | DXGI_FORMAT_R16G16_SNORM => {
            info[2].Format
        }
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_SNORM,
        DXGI_FORMAT_R32G32_TYPELESS => DXGI_FORMAT_R32G32_FLOAT,
        _ => return None,
    };
    Some([
        color_view(info[0].Format)?,
        depth,
        motion,
        // A saída do jogo é R9G9B9E5 (67) quando a placa deixa escrever nele
        // (AMD); senão o motor já trocou por R16G16B16A16. A escrita é
        // conferida depois (TYPED_UNORDERED_ACCESS_VIEW e UAV_TYPED_STORE).
        match info[3].Format {
            DXGI_FORMAT_R9G9B9E5_SHAREDEXP => DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
            format => color_view(format)?,
        },
    ])
}

fn descriptors(
    dev: &ID3D12Device,
    images: [&ID3D12Resource; 4],
    formats: [DXGI_FORMAT; 4],
    history: &ID3D12Resource,
) -> Result<ID3D12DescriptorHeap> {
    let heap: ID3D12DescriptorHeap = e(
        unsafe {
            dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 5,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        },
        "descritores de imagem do upscaler",
    )?;
    let inc =
        unsafe { dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) }
            as usize;
    let first = unsafe { heap.GetCPUDescriptorHandleForHeapStart() }.ptr;
    let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: first + i * inc,
    };
    unsafe {
        for i in 0..3 {
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: formats[i],
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 1,
                        ..Default::default()
                    },
                },
            };
            dev.CreateShaderResourceView(images[i], Some(&desc), at(i));
        }
        for (i, (image, format)) in [(history, HISTORY_FORMAT), (images[3], formats[3])]
            .into_iter()
            .enumerate()
        {
            let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            dev.CreateUnorderedAccessView(image, None, Some(&desc), at(i + 3));
        }
    }
    Ok(heap)
}

impl Context {
    fn new(dev: &ID3D12Device, weights: &Weights, render: [u32; 2], output: [u32; 2], cells: [u32; 2]) -> Result<Self> {
        if !texture_support(
            dev,
            HISTORY_FORMAT,
            0,
            (D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD.0 | D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0)
                as u32,
        ) {
            return Err("o formato do histórico não permite leitura/escrita tipada".into());
        }
        let history_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(output[0]),
            Height: output[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: HISTORY_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut history = None;
        e(
            unsafe {
                dev.CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_DEFAULT,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &history_desc,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    None,
                    &mut history,
                )
            },
            "histórico do upscaler",
        )?;
        let history = history.ok_or("histórico vazio")?;
        let pixels = |[w, h]: [u32; 2]| u64::from(w) * u64::from(h) * 4;
        let sizes: [u64; BUFFERS] = [256, pixels(render), pixels(render), pixels(output)];
        let buffers = sizes.map(|size| -> Result<ID3D12Resource> {
        let mut made = None;
        e(
            unsafe {
                dev.CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_DEFAULT,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: size,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut made,
                )
            },
            "dados do upscaler",
        )?;
        made.ok_or_else(|| "dados do upscaler vazios".to_owned())
        });
        let [exposure, nearest, before, past] = buffers;
        let buffers = [exposure?, nearest?, before?, past?];

        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 2,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let mut params = vec![
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: 17,
                    },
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
        for register in 2..10 + BUFFERS as u32 {
            params.push(D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Descriptor: D3D12_ROOT_DESCRIPTOR {
                        ShaderRegister: register,
                        RegisterSpace: 0,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            });
        }
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            ..Default::default()
        };
        let mut blob = None;
        e(
            unsafe {
                D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
            },
            "assinatura do upscaler",
        )?;
        let blob = blob.ok_or("assinatura do upscaler vazia")?;
        let bytes = unsafe {
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
        };
        let root: ID3D12RootSignature = e(
            unsafe { dev.CreateRootSignature(0, bytes) },
            "criar a assinatura do upscaler",
        )?;
        let mut shaders = Vec::new();
        for entry in [
            windows::core::s!("prepare"),
            windows::core::s!("stitchHalf"),
            windows::core::s!("stitchFull"),
            windows::core::s!("compose"),
            windows::core::s!("expose"),
            windows::core::s!("findNearest"),
            windows::core::s!("finish"),
            windows::core::s!("keepNearest"),
        ] {
            let code = crate::host::compile(&source(), entry, windows::core::s!("cs_5_1"))
                .map_err(|error| error.to_string())?;
            let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: code.as_ptr().cast(),
                    BytecodeLength: code.len(),
                },
                ..Default::default()
            };
            let pipeline = unsafe { dev.CreateComputePipelineState(&desc) };
            unsafe { ManuallyDrop::drop(&mut desc.pRootSignature) };
            shaders.push(e(pipeline, "pipeline do upscaler")?);
        }
        let shaders = shaders.try_into().map_err(|_| "pipelines incompletos")?;
        let net = Network::new(dev, weights, cells)?;
        Ok(Self {
            render,
            output,
            cells,
            net,
            root,
            shaders,
            history,
            buffers,
            cf: weights.cf,
            c1: weights.c1,
            sign: weights.sign,
        })
    }

    fn record(
        &self,
        list: &ID3D12GraphicsCommandList,
        heap: &ID3D12DescriptorHeap,
        frame: &Frame,
        reset: bool,
    ) {
        let constants = [
            frame.jitter[0].to_bits(),
            frame.jitter[1].to_bits(),
            (frame.vectors_scale[0] * self.sign).to_bits(),
            (frame.vectors_scale[1] * self.sign).to_bits(),
            self.cf,
            self.c1,
            u32::from(reset),
            u32::from(frame.depth_inverted),
            self.render[0],
            self.render[1],
            self.output[0],
            self.output[1],
            self.cells[0],
            self.cells[1],
            (self.render[0] as f32 * 1.5 / self.output[0] as f32).to_bits(),
            (self.render[1] as f32 * 1.5 / self.output[1] as f32).to_bits(),
            frame.sharpness.clamp(0.0, 1.0).to_bits(),
        ];
        let [width, height] = self.cells;
        let pass = |index: usize, x: u32, y: u32, z: u32| unsafe {
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRoot32BitConstants(
                0,
                constants.len() as u32,
                constants.as_ptr().cast(),
                0,
            );
            list.SetComputeRootDescriptorTable(1, heap.GetGPUDescriptorHandleForHeapStart());
            for (i, tensor) in self.net.tensors.iter().enumerate() {
                list.SetComputeRootUnorderedAccessView(2 + i as u32, tensor.GetGPUVirtualAddress());
            }
            for (i, buffer) in self.buffers.iter().enumerate() {
                list.SetComputeRootUnorderedAccessView(10 + i as u32, buffer.GetGPUVirtualAddress());
            }
            list.SetPipelineState(&self.shaders[index]);
            list.Dispatch(x.div_ceil(8), y.div_ceil(8), z);
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                ..Default::default()
            }]);
        };
        pass(4, 1, 1, 1);
        pass(5, self.render[0], self.render[1], 1);
        pass(0, width / 2, height, 27);
        self.net.dispatch(list, 0);
        pass(1, width / 4, height / 2, 2 * self.c1);
        self.net.dispatch(list, 1);
        pass(2, width / 2, height, 2 * self.cf);
        self.net.dispatch(list, 2);
        pass(3, self.output[0], self.output[1], 1);
        pass(6, self.output[0], self.output[1], 1);
        pass(7, self.render[0], self.render[1], 1);
    }
}

impl Upscaler {
    pub(crate) fn invalidate(&self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .has_history = false;
    }

    /// FSR dispatches now: whether it must start its history again.
    pub(crate) fn fsr_starts_again(&self) -> bool {
        std::mem::take(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()).fsr_behind)
    }

    /// Returns false without recording work so the caller can dispatch FSR.
    pub(crate) fn dispatch(
        &self,
        list: &HostList,
        images: [&ID3D12Resource; 4],
        frame: Frame,
    ) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !ASKED.load(Relaxed) {
            // FSR's turn: its network goes with the last list that holds it.
            *state = State { failed: state.failed, fsr_behind: state.fsr_behind, ..State::default() };
            RAN.store(false, Relaxed);
            return false;
        }
        let Some(weights) = weights() else {
            RAN.store(false, Relaxed);
            return false;
        };
        let mut attempt = || -> Result<bool> {
            let Some(cells) = cells(frame.render, frame.output) else {
                static SAID: AtomicBool = AtomicBool::new(false);
                if !SAID.swap(true, Relaxed) {
                    tracing::info!(
                        render = ?frame.render,
                        output = ?frame.output,
                        "Chimas Upscaler: só no modo Qualidade; usando FSR"
                    );
                }
                return Ok(false);
            };
            if state.failed
                || frame.vectors_at_output
                || frame
                    .jitter
                    .into_iter()
                    .chain(frame.vectors_scale)
                    .any(|v| !v.is_finite())
            {
                return Ok(false);
            }
            let Some(formats) = view_formats(images, frame.render, frame.output) else {
                return Ok(false);
            };
            let dev = &crate::host::host()
                .ok_or("dispositivo do upscaler ausente")?
                .device;
            let reads = formats[..3].iter().all(|&format| {
                texture_support(dev, format, D3D12_FORMAT_SUPPORT1_SHADER_LOAD.0 as u32, 0)
            });
            if !reads
                || !texture_support(
                    dev,
                    formats[3],
                    D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 as u32,
                    D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 as u32,
                )
            {
                return Ok(false);
            }
            let kept = state.network.clone().filter(|net| net.render == frame.render && net.output == frame.output);
            let new = kept.is_none();
            let network = match kept {
                Some(net) => net,
                None => {
                    state.has_history = false;
                    Arc::new(Context::new(dev, weights, frame.render, frame.output, cells)?)
                }
            };
            let heap = descriptors(dev, images, formats, &network.history)?;
            if new {
                network.net.initialize(&list.list);
                tracing::info!(render = ?frame.render, output = ?frame.output, ?cells, "Chimas Upscaler: DirectML FP16");
                state.network = Some(network.clone());
            }
            network.record(&list.list, &heap, &frame, frame.reset || !state.has_history);
            list.hold(Box::new((network, heap)));
            Ok(true)
        };
        match attempt() {
            Ok(did_run) => {
                RAN.store(did_run, Relaxed);
                state.has_history = did_run;
                state.fsr_behind |= did_run;
                did_run
            }
            Err(error) => {
                RAN.store(false, Relaxed);
                state.has_history = false;
                state.failed = true;
                tracing::warn!(%error, "Chimas Upscaler: usando FSR");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
