//! Chimas Gen pelo DirectML do Windows (escrita para o ROCKSTCHE): as convoluções em grafos do DirectML (FP16),
//! o resto (reduzir, puxar A e C pelo movimento, somar, misturar) nos shaders de
//! `chimas.hlsl`. Grava tudo numa lista de comandos D3D12 de quem chama.
//!
//! Entradas: A, C e P (o quadro antes de A) em buffers float de canais separados
//! (3 x H x W, 0..1). Saída: o quadro do meio no buffer `saida` (mesmo formato).

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::ManuallyDrop;

use windows::core::{Interface, PCSTR};
use windows::Win32::AI::MachineLearning::DirectML::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

#[path = "../chimasup/rede.rs"]
pub(crate) mod upscaler;

pub(crate) type R<T> = Result<T, String>;

fn e<T>(r: windows::core::Result<T>, ctx: &str) -> R<T> {
    r.map_err(|x| format!("{ctx}: {x}"))
}

// ---------------------------------------------------------------- pesos

pub struct Pesos {
    pub escalas: Vec<u32>,
    pub larguras: Vec<u32>,
    pub anterior: bool,
    /// A rede recebe o instante do quadro inventado (o 3x: qualquer t entre A e C).
    pub tempo: bool,
    pub rc: u32,
    pub refina: bool,
    tensores: HashMap<String, (Vec<u32>, u64)>,
    pub dados: Vec<u8>,
}

impl Pesos {
    /// Lê o arquivo de `exportar.py`.
    pub fn ler(bytes: &[u8]) -> R<Pesos> {
        if bytes.len() < 12 || &bytes[..8] != b"CHIMAS01" {
            return Err("arquivo de pesos não é da Chimas Gen".into());
        }
        let n = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let txt = std::str::from_utf8(&bytes[12..12 + n]).map_err(|_| "texto dos pesos inválido")?;
        let dados = bytes[12 + n..].to_vec();
        let mut p = Pesos { escalas: vec![], larguras: vec![], anterior: false, tempo: false, rc: 24, refina: false, tensores: HashMap::new(), dados };
        for linha in txt.lines() {
            let c: Vec<&str> = linha.split_whitespace().collect();
            if c.is_empty() {
                continue;
            }
            if c[0] == "cfg" {
                let lista = |s: &str| s.split(',').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
                for k in (1..c.len()).step_by(2) {
                    match c[k] {
                        "scales" => p.escalas = lista(c[k + 1]),
                        "width" => p.larguras = lista(c[k + 1]),
                        "anterior" => p.anterior = c[k + 1] == "1",
                        "tempo" => p.tempo = c[k + 1] == "1",
                        "rc" => p.rc = c[k + 1].parse().unwrap_or(24),
                        _ => {}
                    }
                }
            } else {
                let nums: Vec<u64> = c[1..].iter().map(|x| x.parse().unwrap_or(0)).collect();
                let (dims, off) = nums.split_at(nums.len() - 1);
                p.tensores.insert(c[0].to_string(), (dims.iter().map(|&d| d as u32).collect(), off[0]));
            }
        }
        p.refina = p.tensores.contains_key("refine.d1.1.weight");
        if p.escalas.is_empty() || p.escalas.len() != p.larguras.len() {
            return Err("configuração da rede incompleta".into());
        }
        Ok(p)
    }

    fn t(&self, nome: &str) -> R<(Vec<u32>, u64)> {
        self.tensores.get(nome).cloned().ok_or_else(|| format!("peso {nome} não está no arquivo"))
    }
}

// ---------------------------------------------------------------- grafos do DirectML

struct TD {
    sizes: [u32; 4],
    strides: [u32; 4],
    b: DML_BUFFER_TENSOR_DESC,
    d: DML_TENSOR_DESC,
}

fn bytes_de(sizes: [u32; 4], strides: Option<[u32; 4]>) -> u64 {
    let n: u64 = match strides {
        Some(s) => sizes.iter().zip(s).map(|(&a, b)| (a as u64 - 1) * b as u64).sum::<u64>() + 1,
        None => sizes.iter().map(|&a| a as u64).product(),
    };
    (n * 2 + 3) & !3
}

fn td(sizes: [u32; 4], strides: Option<[u32; 4]>) -> Box<TD> {
    let mut t = Box::new(TD { sizes, strides: strides.unwrap_or([0; 4]), b: Default::default(), d: Default::default() });
    t.b = DML_BUFFER_TENSOR_DESC {
        DataType: DML_TENSOR_DATA_TYPE_FLOAT16,
        Flags: DML_TENSOR_FLAG_NONE,
        DimensionCount: 4,
        Sizes: t.sizes.as_ptr(),
        Strides: if strides.is_some() { t.strides.as_ptr() } else { std::ptr::null() },
        TotalTensorSizeInBytes: bytes_de(sizes, strides),
        GuaranteedBaseOffsetAlignment: 0,
    };
    t.d = DML_TENSOR_DESC { Type: DML_TENSOR_TYPE_BUFFER, Desc: &t.b as *const _ as *const c_void };
    t
}

#[derive(Clone, Copy)]
enum F {
    /// Entrada do grafo (0 = a imagem de entrada).
    E(u32),
    /// Saída de um nó.
    N(u32),
}

struct Grafo<'a> {
    dml: &'a IDMLDevice,
    pesos: &'a Pesos,
    nos: Vec<IDMLOperator>,
    ent: Vec<DML_INPUT_GRAPH_EDGE_DESC>,
    mei: Vec<DML_INTERMEDIATE_GRAPH_EDGE_DESC>,
    /// Por entrada do grafo: None = a imagem (de quem chama); Some = um peso (deslocamento, bytes).
    entradas: Vec<Option<(u64, u64)>>,
}

impl<'a> Grafo<'a> {
    fn novo(dml: &'a IDMLDevice, pesos: &'a Pesos) -> Self {
        Grafo { dml, pesos, nos: vec![], ent: vec![], mei: vec![], entradas: vec![None] }
    }

    fn ligar(&mut self, de: F, no: u32, idx: u32) {
        match de {
            F::E(i) => self.ent.push(DML_INPUT_GRAPH_EDGE_DESC { GraphInputIndex: i, ToNodeIndex: no, ToNodeInputIndex: idx, Name: PCSTR::null() }),
            F::N(n) => self.mei.push(DML_INTERMEDIATE_GRAPH_EDGE_DESC {
                FromNodeIndex: n,
                FromNodeOutputIndex: 0,
                ToNodeIndex: no,
                ToNodeInputIndex: idx,
                Name: PCSTR::null(),
            }),
        }
    }

    fn peso(&mut self, nome: &str, sizes: [u32; 4], strides: Option<[u32; 4]>) -> R<F> {
        let (_, off) = self.pesos.t(nome)?;
        self.entradas.push(Some((off, bytes_de(sizes, strides))));
        Ok(F::E(self.entradas.len() as u32 - 1))
    }

    fn criar(&mut self, tipo: DML_OPERATOR_TYPE, desc: *const c_void) -> R<u32> {
        let od = DML_OPERATOR_DESC { Type: tipo, Desc: desc };
        let mut op: Option<IDMLOperator> = None;
        e(unsafe { self.dml.CreateOperator(&od, &mut op) }, "DirectML: operador")?;
        self.nos.push(op.ok_or("DirectML: operador vazio")?);
        Ok(self.nos.len() as u32 - 1)
    }

    /// Convolução 3x3 (pad 1) ou transposta 4x4 (passo 2, pad 1), com viés.
    fn conv(&mut self, x: F, xs: [u32; 4], nome: &str, passo: u32, transposta: bool) -> R<(F, [u32; 4])> {
        let (dims, _) = self.pesos.t(&format!("{nome}.weight"))?;
        let k = dims[2];
        let cout = if transposta { dims[1] } else { dims[0] };
        let (oh, ow) = if transposta {
            ((xs[2] - 1) * passo + k - 2, (xs[3] - 1) * passo + k - 2)
        } else {
            ((xs[2] + 2 - k) / passo + 1, (xs[3] + 2 - k) / passo + 1)
        };
        let os = [1, cout, oh, ow];
        let wd = [dims[0], dims[1], dims[2], dims[3]];
        let fw = self.peso(&format!("{nome}.weight"), wd, None)?;
        let fb = self.peso(&format!("{nome}.bias"), [1, cout, 1, 1], None)?;
        let (ti, tw, tb, to) = (td(xs, None), td(wd, None), td([1, cout, 1, 1], None), td(os, None));
        let st = [passo, passo];
        let di = [1u32, 1];
        let pa = [1u32, 1];
        let op0 = [0u32, 0];
        let d = DML_CONVOLUTION_OPERATOR_DESC {
            InputTensor: &ti.d,
            FilterTensor: &tw.d,
            BiasTensor: &tb.d,
            OutputTensor: &to.d,
            Mode: DML_CONVOLUTION_MODE_CROSS_CORRELATION,
            Direction: if transposta { DML_CONVOLUTION_DIRECTION_BACKWARD } else { DML_CONVOLUTION_DIRECTION_FORWARD },
            DimensionCount: 2,
            Strides: st.as_ptr(),
            Dilations: di.as_ptr(),
            StartPadding: pa.as_ptr(),
            EndPadding: pa.as_ptr(),
            OutputPadding: op0.as_ptr(),
            GroupCount: 1,
            FusedActivation: std::ptr::null(),
        };
        let n = self.criar(DML_OPERATOR_CONVOLUTION, &d as *const _ as *const c_void)?;
        self.ligar(x, n, 0);
        self.ligar(fw, n, 1);
        self.ligar(fb, n, 2);
        Ok((F::N(n), os))
    }

    fn prelu(&mut self, x: F, xs: [u32; 4], nome: &str) -> R<F> {
        let st = Some([0, 1, 0, 0]);
        let fs = self.peso(nome, xs, st)?;
        let (ti, ts, to) = (td(xs, None), td(xs, st), td(xs, None));
        let d = DML_ACTIVATION_PARAMETERIZED_RELU_OPERATOR_DESC { InputTensor: &ti.d, SlopeTensor: &ts.d, OutputTensor: &to.d };
        let n = self.criar(DML_OPERATOR_ACTIVATION_PARAMETERIZED_RELU, &d as *const _ as *const c_void)?;
        self.ligar(x, n, 0);
        self.ligar(fs, n, 1);
        Ok(F::N(n))
    }

    fn conv_p(&mut self, x: F, xs: [u32; 4], nome: &str, passo: u32) -> R<(F, [u32; 4])> {
        let (y, ys) = self.conv(x, xs, &format!("{nome}.0"), passo, false)?;
        Ok((self.prelu(y, ys, &format!("{nome}.1.w"))?, ys))
    }

    fn soma(&mut self, a: F, b: F, xs: [u32; 4]) -> R<F> {
        let (ta, tb, to) = (td(xs, None), td(xs, None), td(xs, None));
        let d = DML_ELEMENT_WISE_ADD_OPERATOR_DESC { ATensor: &ta.d, BTensor: &tb.d, OutputTensor: &to.d };
        let n = self.criar(DML_OPERATOR_ELEMENT_WISE_ADD, &d as *const _ as *const c_void)?;
        self.ligar(a, n, 0);
        self.ligar(b, n, 1);
        Ok(F::N(n))
    }

    fn amplia(&mut self, x: F, xs: [u32; 4]) -> R<(F, [u32; 4])> {
        let os = [xs[0], xs[1], xs[2] * 2, xs[3] * 2];
        let (ti, to) = (td(xs, None), td(os, None));
        let sc = [1.0f32, 1.0, 2.0, 2.0];
        let io = [0.5f32; 4];
        let oo = [-0.5f32; 4];
        let d = DML_RESAMPLE1_OPERATOR_DESC {
            InputTensor: &ti.d,
            OutputTensor: &to.d,
            InterpolationMode: DML_INTERPOLATION_MODE_LINEAR,
            DimensionCount: 4,
            Scales: sc.as_ptr(),
            InputPixelOffsets: io.as_ptr(),
            OutputPixelOffsets: oo.as_ptr(),
        };
        let n = self.criar(DML_OPERATOR_RESAMPLE1, &d as *const _ as *const c_void)?;
        self.ligar(x, n, 0);
        Ok((F::N(n), os))
    }

    fn junta(&mut self, a: F, as_: [u32; 4], b: F, bs: [u32; 4]) -> R<(F, [u32; 4])> {
        let os = [1, as_[1] + bs[1], as_[2], as_[3]];
        let (ta, tb, to) = (td(as_, None), td(bs, None), td(os, None));
        let ins = [ta.d, tb.d];
        let d = DML_JOIN_OPERATOR_DESC { InputCount: 2, InputTensors: ins.as_ptr(), OutputTensor: &to.d, Axis: 1 };
        let n = self.criar(DML_OPERATOR_JOIN, &d as *const _ as *const c_void)?;
        self.ligar(a, n, 0);
        self.ligar(b, n, 1);
        Ok((F::N(n), os))
    }

    fn compilar(self, saida: F) -> R<(IDMLCompiledOperator, Vec<Option<(u64, u64)>>)> {
        self.compilar_saidas(&[saida])
    }

    fn compilar_saidas(self, saidas: &[F]) -> R<(IDMLCompiledOperator, Vec<Option<(u64, u64)>>)> {
        let out = saidas.iter().enumerate().map(|(i, &saida)| {
            let F::N(no) = saida else { return Err("saída do grafo sem nó".to_owned()) };
            Ok(DML_OUTPUT_GRAPH_EDGE_DESC { FromNodeIndex: no, FromNodeOutputIndex: 0, GraphOutputIndex: i as u32, Name: PCSTR::null() })
        }).collect::<R<Vec<_>>>()?;
        let nos: Vec<DML_OPERATOR_GRAPH_NODE_DESC> = self
            .nos
            .iter()
            .map(|o| DML_OPERATOR_GRAPH_NODE_DESC { Operator: ManuallyDrop::new(Some(o.clone())), Name: PCSTR::null() })
            .collect();
        let gnos: Vec<DML_GRAPH_NODE_DESC> = nos
            .iter()
            .map(|n| DML_GRAPH_NODE_DESC { Type: DML_GRAPH_NODE_TYPE_OPERATOR, Desc: n as *const _ as *const c_void })
            .collect();
        let ge: Vec<DML_GRAPH_EDGE_DESC> =
            self.ent.iter().map(|x| DML_GRAPH_EDGE_DESC { Type: DML_GRAPH_EDGE_TYPE_INPUT, Desc: x as *const _ as *const c_void }).collect();
        let gm: Vec<DML_GRAPH_EDGE_DESC> = self
            .mei
            .iter()
            .map(|x| DML_GRAPH_EDGE_DESC { Type: DML_GRAPH_EDGE_TYPE_INTERMEDIATE, Desc: x as *const _ as *const c_void })
            .collect();
        let go: Vec<_> = out.iter()
            .map(|x| DML_GRAPH_EDGE_DESC { Type: DML_GRAPH_EDGE_TYPE_OUTPUT, Desc: x as *const _ as *const c_void })
            .collect();
        let gd = DML_GRAPH_DESC {
            InputCount: self.entradas.len() as u32,
            OutputCount: go.len() as u32,
            NodeCount: gnos.len() as u32,
            Nodes: gnos.as_ptr(),
            InputEdgeCount: ge.len() as u32,
            InputEdges: ge.as_ptr(),
            OutputEdgeCount: go.len() as u32,
            OutputEdges: go.as_ptr(),
            IntermediateEdgeCount: gm.len() as u32,
            IntermediateEdges: gm.as_ptr(),
        };
        let d1: IDMLDevice1 = e(self.dml.cast(), "DirectML 1")?;
        let mut c: Option<IDMLCompiledOperator> = None;
        let r = unsafe { d1.CompileGraph(&gd, DML_EXECUTION_FLAG_ALLOW_HALF_PRECISION_COMPUTATION, &mut c) };
        for mut n in nos {
            unsafe { ManuallyDrop::drop(&mut n.Operator) };
        }
        e(r, "DirectML: compilar o grafo")?;
        Ok((c.ok_or("grafo compilado vazio")?, self.entradas))
    }
}

// ---------------------------------------------------------------- recursos D3D12

pub fn buffer(dev: &ID3D12Device, bytes: u64, heap: D3D12_HEAP_TYPE, uav: bool) -> R<ID3D12Resource> {
    let hp = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes.max(256),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if uav { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        Alignment: 0,
    };
    let estado = match heap {
        D3D12_HEAP_TYPE_UPLOAD => D3D12_RESOURCE_STATE_GENERIC_READ,
        D3D12_HEAP_TYPE_READBACK => D3D12_RESOURCE_STATE_COPY_DEST,
        _ => D3D12_RESOURCE_STATE_COMMON,
    };
    let mut r: Option<ID3D12Resource> = None;
    e(unsafe { dev.CreateCommittedResource(&hp, D3D12_HEAP_FLAG_NONE, &desc, estado, None, &mut r) }, "buffer")?;
    r.ok_or_else(|| "buffer vazio".into())
}

fn compilar_hlsl(fonte: &str, entrada: &str) -> R<Vec<u8>> {
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    let ent = std::ffi::CString::new(entrada).unwrap();
    let mut code: Option<ID3DBlob> = None;
    let mut erros: Option<ID3DBlob> = None;
    let r = unsafe {
        D3DCompile(
            fonte.as_ptr().cast(),
            fonte.len(),
            windows::core::s!("chimas"),
            None,
            None,
            PCSTR(ent.as_ptr().cast()),
            windows::core::s!("cs_5_1"),
            0,
            0,
            &mut code,
            Some(&mut erros),
        )
    };
    if let Err(x) = r {
        let msg = erros
            .map(|b| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())).into_owned() })
            .unwrap_or_default();
        return Err(format!("shader {entrada}: {x} {msg}"));
    }
    let b = code.ok_or("shader vazio")?;
    Ok(unsafe { std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()) }.to_vec())
}

// ---------------------------------------------------------------- o DirectML do Windows

/// O DirectML do sistema (System32\\DirectML.dll), carregado na primeira vez: sem ele
/// a Chimas Gen não está disponível, e o resto do motor não depende dele.
fn criar_dml(dev: &ID3D12Device) -> R<IDMLDevice> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type Criar = unsafe extern "system" fn(*mut c_void, DML_CREATE_DEVICE_FLAGS, *const windows::core::GUID, *mut *mut c_void) -> windows::core::HRESULT;
    let dll = e(unsafe { LoadLibraryExW(windows::core::w!("DirectML.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }, "DirectML.dll do Windows")?;
    let f = unsafe { GetProcAddress(dll, windows::core::s!("DMLCreateDevice")) }.ok_or("DirectML.dll sem DMLCreateDevice")?;
    let criar: Criar = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Criar>(f) };
    let mut p = std::ptr::null_mut();
    e(unsafe { criar(dev.as_raw(), DML_CREATE_DEVICE_FLAG_NONE, &IDMLDevice::IID, &mut p) }.ok(), "DirectML")?;
    if p.is_null() {
        return Err("DirectML vazio".into());
    }
    Ok(unsafe { IDMLDevice::from_raw(p) })
}

// ---------------------------------------------------------------- a rede

struct Passo {
    comp: IDMLCompiledOperator,
    tabela: IDMLBindingTable,
    _persist: Option<ID3D12Resource>,
}

/// Ligação de um bloco (escala) ou do acabamento.
struct Escala {
    s: u32,
    w: u32,
    h: u32,
    ow: u32,
    oh: u32,
}

pub struct Rede {
    pub w: u32,
    pub h: u32,
    anterior: bool,
    tempo: bool,
    refina: bool,
    escalas: Vec<Escala>,
    passos: Vec<Passo>,
    init: Option<(IDMLOperatorInitializer, IDMLBindingTable)>,
    rec: IDMLCommandRecorder,
    pub heap: ID3D12DescriptorHeap,
    /// O primeiro dos lugares a mais do heap.
    pub extra: u32,
    _pesos: ID3D12Resource,
    pesos_up: Option<ID3D12Resource>,
    _temp: Option<ID3D12Resource>,
    root: ID3D12RootSignature,
    pso: [ID3D12PipelineState; 4],
    pub a: ID3D12Resource,
    pub c: ID3D12Resource,
    pub p: ID3D12Resource,
    pub fl: ID3D12Resource,
    pub mk: ID3D12Resource,
    xh: ID3D12Resource,
    /// A saída do acabamento (FP16, 3 x H x W) depois de `gravar`.
    pub oh: ID3D12Resource,
    /// Base da mistura e, no fim, o quadro do meio (float, 3 x H x W).
    pub saida: ID3D12Resource,
    _dml: IDMLDevice,
}

const HLSL: &str = include_str!("chimas.hlsl");

fn uav_tudo(list: &ID3D12GraphicsCommandList) {
    unsafe { list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]) };
}

impl Rede {
    /// Monta a rede para imagens de trabalho de `w` x `h` (múltiplos de 32).
    pub fn nova(dev: &ID3D12Device, pesos: &Pesos, w: u32, h: u32, extra: u32) -> R<Rede> {
        if w % 32 != 0 || h % 32 != 0 {
            return Err(format!("tamanho de trabalho {w}x{h} não é múltiplo de 32"));
        }
        let dml = criar_dml(dev)?;
        let ext = if pesos.anterior { 3 } else { 0 } + u32::from(pesos.tempo);

        // Grafos: um por escala e o acabamento.
        let mut grafos = vec![];
        let mut escalas = vec![];
        let (mut maxx, mut maxo) = (0u64, 0u64);
        for (k, &s) in pesos.escalas.iter().enumerate() {
            let (bw, bh) = (w / s, h / s);
            let cin = if k == 0 { 6 } else { 17 } + ext;
            let xs = [1, cin, bh, bw];
            let mut g = Grafo::novo(&dml, pesos);
            let b = format!("blocks.{k}");
            let (f, fs) = g.conv_p(F::E(0), xs, &format!("{b}.down.0"), 2)?;
            let (f, fs) = g.conv_p(f, fs, &format!("{b}.down.1"), 2)?;
            let mut x = f;
            for i in 0..6 {
                x = g.conv_p(x, fs, &format!("{b}.body.{i}"), 1)?.0;
            }
            let x = g.soma(x, f, fs)?;
            let (o, os) = g.conv(x, fs, &format!("{b}.up"), 2, true)?;
            grafos.push((g.compilar(o)?, bytes_de(xs, None), bytes_de(os, None)));
            maxx = maxx.max(bytes_de(xs, None));
            maxo = maxo.max(bytes_de(os, None));
            escalas.push(Escala { s, w: bw, h: bh, ow: os[3], oh: os[2] });
        }
        if pesos.refina {
            let xs = [1, 17 + ext, h, w];
            let mut g = Grafo::novo(&dml, pesos);
            let (e1, s1) = g.conv_p(F::E(0), xs, "refine.e1.0", 1)?;
            let (e1, s1) = g.conv_p(e1, s1, "refine.e1.1", 1)?;
            let (e2, s2) = g.conv_p(e1, s1, "refine.e2.0", 2)?;
            let (e2, s2) = g.conv_p(e2, s2, "refine.e2.1", 1)?;
            let (e3, s3) = g.conv_p(e2, s2, "refine.e3.0", 2)?;
            let (e3, s3) = g.conv_p(e3, s3, "refine.e3.1", 1)?;
            let (u, us) = g.amplia(e3, s3)?;
            let (j, js) = g.junta(u, us, e2, s2)?;
            let (d2, t2) = g.conv_p(j, js, "refine.d2.0", 1)?;
            let (d2, t2) = g.conv_p(d2, t2, "refine.d2.1", 1)?;
            let (u, us) = g.amplia(d2, t2)?;
            let (j, js) = g.junta(u, us, e1, s1)?;
            let (d1, t1) = g.conv_p(j, js, "refine.d1.0", 1)?;
            let (o, os) = g.conv(d1, t1, "refine.d1.1", 1, false)?;
            grafos.push((g.compilar(o)?, bytes_de(xs, None), bytes_de(os, None)));
            maxx = maxx.max(bytes_de(xs, None));
            maxo = maxo.max(bytes_de(os, None));
        }

        // Buffers.
        let img = 3 * (w * h) as u64 * 4;
        let up = |b| buffer(dev, b, D3D12_HEAP_TYPE_DEFAULT, true);
        let (a, c, p, saida) = (up(img)?, up(img)?, up(img)?, up(img)?);
        let fl = up(4 * (w * h) as u64 * 4)?;
        let mk = up((w * h) as u64 * 4)?;
        let xh = up(maxx)?;
        let oh = up(maxo)?;
        let pb = buffer(dev, pesos.dados.len() as u64, D3D12_HEAP_TYPE_DEFAULT, true)?;
        let pu = buffer(dev, pesos.dados.len() as u64, D3D12_HEAP_TYPE_UPLOAD, false)?;
        unsafe {
            let mut ptr = std::ptr::null_mut();
            e(pu.Map(0, None, Some(&mut ptr)), "mapear pesos")?;
            std::ptr::copy_nonoverlapping(pesos.dados.as_ptr(), ptr.cast::<u8>(), pesos.dados.len());
            pu.Unmap(0, None);
        }

        // Inicializador, recursos permanentes e temporários, tabelas de ligação.
        let comps: Vec<Option<IDMLCompiledOperator>> = grafos.iter().map(|g| Some(g.0 .0.clone())).collect();
        let init: IDMLOperatorInitializer = e(unsafe { dml.CreateOperatorInitializer(Some(&comps)) }, "inicializador")?;
        let ip = unsafe { init.GetBindingProperties() };
        let props: Vec<DML_BINDING_PROPERTIES> = grafos.iter().map(|g| unsafe { g.0 .0.GetBindingProperties() }).collect();
        let ndesc = ip.RequiredDescriptorCount + props.iter().map(|p| p.RequiredDescriptorCount).sum::<u32>() + extra;
        let heap: ID3D12DescriptorHeap = e(
            unsafe {
                dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: ndesc.max(1),
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
            },
            "heap de descritores",
        )?;
        let inc = unsafe { dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) } as u64;
        let (cpu0, gpu0) = unsafe { (heap.GetCPUDescriptorHandleForHeapStart(), heap.GetGPUDescriptorHandleForHeapStart()) };
        let mut slot = 0u64;
        let mut tabela = |disp: IDMLDispatchable, n: u32| -> R<IDMLBindingTable> {
            let d = DML_BINDING_TABLE_DESC {
                Dispatchable: ManuallyDrop::new(Some(disp)),
                CPUDescriptorHandle: D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu0.ptr + (slot * inc) as usize },
                GPUDescriptorHandle: D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu0.ptr + slot * inc },
                SizeInDescriptors: n,
            };
            slot += n as u64;
            let mut d = d;
            let t = unsafe { dml.CreateBindingTable(Some(&d)) };
            unsafe { ManuallyDrop::drop(&mut d.Dispatchable) };
            e(t, "tabela de ligação")
        };
        let maxtemp = props.iter().map(|p| p.TemporaryResourceSize).chain([ip.TemporaryResourceSize]).max().unwrap_or(0);
        let temp = if maxtemp > 0 { Some(up(maxtemp)?) } else { None };
        let bb = |r: &ID3D12Resource, off: u64, n: u64| DML_BUFFER_BINDING { Buffer: ManuallyDrop::new(Some(r.clone())), Offset: off, SizeInBytes: n };
        let solta = |v: Vec<DML_BUFFER_BINDING>| {
            for mut b in v {
                unsafe { ManuallyDrop::drop(&mut b.Buffer) };
            }
        };

        let mut passos = vec![];
        let mut persist_init: Vec<Option<ID3D12Resource>> = vec![];
        for (((comp, entradas), xb, ob), pr) in grafos.into_iter().zip(&props) {
            let t = tabela(e(comp.cast(), "despachável")?, pr.RequiredDescriptorCount)?;
            let mut bins: Vec<DML_BUFFER_BINDING> = entradas
                .iter()
                .map(|en| match en {
                    None => bb(&xh, 0, xb),
                    Some((off, n)) => bb(&pb, *off, *n),
                })
                .collect();
            let descs: Vec<DML_BINDING_DESC> =
                bins.iter().map(|b| DML_BINDING_DESC { Type: DML_BINDING_TYPE_BUFFER, Desc: b as *const _ as *const c_void }).collect();
            unsafe { t.BindInputs(Some(&descs)) };
            let ob_ = vec![bb(&oh, 0, ob)];
            let od = [DML_BINDING_DESC { Type: DML_BINDING_TYPE_BUFFER, Desc: &ob_[0] as *const _ as *const c_void }];
            unsafe { t.BindOutputs(Some(&od)) };
            let mut extra = vec![];
            if pr.TemporaryResourceSize > 0 {
                let tb = bb(temp.as_ref().unwrap(), 0, pr.TemporaryResourceSize);
                unsafe { t.BindTemporaryResource(Some(&DML_BINDING_DESC { Type: DML_BINDING_TYPE_BUFFER, Desc: &tb as *const _ as *const c_void })) };
                extra.push(tb);
            }
            let persist = if pr.PersistentResourceSize > 0 { Some(up(pr.PersistentResourceSize)?) } else { None };
            if let Some(ps) = &persist {
                let pbb = bb(ps, 0, pr.PersistentResourceSize);
                unsafe { t.BindPersistentResource(Some(&DML_BINDING_DESC { Type: DML_BINDING_TYPE_BUFFER, Desc: &pbb as *const _ as *const c_void })) };
                extra.push(pbb);
            }
            bins.extend(extra);
            solta(bins);
            solta(ob_);
            persist_init.push(persist.clone());
            passos.push(Passo { comp, tabela: t, _persist: persist });
        }
        // O inicializador escreve os recursos permanentes de cada grafo.
        let it = tabela(e(init.cast(), "despachável")?, ip.RequiredDescriptorCount)?;
        let pbs: Vec<Option<DML_BUFFER_BINDING>> =
            persist_init.iter().zip(&props).map(|(r, p)| r.as_ref().map(|r| bb(r, 0, p.PersistentResourceSize))).collect();
        let pds: Vec<DML_BINDING_DESC> = pbs
            .iter()
            .map(|b| match b {
                Some(b) => DML_BINDING_DESC { Type: DML_BINDING_TYPE_BUFFER, Desc: b as *const _ as *const c_void },
                None => DML_BINDING_DESC { Type: DML_BINDING_TYPE_NONE, Desc: std::ptr::null() },
            })
            .collect();
        unsafe { it.BindOutputs(Some(&pds)) };
        if ip.TemporaryResourceSize > 0 {
            let tb = bb(temp.as_ref().unwrap(), 0, ip.TemporaryResourceSize);
            unsafe { it.BindTemporaryResource(Some(&DML_BINDING_DESC { Type: DML_BINDING_TYPE_BUFFER, Desc: &tb as *const _ as *const c_void })) };
            solta(vec![tb]);
        }
        solta(pbs.into_iter().flatten().collect());
        let rec: IDMLCommandRecorder = e(unsafe { dml.CreateCommandRecorder() }, "gravador")?;

        // Shaders de ligação.
        let mut params = vec![D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 12 } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }];
        for i in 0..8 {
            params.push(D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: i, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            });
        }
        let rd = D3D12_ROOT_SIGNATURE_DESC { NumParameters: params.len() as u32, pParameters: params.as_ptr(), ..Default::default() };
        let mut blob = None;
        e(unsafe { D3D12SerializeRootSignature(&rd, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None) }, "assinatura")?;
        let blob = blob.ok_or("assinatura vazia")?;
        let root: ID3D12RootSignature = e(
            unsafe { dev.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())) },
            "assinatura raiz",
        )?;
        let mut psos = vec![];
        for nome in ["entrada", "soma", "mistura", "final_"] {
            let code = compilar_hlsl(HLSL, nome)?;
            let mut d = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            let pso = unsafe { dev.CreateComputePipelineState(&d) };
            unsafe { ManuallyDrop::drop(&mut d.pRootSignature) };
            psos.push(e(pso, nome)?);
        }
        let pso: [ID3D12PipelineState; 4] = psos.try_into().map_err(|_| "pipelines")?;

        Ok(Rede {
            w,
            h,
            anterior: pesos.anterior,
            tempo: pesos.tempo,
            refina: pesos.refina,
            escalas,
            passos,
            init: Some((init, it)),
            rec,
            heap,
            extra: ndesc - extra,
            _pesos: pb,
            pesos_up: Some(pu),
            _temp: temp,
            root,
            pso,
            a,
            c,
            p,
            fl,
            mk,
            xh,
            oh,
            saida,
            _dml: dml,
        })
    }

    /// Grava a carga dos pesos e a inicialização do DirectML (uma vez, antes de `gravar`).
    /// O buffer de envio dos pesos fica vivo até `soltar_envio`, depois que a lista rodar.
    pub fn gravar_inicio(&self, list: &ID3D12GraphicsCommandList) -> R<()> {
        let (init, it) = self.init.as_ref().ok_or("já inicializada")?;
        unsafe {
            list.CopyResource(&self._pesos, self.pesos_up.as_ref().ok_or("sem envio")?);
            list.ResourceBarrier(&[transicao(&self._pesos, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            self.rec.RecordDispatch(list, init, it);
        }
        uav_tudo(list);
        Ok(())
    }

    /// O quadro novo vira o anterior: P <- A, A <- C, e C fica livre para o próximo.
    pub fn girar(&mut self) {
        std::mem::swap(&mut self.p, &mut self.a);
        std::mem::swap(&mut self.a, &mut self.c);
    }

    /// O buffer de envio dos pesos, que precisa viver até a lista de `gravar_inicio` rodar.
    pub fn envio(&self) -> Option<ID3D12Resource> {
        self.pesos_up.clone()
    }

    pub fn tem_acabamento(&self) -> bool {
        self.refina
    }

    #[allow(dead_code)]
    pub fn soltar_envio(&mut self) {
        self.pesos_up = None;
        self.init = None;
    }

    fn ligar(&self, list: &ID3D12GraphicsCommandList, k: &[u32; 12]) {
        unsafe {
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRoot32BitConstants(0, 12, k.as_ptr().cast(), 0);
            for (i, r) in [&self.a, &self.c, &self.p, &self.fl, &self.mk, &self.xh, &self.oh, &self.saida].iter().enumerate() {
                list.SetComputeRootUnorderedAccessView(1 + i as u32, r.GetGPUVirtualAddress());
            }
        }
    }

    /// Se a rede recebe o instante (gera qualquer quadro entre A e C, não só o do meio).
    pub fn tem_tempo(&self) -> bool {
        self.tempo
    }

    /// Grava a rede inteira: lê `a`, `c`, `p` e deixa em `saida` o quadro do instante
    /// `t` entre A (0) e C (1); sem o canal do instante, sempre o do meio.
    pub fn gravar(&self, list: &ID3D12GraphicsCommandList, t: f32) {
        let (w, h) = (self.w, self.h);
        let ant = self.anterior as u32;
        let refina = self.refina as u32;
        let (tem, tv) = (self.tempo as u32, ((t - 0.5) * 2.0).to_bits());
        let g = |n: u32, d: u32| n.div_ceil(d);
        for (k, es) in self.escalas.iter().enumerate() {
            let kk = [w, h, es.w, es.h, es.s, (k == 0) as u32, ant, es.ow, es.oh, refina, tem, tv];
            self.ligar(list, &kk);
            unsafe {
                list.SetPipelineState(&self.pso[0]);
                list.Dispatch(g(es.w / 2, 8), g(es.h, 8), 1);
            }
            uav_tudo(list);
            unsafe {
                list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
                self.rec.RecordDispatch(list, &self.passos[k].comp, &self.passos[k].tabela);
            }
            uav_tudo(list);
            self.ligar(list, &kk);
            unsafe {
                list.SetPipelineState(&self.pso[1]);
                list.Dispatch(g(w, 8), g(h, 8), 1);
            }
            uav_tudo(list);
        }
        let kk = [w, h, w, h, 1, 0, ant, w, h, refina, tem, tv];
        self.ligar(list, &kk);
        unsafe {
            list.SetPipelineState(&self.pso[2]);
            list.Dispatch(g(w / 2, 8), g(h, 8), 1);
        }
        uav_tudo(list);
        if self.refina {
            let ultimo = self.passos.last().unwrap();
            unsafe {
                list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
                self.rec.RecordDispatch(list, &ultimo.comp, &ultimo.tabela);
            }
            uav_tudo(list);
            self.ligar(list, &kk);
        }
        unsafe {
            list.SetPipelineState(&self.pso[3]);
            list.Dispatch(g(w, 8), g(h, 8), 1);
        }
        uav_tudo(list);
    }
}

pub fn transicao(r: &ID3D12Resource, de: D3D12_RESOURCE_STATES, para: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(r) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: de,
                StateAfter: para,
            }),
        },
    }
}
