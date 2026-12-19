//! (`ROCKSTCHE_OWNED_SLAB=0` turns it off; taken from another port of the
//! same code, GPL-3.)
//!
//! Host copies of memory the GPU owns outside the title's alias pool
//! (`crate::shadow`'s owned copies), placed in heaps shared by many.
//!
//! Each such copy was a committed buffer of its own. Making one is a call
//! into the kernel, 1 to 3 ms on an RTX 5060, on the title's render thread
//! that binds the view asking for it. A frame reset made about 210 of them
//! in one frame (190 to 370 ms of the reset's stall), and the world's entry
//! 2,320 (640 ms). Placing a buffer in a heap made already takes
//! microseconds.
//!
//! A copy is placed at the next free offset of the heap made last, and a
//! range is never placed twice: a heap is zeroed when it is made, so a copy
//! starts with zeroed bytes, as a committed buffer did. When a copy does not
//! fit, a new heap is made and the last one is let go here: each placed copy
//! holds its heap (`crate::poolheap::hold`), so a heap goes with the last
//! copy in it, after the card is done with that copy. A copy larger than
//! [`LARGEST`] is committed as before, and so is one whose heap or placement
//! the host refuses.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.
//!
//! **A card short of memory** (`crate::cardmem::roomy` false: a budget under
//! 10 GB) has its own measures ([`TIGHT`]): heaps of 1 MiB, since a heap
//! stays as long as any of its copies (`crate::copyheaps`' replay: 1,264 MB
//! held by heaps of 16 MiB, 530 by heaps of 1 MiB, for 361 MB of copies).
//! So many more heaps are made there, and a thread makes them ahead
//! ([`spare`]): a copy takes one ready and waits for no call into the kernel.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap,
};

/// The measures of the heaps copies are placed in.
struct Shape {
    /// The bytes of a heap.
    heap: u64,
    /// The largest copy placed.
    largest: u64,
    /// What the heaps kept may hold past twice the copies alive.
    slack: u64,
}

/// On a card with room: one heap holds 16 of the largest copies at least.
const WIDE: Shape = Shape { heap: 16 << 20, largest: 1 << 20, slack: 64 << 20 };
/// On a card short of memory. The largest copy is half a heap: past that a
/// heap would hold one copy, and save no call.
const TIGHT: Shape = Shape { heap: 1 << 20, largest: 512 << 10, slack: 16 << 20 };
/// For what the wide heaps refuse, on an AMD card: a committed buffer of 64 KiB takes 256 KiB there
/// (`crate::copyheaps`), so a heap of 256 KiB kept by one copy takes no more than that copy
/// committed, and no bound is needed. With one, copies that live on pinned the heaps at it and the
/// rest were committed all the same (the tests below: 96 of 100).
const PACKED: Shape = Shape { heap: crate::copyheaps::SLAB, largest: crate::copyheaps::MOST, slack: u64::MAX };
/// The same where a committed buffer takes its own bytes alone: bounded.
const PACKED_BOUND: Shape = Shape { slack: 64 << 20, ..PACKED };
/// A buffer's placement alignment.
const ALIGN: u64 = 1 << 16;

/// The bytes of copies placed and alive, and of the heaps that hold them
/// (with the one placed in now).
#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
}

static COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
};

/// A heap's share of `Counts::kept`, given back when the last copy in it
/// and the heap's turn as the one placed in are over.
struct Book {
    counts: &'static Counts,
    heap: u64,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(self.heap, Relaxed);
    }
}

/// A copy's place: kept with the copy, it counts the copy's bytes as alive
/// and its heap as kept until the copy is let go.
pub(crate) struct Placed {
    book: Arc<Book>,
    bytes: u64,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.book.counts.live.fetch_sub(self.bytes, Relaxed);
    }
}

/// Where in a heap of `heap` bytes whose next free offset is `next` a buffer of `size`
/// bytes goes (the offset, and the next free one after it); `None` if it
/// does not fit.
fn fit(heap: u64, next: u64, size: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= heap).then_some((at, end))
}

/// Whether one more heap may be made for a copy of `size` bytes, with
/// `live` bytes of copies alive and `kept` bytes of heaps kept.
fn may_grow(shape: &Shape, live: u64, kept: u64, size: u64) -> bool {
    kept.saturating_add(shape.heap)
        <= live
            .saturating_add(size)
            .saturating_mul(2)
            .saturating_add(shape.slack)
}

/// The heap placed in now, and its next free offset.
struct Now<H> {
    heap: H,
    next: u64,
    book: Arc<Book>,
}

/// The heaps copies are placed in, of `H` (a host heap; a stand-in in the
/// tests).
struct Slabs<H> {
    shape: &'static Shape,
    counts: &'static Counts,
    now: Option<Now<H>>,
}

impl<H: Clone> Slabs<H> {
    /// A heap and an offset in it, never placed before, for a buffer of
    /// `size` bytes, made by `make` if the last does not hold it; `None`
    /// for a copy to commit on its own.
    fn place(&mut self, size: u64, make: impl FnOnce() -> Option<H>) -> Option<(H, u64, Placed)> {
        let shape = self.shape;
        if size == 0 || size > shape.largest {
            return None;
        }
        let bytes = size.next_multiple_of(ALIGN);
        let counts = self.counts;
        if let Some(n) = self.now.as_mut()
            && let Some((at, end)) = fit(shape.heap, n.next, bytes)
        {
            n.next = end;
            counts.live.fetch_add(bytes, Relaxed);
            let placed = Placed {
                book: n.book.clone(),
                bytes,
            };
            return Some((n.heap.clone(), at, placed));
        }
        // The last heap is let go here: the copies in it hold it.
        self.now = None;
        if !may_grow(shape, counts.live.load(Relaxed), counts.kept.load(Relaxed), bytes) {
            return None;
        }
        let heap = make()?;
        counts.kept.fetch_add(shape.heap, Relaxed);
        let book = Arc::new(Book { counts, heap: shape.heap });
        let (at, end) = fit(shape.heap, 0, bytes)?;
        counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed {
            book: book.clone(),
            bytes,
        };
        self.now = Some(Now {
            heap: heap.clone(),
            next: end,
            book,
        });
        Some((heap, at, placed))
    }
}

static SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    shape: &WIDE,
    counts: &COUNTS,
    now: None,
});
/// The same on a card short of memory.
static SMALL_SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    shape: &TIGHT,
    counts: &COUNTS,
    now: None,
});

/// The same on a card with room, for the copies the wide heaps refuse ([`may_grow`]): a few copies
/// that live on pin those heaps at their bound, and every copy after was committed in the frame that
/// asked for it (121,000 in two hours on an RX 7800 XT, up to 0.9 s of one frame in the driver with
/// the card near full). Counted apart, so the wide heaps' bound does not hold these too.
static PAST_COUNTS: Counts = Counts { live: AtomicU64::new(0), kept: AtomicU64::new(0) };
static PAST_SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    shape: &PACKED_BOUND,
    counts: &PAST_COUNTS,
    now: None,
});

/// Heaps made ahead and the most there are: of [`TIGHT`] on a card short of memory, copies of 64 KiB
/// for 256 views; of [`PACKED`] on one with room, for 512 (a burst of the world's loading asks for
/// some 700). Their bytes are the card's (16 and 32 MiB), so no more than that.
static SPARE: Mutex<Vec<ID3D12Heap>> = Mutex::new(Vec::new());
static SPARE_TAKEN: std::sync::Condvar = std::sync::Condvar::new();
const SPARES: usize = 16;
const SPARES_ROOMY: usize = 128;

/// Heaps taken ready, and made by the copy that asked since none was.
static SPARE_COUNT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The measures of the heaps made ahead on this card, and how many.
fn ahead() -> (&'static Shape, usize) {
    if crate::cardmem::roomy() { (&PACKED, SPARES_ROOMY) } else { (&TIGHT, SPARES) }
}

/// The thread that makes heaps ahead ([`ahead`]), started at the first call; whether it runs.
fn maker() -> bool {
    static MAKER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MAKER.get_or_init(|| {
        let (shape, most) = ahead();
        std::thread::Builder::new()
            .name("rockstche spare heaps".to_owned())
            .spawn(move || {
                loop {
                    let mut ready = SPARE.lock().unwrap_or_else(|e| e.into_inner());
                    while ready.len() >= most {
                        ready = SPARE_TAKEN.wait(ready).unwrap_or_else(|e| e.into_inner());
                    }
                    drop(ready);
                    // Not under the lock: a copy then never waits for this.
                    match make(shape) {
                        Some(heap) => SPARE.lock().unwrap_or_else(|e| e.into_inner()).push(heap),
                        None => std::thread::sleep(std::time::Duration::from_secs(1)),
                    }
                }
            })
            .is_ok()
    })
}

/// A heap made ahead ([`ahead`]) by a thread of ours, or made here where
/// none is ready.
fn spare() -> Option<ID3D12Heap> {
    if maker() {
        let heap = SPARE.lock().unwrap_or_else(|e| e.into_inner()).pop();
        SPARE_TAKEN.notify_one();
        if heap.is_some() {
            SPARE_COUNT[0].fetch_add(1, Relaxed);
            return heap;
        }
    }
    SPARE_COUNT[1].fetch_add(1, Relaxed);
    make(ahead().0)
}

/// A heap and an offset in it, never placed before, for a buffer of
/// `size` bytes, and the place to keep with the copy; `None` for a copy to
/// commit on its own. `ROCKSTCHE_OWNED_SLAB_PAST=0` leaves what the wide
/// heaps refuse committed, as before.
pub(crate) fn place(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    static ON: std::sync::OnceLock<[bool; 2]> = std::sync::OnceLock::new();
    let [on, past] = *ON.get_or_init(|| {
        ["ROCKSTCHE_OWNED_SLAB", "ROCKSTCHE_OWNED_SLAB_PAST"]
            .map(|name| !matches!(std::env::var(name).as_deref().map(str::trim), Ok("0" | "off" | "false")))
    });
    if !on {
        return None;
    }
    if !crate::cardmem::roomy() {
        return SMALL_SLABS.lock().unwrap_or_else(|e| e.into_inner()).place(size, spare);
    }
    if past {
        maker();
    }
    let wide = SLABS.lock().unwrap_or_else(|e| e.into_inner()).place(size, || make(&WIDE));
    if wide.is_some() || !past {
        return wide;
    }
    let mut slabs = PAST_SLABS.lock().unwrap_or_else(|e| e.into_inner());
    if crate::host::host().is_some_and(|h| amd(h)) {
        slabs.shape = &PACKED;
    }
    slabs.place(size, spare)
}

/// Whether the card is an AMD one (asked of the adapter once).
fn amd(host: &crate::host::Host) -> bool {
    static AMD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AMD.get_or_init(|| host.is_amd())
}

/// The memory line's part: MB alive and kept in the wide heaps (the small ones on a card short of
/// memory) and in those past their bound; heaps taken ready, and made while a copy waited.
pub(crate) fn figures() -> [u64; 6] {
    [
        COUNTS.live.load(Relaxed) >> 20,
        COUNTS.kept.load(Relaxed) >> 20,
        PAST_COUNTS.live.load(Relaxed) >> 20,
        PAST_COUNTS.kept.load(Relaxed) >> 20,
        SPARE_COUNT[0].load(Relaxed),
        SPARE_COUNT[1].load(Relaxed),
    ]
}

/// The buffer of a buffer object's copy of `size` bytes, placed with the
/// other copies, and its place to keep with it; `None` for one to commit on
/// its own. The lists' translation makes these at a view's first use, and a
/// committed one is a call into the kernel that a submission of the title
/// then waits for.
/// `ROCKSTCHE_UPLOADED_SLAB=0` turns it off.
pub(crate) fn uploaded_buffer(size: u64) -> Option<(windows::Win32::Graphics::Direct3D12::ID3D12Resource, Placed)> {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| {
        !matches!(std::env::var("ROCKSTCHE_UPLOADED_SLAB").as_deref().map(str::trim), Ok("0" | "off" | "false"))
    });
    if !on {
        return None;
    }
    let (heap, offset, placed) = place(size)?;
    let buffer = crate::host::host()?
        .uav_buffer_from(&heap, offset, size)
        .filter(|buffer| crate::poolheap::hold(buffer, &heap))?;
    crate::streamload::placed();
    Some((buffer, placed))
}

fn make(shape: &Shape) -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: shape.heap,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    let began = std::time::Instant::now();
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    crate::streamload::slow("a heap of copies", shape.heap, began.elapsed(), std::panic::Location::caller());
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = ?made.err(), "host copies: no heap to place them in: each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    // As the committed copies (`Host::uav_buffer`).
    crate::residency::set_heap(&host.device, &heap, crate::residency::Priority::Elevated);
    crate::host::name(&heap, || "host copies of memory the GPU owns".to_owned());
    tracing::debug!(
        live_mb = COUNTS.live.load(Relaxed) >> 20,
        kept_mb = (COUNTS.kept.load(Relaxed) + shape.heap) >> 20,
        "host copies: a heap made for copies of memory the GPU owns"
    );
    Some(heap)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAP: u64 = WIDE.heap;
    const LARGEST: u64 = WIDE.largest;
    const SLACK: u64 = WIDE.slack;

    fn counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn copies_are_placed_one_after_another_on_64_kib() {
        assert_eq!(fit(HEAP, 0, 1), Some((0, ALIGN)));
        assert_eq!(fit(HEAP, ALIGN, 3 * ALIGN), Some((ALIGN, 4 * ALIGN)));
        assert_eq!(fit(HEAP, ALIGN + 1, ALIGN), Some((2 * ALIGN, 3 * ALIGN)));
    }

    #[test]
    fn a_copy_that_does_not_fit_asks_for_a_new_heap() {
        assert_eq!(fit(HEAP, HEAP - ALIGN, ALIGN), Some((HEAP - ALIGN, HEAP)));
        assert_eq!(fit(HEAP, HEAP - ALIGN, ALIGN + 1), None);
        assert_eq!(fit(HEAP, HEAP, 1), None);
        assert_eq!(fit(HEAP, u64::MAX - 1, ALIGN), None);
    }

    #[test]
    fn the_largest_copy_fits_a_fresh_heap_many_times() {
        const { assert!(LARGEST <= HEAP / 16) };
        assert_eq!(fit(HEAP, 0, LARGEST), Some((0, LARGEST)));
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            shape: &WIDE,
            counts: c,
            now: None,
        };
        let a = slabs.place(1, || Some(1)).unwrap();
        let b = slabs.place(ALIGN + 1, || unreachable!()).unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(slabs.place(LARGEST + 1, || unreachable!()).is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        slabs.now = None;
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end.
    fn churn(life: impl Fn(u32) -> Option<u32>) -> (u32, u32, u64, u64) {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            shape: &WIDE,
            counts: c,
            now: None,
        };
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            match slabs.place(ALIGN, || Some(n)) {
                Some((_, _, p)) => {
                    placed += 1;
                    match life(n) {
                        Some(l) => alive.entry(n + l.max(1)).or_default().push(p),
                        None => forever.push(p),
                    }
                }
                None => committed += 1,
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            most = most.max(live);
            assert!(
                kept <= 2 * most + SLACK + HEAP,
                "kept {kept} most alive {most} at {n}"
            );
        }
        (
            placed,
            committed,
            c.live.load(Relaxed),
            c.kept.load(Relaxed),
        )
    }

    /// Copies let go after a few hundred others, as a frame's are: all are
    /// placed.
    #[test]
    fn short_lived_copies_are_all_placed() {
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300));
        assert_eq!((placed, committed), (200_000, 0));
        // The copies of about two heaps alive at the end.
        assert!(kept <= 3 * HEAP, "kept {kept}");
    }

    /// Lifetimes from one copy to about 100,000, spread: the heaps kept stay
    /// within the bound, and every copy is placed or committed.
    #[test]
    fn staggered_lifetimes_stay_within_the_bound() {
        let (placed, committed, _, _) = churn(|n| Some(n.wrapping_mul(2_654_435_761) % 100_000));
        assert_eq!(placed + committed, 200_000);
    }

    /// One copy in seven kept for good pins every heap: past the bound the
    /// rest are committed on their own, and the heaps kept stay within it.
    #[test]
    fn copies_kept_for_good_fall_back_to_their_own_buffers() {
        let (placed, committed, _, _) = churn(|n| (n % 7 != 0).then_some(300));
        assert!(
            placed > 0 && committed > 0,
            "placed {placed} committed {committed}"
        );
    }

    /// What the wide heaps refuse goes in heaps of 256 KiB: on an AMD card none is left to commit,
    /// however many copies live on, and the heaps take no more than the copies committed would
    /// (256 KiB each); elsewhere they stay within their bound.
    #[test]
    fn copies_past_the_wide_heaps_bound_go_in_small_heaps() {
        for (every, life) in [(7, 300), (16, 3000), (97, 300), (400, 3000)] {
            for shape in [&PACKED, &PACKED_BOUND] {
                let (w, t) = (counts(), counts());
                let mut wide = Slabs::<u32> { shape: &WIDE, counts: w, now: None };
                let mut small = Slabs::<u32> { shape, counts: t, now: None };
                let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
                let mut forever = Vec::new();
                let (mut past, mut committed, mut most) = (0, 0, 0);
                for n in 0..100_000u32 {
                    alive.remove(&n);
                    let placed = wide.place(ALIGN, || Some(n)).or_else(|| {
                        past += 1;
                        small.place(ALIGN, || Some(n))
                    });
                    match placed {
                        Some((_, _, p)) if n % every == 0 => forever.push(p),
                        Some((_, _, p)) => alive.entry(n + life).or_default().push(p),
                        None => committed += 1,
                    }
                    let (live, kept) = (t.live.load(Relaxed), t.kept.load(Relaxed));
                    most = most.max(live);
                    assert!(kept <= 4 * live + shape.heap, "kept {kept} alive {live} at {n}");
                    assert!(kept <= (2 * most).saturating_add(shape.slack).saturating_add(shape.heap), "kept {kept} at {n}");
                }
                assert!(past > 0, "the wide heaps refused none");
                if shape.slack == u64::MAX {
                    assert_eq!(committed, 0, "of {past}, one in {every} for good");
                }
            }
        }
    }

    /// On a card short of memory: two of the largest copies to a heap, a
    /// larger one committed, and the heaps kept within their tighter bound.
    #[test]
    fn a_small_card_has_small_heaps() {
        const { assert!(TIGHT.largest * 2 == TIGHT.heap) };
        let c = counts();
        let mut slabs = Slabs::<u32> { shape: &TIGHT, counts: c, now: None };
        let a = slabs.place(TIGHT.largest, || Some(1)).unwrap();
        let b = slabs.place(TIGHT.largest, || unreachable!()).unwrap();
        let d = slabs.place(1, || Some(2)).unwrap();
        assert_eq!((a.1, b.1, d.0, d.1), (0, TIGHT.largest, 2, 0));
        assert!(slabs.place(TIGHT.largest + 1, || unreachable!()).is_none());
        assert_eq!(c.kept.load(Relaxed), 2 * TIGHT.heap);
        drop((a, b));
        assert_eq!(c.kept.load(Relaxed), TIGHT.heap, "a heap goes with its last copy");
        drop(d);
        // One copy in sixteen kept for good pins each heap: bounded.
        let mut forever = Vec::new();
        for n in 0..20_000u32 {
            if let Some((_, _, p)) = slabs.place(ALIGN, || Some(n))
                && n % 16 == 0
            {
                forever.push(p);
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            assert!(kept <= 2 * live + TIGHT.slack + 2 * TIGHT.heap, "kept {kept} alive {live} at {n}");
        }
    }
}
