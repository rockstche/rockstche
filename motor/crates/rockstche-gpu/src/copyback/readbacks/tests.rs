use super::*;
use crate::{barriers, copyback, hostmem::Pool, regions, shadow, wcheap};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1,
    IDXGIFactory4,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Interface;

const SIZE: usize = 64 * 1024;
const TAIL: usize = SIZE - 4;
const HEADWORD: [u8; 4] = 0x1122_3344u32.to_le_bytes();
const TAILWORD: [u8; 4] = 0x5566_7788u32.to_le_bytes();

struct Guest(*mut [u8]);

impl Guest {
    fn new() -> Self {
        let guest = Self(Box::into_raw(vec![0; SIZE].into_boxed_slice()));
        // Model the coherent heap's reservation without marking the simulated
        // heap as permanently committed memory in the process-wide copier.
        regions::reserved(guest.address(), SIZE, 0x2000, 0x183, 0x22004, false);
        guest
    }

    fn pointer(&self) -> *mut u8 {
        self.0.cast()
    }

    fn address(&self) -> usize {
        self.pointer() as usize
    }

    fn fill(&mut self, range: std::ops::Range<usize>, value: u8) {
        assert!(range.start <= range.end && range.end <= SIZE);
        // SAFETY: this fixture owns SIZE bytes and all guest access is
        // performed on this thread through the original pointer.
        unsafe {
            self.pointer()
                .add(range.start)
                .write_bytes(value, range.len())
        };
    }

    fn create(&self) -> Arc<Shadow> {
        let address = self.address();
        wcheap::creating(0x80, 0x10, true, false);
        shadow::register(1, address as u64, SIZE as u64);
        wcheap::create_ended(true);
        let shadow =
            shadow::find(address as u64, SIZE as u64).expect("GPU copy of the guest object");
        assert!(
            shadow.readback().is_some(),
            "guest buffer must be a readback object"
        );
        shadow
    }

    fn release(&self) {
        wcheap::released(self.address(), 2);
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.release();
        // SAFETY: self owns the original Box allocation until drop.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

fn adapter_and_queue(host: &Host) -> ID3D12CommandQueue {
    // SAFETY: plain queries and creation on the live D3D12 device.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        let adapter: IDXGIAdapter1 = factory
            .EnumAdapterByLuid(host.device.GetAdapterLuid())
            .unwrap();
        let desc = adapter.GetDesc1().unwrap();
        assert_eq!(
            desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32,
            0,
            "the D3D12 adapter must be hardware"
        );
        let name = String::from_utf16_lossy(&desc.Description);
        eprintln!("D3D12 adapter: {}", name.trim_end_matches('\0'));
        host.device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .unwrap()
    }
}

fn upload(host: &Host, bytes: &[u8]) -> ID3D12Resource {
    let (buffer, data) = host
        .upload_buffer(Pool::Upload, bytes.len() as u64)
        .expect("upload buffer");
    // SAFETY: the upload buffer is mapped and has bytes.len() bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        buffer.Unmap(0, None);
    }
    buffer
}

fn gpu_finished(host: &Host, queue: &ID3D12CommandQueue, lists: &[Option<ID3D12CommandList>]) {
    // SAFETY: all lists are closed; the caller holds the lists and their
    // resources through the wait. The fence and event stay live for the wait.
    unsafe {
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        queue.ExecuteCommandLists(lists);
        queue.Signal(&fence, 1).unwrap();
        fence.SetEventOnCompletion(1, event).unwrap();
        let result = WaitForSingleObject(event, 10_000);
        CloseHandle(event).unwrap();
        assert_eq!(result, WAIT_OBJECT_0, "GPU readback fence wait");
        assert_eq!(fence.GetCompletedValue(), 1);
        host.device.GetDeviceRemovedReason().unwrap();
    }
}

fn run_writes(
    host: &Host,
    queue: &ID3D12CommandQueue,
    shadow: &Arc<Shadow>,
    writes: &[&[(usize, usize)]],
    number: u64,
    after_gpu: impl FnOnce(),
) {
    // The test fixture initializes the GPU gap but declares only the
    // subsequent GPU writes as part of the production readback submission.
    let seed = upload(host, &[0x11; SIZE]);
    let init = host.new_list().unwrap();
    // SAFETY: the open list and both buffers are live and hold SIZE bytes.
    unsafe {
        init.list
            .CopyBufferRegion(&shadow.buffer, 0, &seed, 0, SIZE as u64)
    };
    init.close();
    gpu_finished(host, queue, &[Some(init.list.cast().unwrap())]);

    let mut payload = [0x42; SIZE];
    payload[..4].copy_from_slice(&HEADWORD);
    payload[TAIL..].copy_from_slice(&TAILWORD);
    let source = upload(host, &payload);
    let start = shadow.span().0;
    let lists: Vec<HostList> = writes
        .iter()
        .map(|ranges| {
            let list = host.new_list().unwrap();
            for &(offset, len) in *ranges {
                // SAFETY: the list is open, both buffers live through the
                // submission, and the ranges lie inside the buffers.
                unsafe {
                    list.list.CopyBufferRegion(
                        &shadow.buffer,
                        offset as u64,
                        &source,
                        offset as u64,
                        len as u64,
                    )
                };
                shadow.gpu_writes(&list, start + offset as u64, len as u64);
                barriers::wait(&list, barriers::Wait::CopyAfter);
            }
            list.close();
            list
        })
        .collect();
    let runs: Vec<_> = lists.iter().collect();
    let behind = copyback::behind(host, &runs, number, &mut Vec::new()).expect("readback commands");
    let mut commands: Vec<_> = lists.iter().map(|l| Some(l.list.cast().unwrap())).collect();
    commands.push(Some(behind));
    gpu_finished(host, queue, &commands);
    after_gpu();
    lists.last().unwrap().land_readbacks_for_test();
}

const COUNTERS: [usize; 6] = [COPY_BYTES, LANDED_BYTES, BUFFERS, COPIES, LANDED, GONE];

fn counts() -> [u64; 6] {
    COUNTERS.map(|i| EVER[i].load(Relaxed))
}

fn check(
    case: &str,
    ptr: *const u8,
    want: &[u8],
    before: [u64; 6],
    expected_delta: [u64; 6],
    errors: &mut Vec<String>,
) {
    // SAFETY: ptr is the original guest pointer, whose allocation still
    // holds SIZE bytes, and delivery has finished on this thread.
    let got = unsafe { std::slice::from_raw_parts(ptr, SIZE) };
    let mismatch = got.iter().zip(want).position(|(got, want)| got != want);
    let after = counts();
    let actual_delta: [u64; 6] = std::array::from_fn(|i| after[i] - before[i]);
    eprintln!(
        "{case}: COPY_BYTES={}, LANDED_BYTES={}, BUFFERS={}, COPIES={}, LANDED={}, GONE={}, first differing byte={:?}",
        actual_delta[0],
        actual_delta[1],
        actual_delta[2],
        actual_delta[3],
        actual_delta[4],
        actual_delta[5],
        mismatch.map(|i| (i, got[i], want[i])),
    );
    if mismatch.is_some() || actual_delta != expected_delta {
        errors.push(format!(
            "{case}: first differing byte {:?}; counters {:?}, expected {:?}",
            mismatch.map(|i| (i, got[i], want[i])),
            actual_delta,
            expected_delta
        ));
    }
}

#[cfg(feature = "diagnostics")]
fn compare_full_object(
    host: &Host,
    queue: &ID3D12CommandQueue,
    rb: &Readback,
    ptr: *const u8,
    number: u64,
    equal: bool,
) {
    // SAFETY: the live guest object holds SIZE bytes and delivery happens on
    // this thread. Save its contents before recording the diagnostic work.
    let before = unsafe { std::slice::from_raw_parts(ptr, SIZE) }.to_vec();
    let counters = [
        VERIFY_COPIES,
        VERIFY_EQUAL,
        VERIFY_DIFFERENT,
        COPY_BYTES,
        LANDED_BYTES,
    ];
    let start = counters.map(|i| EVER[i].load(Relaxed));
    locked(rb, true);
    let list = host.new_list().unwrap();
    list.close();
    let behind = copyback::behind(host, &[&list], number, &mut Vec::new())
        .expect("full-object diagnostic compare");
    gpu_finished(
        host,
        queue,
        &[Some(list.list.cast().unwrap()), Some(behind)],
    );
    list.land_readbacks_for_test();
    // SAFETY: as above, now after delivery, through the same guest pointer.
    assert_eq!(unsafe { std::slice::from_raw_parts(ptr, SIZE) }, before);
    let end = counters.map(|i| EVER[i].load(Relaxed));
    let delta: [u64; 5] = std::array::from_fn(|i| end[i] - start[i]);
    eprintln!(
        "full-object diagnostic compare: equal={}, different={}, COPY_BYTES={}, LANDED_BYTES={}",
        delta[1], delta[2], delta[3], delta[4]
    );
    assert_eq!(delta, [1, u64::from(equal), u64::from(!equal), 0, 0]);
}

#[test]
#[ignore = "requires a hardware D3D12 adapter with enhanced barriers"]
fn readback_write_ranges_on_hardware() {
    let host = crate::host::host().expect("ROCKSTCHE D3D12 host");
    let queue = adapter_and_queue(host);
    let mut guest = Guest::new();
    let ptr = guest.pointer().cast_const();
    let mut errors = Vec::new();
    let gap_expected = {
        let mut bytes = vec![0x7e; SIZE];
        bytes[..4].copy_from_slice(&HEADWORD);
        bytes[TAIL..].copy_from_slice(&TAILWORD);
        bytes
    };

    const HEAD: (usize, usize) = (0, 4);
    const LAST: (usize, usize) = (TAIL, 4);
    let same_list = &[&[LAST, HEAD][..]][..];
    let two_lists = &[&[HEAD][..], &[LAST][..]][..];
    let joined = &[&[(4, 8), (0, 8)][..], &[(12, 4)][..]][..];
    let mut joined_expected = vec![0x7e; SIZE];
    joined_expected[..16].fill(0x42);
    joined_expected[..4].copy_from_slice(&HEADWORD);

    for (i, (name, writes, wanted, cpu_range, bytes)) in [
        (
            "disjoint writes in one list",
            same_list,
            &gap_expected,
            4..TAIL,
            8,
        ),
        (
            "disjoint writes across two lists",
            two_lists,
            &gap_expected,
            4..TAIL,
            8,
        ),
        (
            "overlapping and adjacent writes",
            joined,
            &joined_expected,
            16..SIZE,
            16,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        guest.fill(0..SIZE, 0);
        let shadow = guest.create();
        let rb = shadow.readback().unwrap();
        let seq = rb.seq.load(Relaxed);
        let before = counts();
        let number = 2 * i as u64 + 1;
        run_writes(host, &queue, &shadow, writes, number, || {
            assert_eq!(rb.in_air.lock().unwrap().len(), 1);
            guest.fill(cpu_range, 0x7e)
        });
        check(
            name,
            ptr,
            wanted,
            before,
            [bytes, bytes, 1, 1, 1, 0],
            &mut errors,
        );
        assert!(rb.in_air.lock().unwrap().is_empty());
        assert_eq!(rb.sent.load(Relaxed), 1);
        assert_eq!(rb.seq.load(Relaxed), seq + 2);
        // SAFETY: delivery has ended and ptr still owns SIZE guest bytes.
        let landed = unsafe { std::slice::from_raw_parts(ptr, SIZE) };
        assert_eq!(
            *rb.hash.lock().unwrap(),
            Some(*blake3::hash(landed).as_bytes())
        );
        assert_eq!(rb.landed_sent.load(Relaxed), crate::frame::current() + 1);
        #[cfg(feature = "diagnostics")]
        if i < 2 {
            guest.fill(4..TAIL, 0x11);
            let equal = i == 0;
            if !equal {
                guest.fill(SIZE / 2..SIZE / 2 + 1, 0x7e);
            }
            compare_full_object(host, &queue, rb, ptr, number + 1, equal);
        }
        guest.release();
    }

    guest.fill(0..SIZE, 0);
    let old = guest.create();
    let old_rb = old.readback().unwrap();
    let before = counts();
    let seq = old_rb.seq.load(Relaxed);
    let mut new = None;
    run_writes(host, &queue, &old, same_list, 7, || {
        assert_eq!(old_rb.in_air.lock().unwrap().len(), 1);
        guest.release();
        guest.fill(0..SIZE, 0xa5);
        new = Some(guest.create());
    });
    let new = new.unwrap();
    let new_rb = new.readback().unwrap();
    assert_eq!(new_rb.start, old_rb.start);
    assert!(!Arc::ptr_eq(new_rb, old_rb));
    assert_eq!(new_rb.sent.load(Relaxed), 0);
    assert_eq!(new_rb.landed_sent.load(Relaxed), 0);
    assert!(old_rb.in_air.lock().unwrap().is_empty());
    assert_eq!(old_rb.sent.load(Relaxed), 1);
    assert_eq!(old_rb.landed_sent.load(Relaxed), 0);
    assert_eq!(old_rb.seq.load(Relaxed), seq);
    check(
        "delayed delivery after reuse of the same guest address",
        ptr,
        &[0xa5; SIZE],
        before,
        [8, 0, 1, 1, 0, 1],
        &mut errors,
    );
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// Title compute lists through the whole submission path on the card's
/// compute queue, the debug layer watching: the list's barriers with
/// graphics stages in them, a copy of constants, its prelude, its list
/// behind, and host lists used again.
#[test]
#[ignore = "requires hardware D3D12 with the debug layer, ROCKSTCHE_ASYNC_COMPUTE=1 and ROCKSTCHE_D3D12_DEBUG=1; run alone"]
fn compute_lists_run_on_the_compute_queue() {
    assert!(!crate::queues::async_compute(), "no card yet");
    let host = crate::host::host().expect("D3D12 host");
    assert!(crate::queues::async_compute(), "run with ROCKSTCHE_ASYNC_COMPUTE=1 on cards it is off for");
    adapter_and_queue(host);
    let guest = Guest::new();
    let shadow = guest.create();
    let (start, _) = shadow.span();
    let texture = {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 64,
            Height: 64,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain object creation, in the common state.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
        }
        .unwrap();
        made.unwrap()
    };
    let chunk = host.uav_buffer(Pool::Bind, 4096).unwrap();
    assert_eq!(host.landed_for_test(), None, "before the lists");
    for round in 0..4 {
        for kind in [2, 0] {
            let title = crate::list::list_for_test(kind);
            let list = crate::list::host_list(title).expect("host side");
            // SAFETY: a live list.
            let made = unsafe { list.list.GetType() };
            let want = if kind == 2 { D3D12_COMMAND_LIST_TYPE_COMPUTE } else { D3D12_COMMAND_LIST_TYPE_DIRECT };
            assert_eq!(made, want, "round {round}, kind {kind}");
            if kind == 2 {
                // PIXEL_SHADING / COMPUTE_SHADING; SHADER_RESOURCE and
                // DEPTH_STENCIL_READ / UNORDERED_ACCESS.
                let to_write = barriers::Texture::for_test(&texture, [0x10, 0x80], [0x80 | 0x40, 0x10], [0, 3]);
                let back = barriers::Texture::for_test(&texture, [0x80, 0x10 | 0x80], [0x10, 0x80], [3, 0]);
                barriers::record_textures(&list.list, &[to_write]);
                barriers::record_textures(&list.list, &[back]);
                list.fill_for_test(&chunk, &shadow, 256);
                for _ in 0..2 {
                    list.card_constants_at(&shadow, start, 256).expect("constants on the card");
                }
            }
            barriers::wait(list, barriers::Wait::CopyAfter);
            list.record_behind(|behind| {
                // SAFETY: an open list and live buffers.
                unsafe { behind.CopyBufferRegion(&shadow.buffer, 1024, &chunk, 0, 256) };
            })
            .expect("a list behind");
            list.close();
            let (taken, order) = crate::list::detach(&[title]);
            host.execute_late(taken, order, crate::queues::for_kind(kind), [0; 2]);
            assert_eq!(host.landed_for_test(), None, "round {round}, kind {kind}");
        }
    }
}

/// What the title set goes onto the next part of a list that is cut
/// (`crate::draw::State::replay`): a compute list closes after it, and a
/// direct one still takes all of it.
#[test]
#[ignore = "requires hardware D3D12 with the debug layer, ROCKSTCHE_ASYNC_COMPUTE=1 and ROCKSTCHE_D3D12_DEBUG=1; run alone"]
fn the_state_of_draws_is_not_set_on_a_compute_list() {
    let host = crate::host::host().expect("D3D12 host");
    assert!(crate::queues::async_compute(), "run with ROCKSTCHE_ASYNC_COMPUTE=1 on cards it is off for");
    let mut wrong = Vec::new();
    for kind in [2, 0] {
        for (what, mut state) in
            [("nothing set", crate::draw::State::default()), ("all set", crate::draw::State::drawn_for_test())]
        {
            let list = crate::list::host_list(crate::list::list_for_test(kind)).expect("host side");
            state.replay(list);
            // SAFETY: an open list of ours, submitted nowhere.
            let closed = unsafe { list.list.Close() };
            if let (Err(e), said) = (closed, host.log_messages()) {
                wrong.push(format!("kind {kind}, {what}: {e}; {said:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
