use super::*;

pub(crate) struct Weights {
    inner: Pesos,
    pub(crate) cf: u32,
    pub(crate) c1: u32,
    blocks: u32,
    pub(crate) sign: f32,
}

impl Weights {
    pub(crate) fn read(bytes: &[u8]) -> R<Self> {
        if bytes.get(..8) != Some(b"CHIMAS01") {
            return Err("assinatura CHIMAS01 ausente".into());
        }
        let length = u32::from_le_bytes(
            bytes
                .get(8..12)
                .ok_or("cabeçalho incompleto")?
                .try_into()
                .unwrap(),
        ) as usize;
        let end = 12usize
            .checked_add(length)
            .ok_or("cabeçalho grande demais")?;
        let text = std::str::from_utf8(bytes.get(12..end).ok_or("descrição incompleta")?)
            .map_err(|_| "descrição inválida")?;
        let data = bytes[end..].to_vec();
        let mut lines = text.lines();
        let mut config = lines.next().ok_or("cfg ausente")?.split_whitespace();
        if config.next() != Some("cfg") {
            return Err("cfg ausente".into());
        }
        let mut cfg = HashMap::new();
        while let Some(key) = config.next() {
            if cfg
                .insert(key, config.next().ok_or("cfg incompleta")?)
                .is_some()
            {
                return Err(format!("chave repetida: {key}"));
            }
        }
        let get = |key: &str| -> R<u32> {
            cfg.get(key)
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| format!("cfg inválida: {key}"))
        };
        if get("r")? != 2 || get("o")? != 3 {
            return Err("Chimas Upscaler requer r=2, o=3".into());
        }
        let (cf, c1, c2, blocks) = (get("cf")?, get("c1")?, get("c2")?, get("blocos")?);
        if [cf, c1, c2].iter().any(|c| !(1..=128).contains(c)) || blocks > 32 {
            return Err("configuração fora dos limites da rede".into());
        }
        let sign = cfg
            .get("sinal")
            .copied()
            .unwrap_or("1")
            .parse::<f32>()
            .map_err(|_| "sinal inválido")?;
        if sign != 1.0 && sign != -1.0 {
            return Err("sinal deve ser +1 ou -1".into());
        }
        let mut tensors = HashMap::new();
        let mut previous_end = 0;
        for line in lines.filter(|l| !l.trim().is_empty()) {
            let mut parts = line.split_whitespace();
            let name = parts.next().unwrap();
            let values = parts
                .map(str::parse::<u64>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "descritor de peso inválido")?;
            let (&off, dims) = values.split_last().ok_or("offset ausente")?;
            if !matches!(dims.len(), 1 | 4) || dims.iter().any(|&d| !(1..=512).contains(&d)) {
                return Err(format!("dimensões inválidas: {name}"));
            }
            let end = off
                .checked_add((dims.iter().product::<u64>() * 2 + 3) & !3)
                .ok_or("offset inválido")?;
            if off % 16 != 0 || off < previous_end || end > data.len() as u64 {
                return Err(format!("peso fora dos dados: {name}"));
            }
            let payload_end = off + dims.iter().product::<u64>() * 2;
            if data[off as usize..payload_end as usize]
                .chunks_exact(2)
                .any(|v| u16::from_le_bytes([v[0], v[1]]) & 0x7c00 == 0x7c00)
            {
                return Err(format!("peso FP16 não finito: {name}"));
            }
            previous_end = end;
            if tensors
                .insert(
                    name.to_owned(),
                    (dims.iter().map(|&d| d as u32).collect(), off),
                )
                .is_some()
            {
                return Err(format!("peso repetido: {name}"));
            }
        }
        let inner = Pesos {
            escalas: vec![],
            larguras: vec![],
            anterior: false,
            rc: 0,
            refina: false,
            tempo: false,
            tensores: tensors,
            dados: data,
        };
        let tensor = |name: &str, shape: &[u32]| -> R<()> {
            if inner.t(name)?.0 != shape {
                return Err(format!("forma inesperada para {name}: esperada {shape:?}"));
            }
            Ok(())
        };
        let conv = |name: &str, input, output| -> R<()> {
            tensor(&format!("{name}.weight"), &[output, input, 3, 3])?;
            tensor(&format!("{name}.bias"), &[output])
        };
        let activated = |name: &str, input, output| -> R<()> {
            conv(&format!("{name}.0"), input, output)?;
            tensor(&format!("{name}.1.w"), &[output])
        };
        activated("e0", 45, cf)?;
        activated("e1", cf, c1)?;
        activated("e2", c1, c2)?;
        for i in 0..blocks {
            activated(&format!("tronco.{i}.a"), c2, c2)?;
            conv(&format!("tronco.{i}.b"), c2, c2)?;
        }
        conv("s2", c2, c1 * 4)?;
        activated("d1", c1 * 2, c1)?;
        conv("s1", c1, cf * 4)?;
        activated("d0.0", cf * 2, cf)?;
        conv("d0.1", cf, 36)?;
        Ok(Self {
            inner,
            cf,
            c1,
            blocks,
            sign,
        })
    }
}

pub(crate) struct Network {
    pub(crate) tensors: [ID3D12Resource; 8],
    passes: Vec<Passo>,
    init: IDMLOperatorInitializer,
    init_table: IDMLBindingTable,
    recorder: IDMLCommandRecorder,
    heap: ID3D12DescriptorHeap,
    weights: ID3D12Resource,
    upload: ID3D12Resource,
    _temp: Option<ID3D12Resource>,
    _dml: IDMLDevice,
}

fn binding<T>(
    r: &ID3D12Resource,
    offset: u64,
    bytes: u64,
    f: impl FnOnce(&DML_BINDING_DESC) -> T,
) -> T {
    let mut buf = DML_BUFFER_BINDING {
        Buffer: ManuallyDrop::new(Some(r.clone())),
        Offset: offset,
        SizeInBytes: bytes,
    };
    let result = f(&DML_BINDING_DESC {
        Type: DML_BINDING_TYPE_BUFFER,
        Desc: (&buf as *const DML_BUFFER_BINDING).cast(),
    });
    unsafe { ManuallyDrop::drop(&mut buf.Buffer) };
    result
}

// Bind the array while its descriptors and buffer references are both live.
fn bindings(
    resources: &[Option<(&ID3D12Resource, u64, u64)>],
    f: impl FnOnce(&[DML_BINDING_DESC]),
) {
    let mut buffers: Vec<_> = resources
        .iter()
        .map(|r| {
            r.map(|(res, offset, size)| DML_BUFFER_BINDING {
                Buffer: ManuallyDrop::new(Some(res.clone())),
                Offset: offset,
                SizeInBytes: size,
            })
        })
        .collect();
    let descriptors: Vec<_> = buffers
        .iter()
        .map(|buf| match buf {
            Some(buf) => DML_BINDING_DESC {
                Type: DML_BINDING_TYPE_BUFFER,
                Desc: (buf as *const DML_BUFFER_BINDING).cast(),
            },
            None => DML_BINDING_DESC {
                Type: DML_BINDING_TYPE_NONE,
                Desc: std::ptr::null(),
            },
        })
        .collect();
    f(&descriptors);
    for buf in buffers.iter_mut().flatten() {
        unsafe { ManuallyDrop::drop(&mut buf.Buffer) };
    }
}

impl Network {
    /// For a grid of `width` x `height` cells, each a multiple of 4.
    pub(crate) fn new(dev: &ID3D12Device, weights: &Weights, [width, height]: [u32; 2]) -> R<Self> {
        let dml = criar_dml(dev)?;
        let full = |c| [1, c, height, width];
        let half = |c| [1, c, height / 2, width / 2];
        // HLSL interleaves skip connections with the shuffled convolution output.
        let shapes = [
            full(45),
            full(weights.cf),
            half(weights.c1),
            [1, weights.c1 * 4, height / 4, width / 4],
            half(weights.c1 * 2),
            half(weights.cf * 4),
            full(weights.cf * 2),
            full(36),
        ];
        let sizes = shapes.map(|s| bytes_de(s, None));
        let mut encoder = Grafo::novo(&dml, &weights.inner);
        let (a0, sa0) = encoder.conv_p(F::E(0), shapes[0], "e0", 1)?;
        let (a1, sa1) = encoder.conv_p(a0, sa0, "e1", 2)?;
        let (mut a2, sa2) = encoder.conv_p(a1, sa1, "e2", 2)?;
        for i in 0..weights.blocks {
            let prefix = format!("tronco.{i}");
            let (a, _) = encoder.conv_p(a2, sa2, &format!("{prefix}.a"), 1)?;
            let (b, _) = encoder.conv(a, sa2, &format!("{prefix}.b"), 1, false)?;
            a2 = encoder.soma(a2, b, sa2)?;
        }
        let (s2, _) = encoder.conv(a2, sa2, "s2", 1, false)?;
        let mut middle = Grafo::novo(&dml, &weights.inner);
        let (d1, sd1) = middle.conv_p(F::E(0), shapes[4], "d1", 1)?;
        let (s1, _) = middle.conv(d1, sd1, "s1", 1, false)?;
        let mut decoder = Grafo::novo(&dml, &weights.inner);
        let (d0, sd0) = decoder.conv_p(F::E(0), shapes[6], "d0.0", 1)?;
        let (out, _) = decoder.conv(d0, sd0, "d0.1", 1, false)?;
        let graphs = [
            encoder.compilar_saidas(&[a0, a1, s2])?,
            middle.compilar(s1)?,
            decoder.compilar(out)?,
        ];

        let alloc = |size| buffer(dev, size, D3D12_HEAP_TYPE_DEFAULT, true);
        let mut tensors = Vec::with_capacity(sizes.len());
        for size in sizes {
            tensors.push(alloc(size)?);
        }
        let tensors: [ID3D12Resource; 8] = tensors.try_into().map_err(|_| "buffers incompletos")?;
        let nbytes = weights.inner.dados.len() as u64;
        let weight_buffer = alloc(nbytes)?;
        let upload = buffer(dev, nbytes, D3D12_HEAP_TYPE_UPLOAD, false)?;
        unsafe {
            let mut ptr = std::ptr::null_mut();
            e(
                upload.Map(0, None, Some(&mut ptr)),
                "mapear pesos do upscaler",
            )?;
            std::ptr::copy_nonoverlapping(
                weights.inner.dados.as_ptr(),
                ptr.cast::<u8>(),
                nbytes as usize,
            );
            upload.Unmap(0, None);
        }
        let operators = graphs.each_ref().map(|g| Some(g.0.clone()));
        let init: IDMLOperatorInitializer = e(
            unsafe { dml.CreateOperatorInitializer(Some(&operators)) },
            "inicializador do upscaler",
        )?;
        let ip = unsafe { init.GetBindingProperties() };
        let props = graphs
            .each_ref()
            .map(|g| unsafe { g.0.GetBindingProperties() });
        let desc_count = ip.RequiredDescriptorCount
            + props.iter().map(|p| p.RequiredDescriptorCount).sum::<u32>();
        let heap: ID3D12DescriptorHeap = e(
            unsafe {
                dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: desc_count.max(1),
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
            },
            "heap DirectML do upscaler",
        )?;
        let inc = u64::from(unsafe {
            dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
        });
        let (cpu, gpu) = unsafe {
            (
                heap.GetCPUDescriptorHandleForHeapStart(),
                heap.GetGPUDescriptorHandleForHeapStart(),
            )
        };
        let mut slot = 0;
        let mut table = |disp: IDMLDispatchable, n: u32| -> R<IDMLBindingTable> {
            let mut desc = DML_BINDING_TABLE_DESC {
                Dispatchable: ManuallyDrop::new(Some(disp)),
                CPUDescriptorHandle: D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: cpu.ptr + (slot * inc) as usize,
                },
                GPUDescriptorHandle: D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: gpu.ptr + slot * inc,
                },
                SizeInDescriptors: n,
            };
            slot += u64::from(n);
            let result = unsafe { dml.CreateBindingTable(Some(&desc)) };
            unsafe { ManuallyDrop::drop(&mut desc.Dispatchable) };
            e(result, "tabela DirectML do upscaler")
        };
        let max_temp = props
            .iter()
            .map(|p| p.TemporaryResourceSize)
            .chain([ip.TemporaryResourceSize])
            .max()
            .unwrap();
        let temp = (max_temp > 0).then(|| alloc(max_temp)).transpose()?;
        let bind_temp = |t: &IDMLBindingTable, size| {
            if size > 0 {
                binding(temp.as_ref().unwrap(), 0, size, |b| unsafe {
                    t.BindTemporaryResource(Some(b))
                });
            }
        };
        let mut passes = Vec::with_capacity(3);
        for (((comp, inputs), p), (input, outputs)) in
            graphs
                .into_iter()
                .zip(props)
                .zip([(0, &[1, 2, 3][..]), (4, &[5][..]), (6, &[7][..])])
        {
            let t = table(
                e(comp.cast(), "grafo do upscaler")?,
                p.RequiredDescriptorCount,
            )?;
            let inputs: Vec<_> = inputs
                .iter()
                .map(|entry| {
                    Some(match *entry {
                        None => (&tensors[input], 0, sizes[input]),
                        Some((offset, size)) => (&weight_buffer, offset, size),
                    })
                })
                .collect();
            let outputs: Vec<_> = outputs
                .iter()
                .map(|&i| Some((&tensors[i], 0, sizes[i])))
                .collect();
            bindings(&inputs, |b| unsafe { t.BindInputs(Some(b)) });
            bindings(&outputs, |b| unsafe { t.BindOutputs(Some(b)) });
            bind_temp(&t, p.TemporaryResourceSize);
            let persist = (p.PersistentResourceSize > 0)
                .then(|| alloc(p.PersistentResourceSize))
                .transpose()?;
            if let Some(r) = &persist {
                binding(r, 0, p.PersistentResourceSize, |b| unsafe {
                    t.BindPersistentResource(Some(b))
                });
            }
            passes.push(Passo {
                comp,
                tabela: t,
                _persist: persist,
            });
        }
        let init_table = table(
            e(init.cast(), "inicializador do upscaler")?,
            ip.RequiredDescriptorCount,
        )?;
        let outputs: Vec<_> = passes
            .iter()
            .zip(props)
            .map(|(pass, p)| {
                pass._persist
                    .as_ref()
                    .map(|r| (r, 0, p.PersistentResourceSize))
            })
            .collect();
        bindings(&outputs, |b| unsafe { init_table.BindOutputs(Some(b)) });
        bind_temp(&init_table, ip.TemporaryResourceSize);
        let recorder = e(
            unsafe { dml.CreateCommandRecorder() },
            "gravador DirectML do upscaler",
        )?;
        Ok(Self {
            tensors,
            passes,
            init,
            init_table,
            recorder,
            heap,
            weights: weight_buffer,
            upload,
            _temp: temp,
            _dml: dml,
        })
    }

    pub(crate) fn initialize(&self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            list.CopyResource(&self.weights, &self.upload);
            list.ResourceBarrier(&[transicao(
                &self.weights,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            self.recorder
                .RecordDispatch(list, &self.init, &self.init_table);
        }
        uav_tudo(list);
    }

    pub(crate) fn dispatch(&self, list: &ID3D12GraphicsCommandList, index: usize) {
        let pass = &self.passes[index];
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            self.recorder.RecordDispatch(list, &pass.comp, &pass.tabela);
        }
        uav_tudo(list);
    }
}
