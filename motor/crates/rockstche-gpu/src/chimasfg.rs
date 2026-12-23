//! Chimas Gen: o gerador de quadros próprio do ROCKSTCHE (`ROCKSTCHE_FRAME_GENERATOR=chimasnet`),
//! uma rede treinada com quadros do jogo, que roda pelo DirectML do Windows
//! (System32\DirectML.dll, carregado só quando ela é escolhida).
//!
//! A cada quadro do jogo (C), o quadro do meio entre o anterior (A) e ele é gerado
//! assim, numa lista de [`crate::dlssfg`]:
//! 1. a imagem é reduzida para o tamanho de trabalho da rede (perto de 768 de
//!    largura, como no treino), guardando também os dois quadros anteriores (A e P);
//! 2. a rede estima o movimento do meio até A e até C, uma máscara e um acabamento;
//! 3. o quadro do meio é montado em tamanho cheio: A (cópia nossa do quadro
//!    anterior) e C puxados para o meio pelo movimento ampliado, misturados pela
//!    máscara, mais o acabamento.
//!
//! A interface fica fora, como com os outros geradores: só a imagem do jogo passa
//! pela rede. Os pesos vêm de `chimasgen.bin` ao lado do motor
//! (`ROCKSTCHE_CHIMAS_PESOS` aponta outro).

pub(crate) mod rede;

use std::mem::ManuallyDrop;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use rede::{Pesos, R, Rede};

/// Onde estão os pesos.
fn caminho_pesos() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("ROCKSTCHE_CHIMAS_PESOS") {
        return Some(p.into());
    }
    std::env::current_exe().ok()?.parent().map(|d| d.join("chimasgen.bin"))
}

/// Os pesos para `quantos` quadros entre dois do jogo: no 2x, `chimasgen-2x.bin` quando
/// está ao lado do motor (só o meio, um pouco mais fiel); senão os de [`caminho_pesos`].
fn pesos_para(quantos: u32) -> Option<std::path::PathBuf> {
    let p = caminho_pesos()?;
    if quantos != 1 || std::env::var_os("ROCKSTCHE_CHIMAS_PESOS").is_some() {
        return Some(p);
    }
    let meio = p.with_file_name("chimasgen-2x.bin");
    Some(if meio.is_file() { meio } else { p })
}

/// Se a Chimas Gen pode gerar nesta máquina (os pesos estão ali e o Windows tem o
/// DirectML), e quantos quadros ela gera entre dois do jogo: 1, ou 2 (o 3x) com pesos
/// que recebem o instante do quadro (`tempo 1` na descrição).
pub(crate) fn disponivel() -> Result<u32, String> {
    let p = caminho_pesos().ok_or("sem pasta do motor")?;
    if !p.is_file() {
        return Err(format!("os pesos da Chimas Gen não estão em {}", p.display()));
    }
    let sys = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    if !sys.join("System32").join("DirectML.dll").is_file() {
        return Err("o Windows não tem o DirectML (System32\\DirectML.dll)".into());
    }
    // Só a descrição do começo do arquivo: "CHIMAS01", o tamanho e o texto.
    let mut cab = [0u8; 4096];
    let lidos = std::fs::File::open(&p).and_then(|mut f| std::io::Read::read(&mut f, &mut cab)).unwrap_or(0);
    let tempo = lidos > 12
        && String::from_utf8_lossy(&cab[12..lidos]).lines().next().is_some_and(|l| l.split_whitespace().collect::<Vec<_>>().windows(2).any(|w| w == ["tempo", "1"]));
    Ok(if tempo { 2 } else { 1 })
}

/// O tamanho de trabalho da rede para uma imagem de `w` x `h`: perto de 768 de
/// largura (o treino foi 768x320 de imagens 3440x1440), múltiplos de 32.
fn trabalho(w: u32, h: u32) -> [u32; 2] {
    let tw = (w / 2).min(768).max(256);
    let tw = (tw / 32 * 32).max(32);
    let th = ((h as f64 * tw as f64 / w as f64) / 32.0).round() as u32 * 32;
    [tw, th.max(32)]
}

const HLSL_TELA: &str = include_str!("chimasfg_tela.hlsl");

/// Conjuntos de descritores (C, A, saída) usados em rodízio: uma lista ainda na
/// placa nunca tem os seus reescritos.
const RODIZIO: u32 = 12;

struct Estado {
    rede: Rede,
    /// O quadro anterior em tamanho cheio (A), em repouso para leitura.
    anterior: ID3D12Resource,
    /// Quantos quadros anteriores a rede já tem (0: nenhum).
    historia: u32,
    vez: u32,
}

pub(crate) struct Context {
    estado: Mutex<Estado>,
    root: ID3D12RootSignature,
    reduzir: ID3D12PipelineState,
    compor: ID3D12PipelineState,
    imagem: [u32; 2],
    formato: DXGI_FORMAT,
    trab: [u32; 2],
    _envio: ID3D12Resource,
}

// SAFETY: objetos do host, que são livres entre threads; o estado é usado sob o Mutex
// (e por quem tem o lado que apresenta, em [`crate::dlssfg`]).
unsafe impl Send for Context {}
// SAFETY: como acima.
unsafe impl Sync for Context {}

fn e<T>(r: windows::core::Result<T>, ctx: &str) -> R<T> {
    r.map_err(|x| format!("{ctx}: {x}"))
}

fn uav_tudo(list: &ID3D12GraphicsCommandList) {
    // SAFETY: uma lista aberta.
    unsafe { list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]) };
}

impl Context {
    /// Monta a rede para imagens de `imagem` no formato `formato`; a carga dos pesos é
    /// gravada em `list`.
    pub(crate) fn make(list: &ID3D12GraphicsCommandList, imagem: [u32; 2], formato: DXGI_FORMAT, quantos: u32) -> R<Context> {
        let host = crate::host::host().ok_or("sem host")?;
        let dev = &host.device;
        let caminho = pesos_para(quantos).ok_or("sem pasta do motor")?;
        let bytes = std::fs::read(&caminho).map_err(|x| format!("{}: {x}", caminho.display()))?;
        let pesos = Pesos::ler(&bytes)?;
        let trab = trabalho(imagem[0], imagem[1]);
        let rede = Rede::nova(dev, &pesos, trab[0], trab[1], RODIZIO * 3)?;
        // A carga dos pesos e o início do DirectML, nesta lista; o envio fica vivo com o contexto.
        rede.gravar_inicio(list)?;
        let envio = rede.envio().ok_or("sem envio dos pesos")?;

        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(imagem[0]),
            Height: imagem[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: formato,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let anterior = crate::dlssfg::texture(&desc, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE).ok_or("sem textura do quadro anterior")?;

        // Assinatura: constantes, tabela (t0 t1, u0) e três buffers (u1 u2 u3).
        let srv = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 2,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        };
        let uav = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 2,
        };
        let faixas = [srv, uav];
        let mut params = vec![
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 6 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 2, pDescriptorRanges: faixas.as_ptr() },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        for i in 1..4 {
            params.push(D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: i, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            });
        }
        let rd = D3D12_ROOT_SIGNATURE_DESC { NumParameters: params.len() as u32, pParameters: params.as_ptr(), ..Default::default() };
        let mut blob = None;
        // SAFETY: a descrição vive durante a chamada.
        e(
            unsafe {
                D3D12SerializeRootSignature(&rd, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
            },
            "assinatura da Chimas Gen",
        )?;
        let blob = blob.ok_or("assinatura vazia")?;
        // SAFETY: os bytes do blob.
        let root: ID3D12RootSignature = e(
            unsafe { dev.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())) },
            "assinatura raiz da Chimas Gen",
        )?;
        let pso = |nome: &str| -> R<ID3D12PipelineState> {
            let ent = std::ffi::CString::new(nome).unwrap_or_default();
            let code = crate::host::compile(HLSL_TELA, windows::core::PCSTR(ent.as_ptr().cast()), windows::core::s!("cs_5_1"))
                .map_err(|x| format!("shader {nome}: {x}"))?;
            let mut d = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            // SAFETY: a descrição e o código vivem durante a chamada.
            let p = unsafe { dev.CreateComputePipelineState(&d) };
            // SAFETY: a referência que a descrição tomou.
            unsafe { ManuallyDrop::drop(&mut d.pRootSignature) };
            e(p, nome)
        };
        let (reduzir, compor) = (pso("reduzir")?, pso("compor")?);
        tracing::info!(
            imagem = format_args!("{}x{} formato {}", imagem[0], imagem[1], formato.0),
            trabalho = format_args!("{}x{}", trab[0], trab[1]),
            escalas = ?pesos.escalas,
            larguras = ?pesos.larguras,
            pesos = %caminho.display(),
            "Chimas Gen: rede montada pelo DirectML"
        );
        Ok(Context {
            estado: Mutex::new(Estado { rede, anterior, historia: 0, vez: 0 }),
            root,
            reduzir,
            compor,
            imagem,
            formato,
            trab,
            _envio: envio,
        })
    }

    /// Gera em cada uma das `saidas` (estado de acesso não ordenado) um quadro entre o
    /// anterior e `quadro` (o novo, estado de leitura por shader fora de pixel), nos
    /// instantes 1/(n+1), 2/(n+1)... (com pesos sem o instante, só uma: o meio).
    /// `zerar`: a cena recomeçou, sem quadro anterior válido.
    pub(crate) fn generate(&self, list: &ID3D12GraphicsCommandList, quadro: &ID3D12Resource, saidas: &[ID3D12Resource], zerar: bool) -> R<()> {
        let n = if self.estado.lock().unwrap_or_else(|x| x.into_inner()).rede.tem_tempo() { saidas.len() } else { saidas.len().min(1) };
        if n == 0 {
            return Err("nenhum quadro para gerar".into());
        }
        let host = crate::host::host().ok_or("sem host")?;
        let dev = &host.device;
        let mut est = self.estado.lock().unwrap_or_else(|x| x.into_inner());
        let zerar = zerar || est.historia == 0;
        est.rede.girar();
        let [wf, hf] = self.imagem;
        let [w, h] = self.trab;

        // Descritores de cada quadro gerado: C, A (o próprio C sem história) e a saída.
        let inc = u64::from(unsafe { dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) });
        // SAFETY: o heap da rede.
        let (cpu0, gpu0) = unsafe { (est.rede.heap.GetCPUDescriptorHandleForHeapStart(), est.rede.heap.GetGPUDescriptorHandleForHeapStart()) };
        let mut bases = Vec::with_capacity(n);
        for _ in 0..n {
            bases.push(u64::from(est.rede.extra + (est.vez % RODIZIO) * 3));
            est.vez = est.vez.wrapping_add(1);
        }
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: self.formato,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: self.formato,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let anterior = if zerar { quadro } else { &est.anterior };
        for (&base, saida) in bases.iter().zip(saidas) {
            let cpu = |k: u64| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu0.ptr + ((base + k) * inc) as usize };
            // SAFETY: lugares nossos do heap, que nenhuma lista na placa usa (rodízio).
            unsafe {
                dev.CreateShaderResourceView(quadro, Some(&srv), cpu(0));
                dev.CreateShaderResourceView(anterior, Some(&srv), cpu(1));
                dev.CreateUnorderedAccessView(saida, None, Some(&uav), cpu(2));
            }
        }
        let g = |n: u32| n.div_ceil(8);
        let rede = &est.rede;
        let ligar = |k: [u32; 6], b: [&ID3D12Resource; 3], base: u64| {
            let tabela = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu0.ptr + base * inc };
            // SAFETY: uma lista aberta, nossos objetos.
            unsafe {
                list.SetDescriptorHeaps(&[Some(rede.heap.clone())]);
                list.SetComputeRootSignature(&self.root);
                list.SetComputeRoot32BitConstants(0, 6, k.as_ptr().cast(), 0);
                list.SetComputeRootDescriptorTable(1, tabela);
                for (i, r) in b.iter().enumerate() {
                    list.SetComputeRootUnorderedAccessView(2 + i as u32, r.GetGPUVirtualAddress());
                }
            }
        };

        // 1) Reduzir C (e, sem história, também A e P).
        ligar([wf, hf, w, h, zerar as u32, 0], [&rede.c, &rede.a, &rede.p], bases[0]);
        // SAFETY: uma lista aberta.
        unsafe {
            list.SetPipelineState(&self.reduzir);
            list.Dispatch(g(w), g(h), 1);
        }
        uav_tudo(list);
        for (k, &base) in bases.iter().enumerate() {
            // 2) A rede, no instante deste quadro.
            rede.gravar(list, (k + 1) as f32 / (n + 1) as f32);
            // 3) O quadro gerado em tamanho cheio.
            ligar([wf, hf, w, h, 0, rede.tem_acabamento() as u32], [&rede.fl, &rede.mk, &rede.oh], base);
            // SAFETY: uma lista aberta.
            unsafe {
                list.SetPipelineState(&self.compor);
                list.Dispatch(g(wf), g(hf), 1);
            }
            uav_tudo(list);
        }
        // 4) C vira o quadro anterior em tamanho cheio.
        // SAFETY: uma lista aberta; o quadro em leitura e a nossa cópia em repouso.
        unsafe {
            list.ResourceBarrier(&[
                crate::host::transition(quadro, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_SOURCE),
                crate::host::transition(&est.anterior, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST),
            ]);
            list.CopyResource(&est.anterior, quadro);
            list.ResourceBarrier(&[
                crate::host::transition(quadro, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
                crate::host::transition(&est.anterior, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            ]);
        }
        est.historia = 2;
        Ok(())
    }
}
