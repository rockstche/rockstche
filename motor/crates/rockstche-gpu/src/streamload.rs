//! What the world's loading (`rockstche-hle`'s dstorage workers) and the lists'
//! translation tell each other, and the line a stutter leaves in the log.
//! The priorities while a submission waits are adapted from another port of the
//! same code, GPL-3.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

static SUBMITTING: AtomicUsize = AtomicUsize::new(0);
static SUBMIT_WAIT_US: AtomicU64 = AtomicU64::new(0);

static WAITING: AtomicUsize = AtomicUsize::new(0);
static READS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// While it lives, a submission of the title waits for lists of ours to be
/// translated ([`submitting`]).
pub(crate) struct Submission(std::time::Instant);

impl Submission {
    pub(crate) fn begin() -> Self {
        if SUBMITTING.fetch_add(1, Relaxed) == 0 {
            SUBMITTER.store(current_thread(), Relaxed);
            WAITS.fetch_add(1, Relaxed);
        }
        Self(std::time::Instant::now())
    }

    /// It has waited a while: the translators go first until no submission
    /// waits ([`boost`]).
    pub(crate) fn hurry(&self) {
        if boost_on() {
            boost(true);
        }
    }
}

impl Drop for Submission {
    fn drop(&mut self) {
        SUBMITTING.fetch_sub(1, Relaxed);
        SUBMIT_WAIT_US.fetch_add(self.0.elapsed().as_micros() as u64, Relaxed);
        if !submitting() {
            boost(false);
        }
    }
}

/// The thread of the submission that waits, and how many waits there were
/// (what [`watch`] tells one from the next by).
static SUBMITTER: AtomicU32 = AtomicU32::new(0);
static WAITS: AtomicU64 = AtomicU64::new(0);

fn current_thread() -> u32 {
    // SAFETY: a plain call.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

/// The translators' thread handles and whether they are raised now.
static TRANSLATORS: Mutex<(Vec<usize>, bool)> = Mutex::new((Vec::new(), false));
static RAISED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `ROCKSTCHE_THIN_BOOST=0` turns [`boost`] and [`raised`] off.
fn boost_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("ROCKSTCHE_THIN_BOOST").map_or(true, |v| v.trim() != "0"))
}

/// This thread translates lists: kept for [`boost`].
pub(crate) fn translator() {
    use windows_sys::Win32::System::Threading::{OpenThread, THREAD_SET_INFORMATION};
    // SAFETY: a handle to this thread, kept for the run (the thread ends with it).
    let handle = unsafe { OpenThread(THREAD_SET_INFORMATION, 0, current_thread()) };
    if !handle.is_null() {
        TRANSLATORS.lock().unwrap_or_else(|e| e.into_inner()).0.push(handle as usize);
    }
}

/// The translators above the title's threads and the loading's, only while a
/// submission waits for them; their own priority (above normal) otherwise.
fn boost(up: bool) {
    use windows_sys::Win32::System::Threading::{
        SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST,
    };
    if RAISED.load(Relaxed) == up {
        return;
    }
    let mut t = TRANSLATORS.lock().unwrap_or_else(|e| e.into_inner());
    // Another submission may have begun to wait since.
    if t.1 == up || (!up && submitting()) {
        return;
    }
    t.1 = up;
    RAISED.store(up, Relaxed);
    for &handle in &t.0 {
        // SAFETY: handles of live threads of ours.
        unsafe { SetThreadPriority(handle as _, if up { THREAD_PRIORITY_HIGHEST } else { THREAD_PRIORITY_ABOVE_NORMAL }) };
    }
}

/// This thread above the others until the guard goes: the title's thread that
/// rewrites a global table holds locks the translators wait for.
pub(crate) struct Raised(Option<i32>);

/// `ROCKSTCHE_SUBMIT_PRIORITY=1`, for tests (no faster on an RX 9070 XT, where nothing took the
/// processor from it): without it [`submitter`] and [`helper`] change nothing, and the thread
/// that prepares a submission, and the kept threads it waits for in it, are at the priority they
/// started with, behind the translators.
pub(crate) fn submit_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("ROCKSTCHE_SUBMIT_PRIORITY").is_ok_and(|v| v.trim() == "1");
        tracing::info!(on, "submissions: prepared above the threads that translate lists (ROCKSTCHE_SUBMIT_PRIORITY)");
        on
    })
}

/// This thread above the others until the guard goes: it prepares a submission, and the card has
/// nothing to do until that is sent.
pub(crate) fn submitter() -> Raised {
    if submit_priority() { raise() } else { Raised(None) }
}

/// This thread does parts of a submission's preparing, which waits for the last of them (they
/// were at normal priority, below the translators: on a processor with every core busy the
/// submission waited for threads that did not get to run).
pub(crate) fn helper() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    if submit_priority() {
        // SAFETY: this thread's pseudo-handle, used at once.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    }
}

pub(crate) fn raised() -> Raised {
    if boost_on() { raise() } else { Raised(None) }
}

fn raise() -> Raised {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };
    // SAFETY: this thread's pseudo-handle, used at once.
    unsafe {
        let was = GetThreadPriority(GetCurrentThread());
        // Only up, and never an idle or time critical thread.
        let moved = (-2..THREAD_PRIORITY_HIGHEST).contains(&was)
            && SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) != 0;
        Raised(moved.then_some(was))
    }
}

impl Drop for Raised {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
        if let Some(was) = self.0 {
            // SAFETY: as in [`raised`].
            unsafe { SetThreadPriority(GetCurrentThread(), was) };
        }
    }
}

/// `ROCKSTCHE_STUTTER_STACKS=1`: when a submission has waited 60 ms, and again
/// at 250, `say` logs where the translators and the thread that waits are.
pub fn watch(say: fn(u32, u64)) {
    if std::env::var("ROCKSTCHE_STUTTER_STACKS").as_deref() != Ok("1") {
        return;
    }
    let _ = std::thread::Builder::new().name("rockstche stutters".to_owned()).spawn(move || {
        let (mut wait, mut since, mut said, mut lines) = (0, std::time::Instant::now(), 0, 0);
        while lines < 80 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let now = WAITS.load(Relaxed);
            if !submitting() || now != wait {
                (wait, since, said) = (now, std::time::Instant::now(), 0);
                continue;
            }
            let ms = since.elapsed().as_millis() as u64;
            if (said == 0 && ms >= 60) || (said == 1 && ms >= 250) {
                said += 1;
                lines += 1;
                say(SUBMITTER.load(Relaxed), ms);
            }
        }
    });
}

/// Whether a submission of the title waits now for its lists to be translated.
pub fn submitting() -> bool {
    SUBMITTING.load(Relaxed) != 0
}

/// Reads waiting for a worker now.
pub fn waiting(reads: usize) {
    WAITING.store(reads, Relaxed);
}

/// A read of `bytes` was done.
pub fn read(bytes: u64) {
    READS.fetch_add(1, Relaxed);
    BYTES.fetch_add(bytes, Relaxed);
}

/// Bytes read so far, and presented frames so far that drew next to nothing (a
/// loading screen's: the map and the pause menu draw a hundred and more).
pub(crate) fn loaded() -> [u64; 2] {
    [BYTES.load(Relaxed), BARE.load(Relaxed)]
}

static BARE: AtomicU64 = AtomicU64::new(0);
const BARE_DRAWS: u64 = 32;

/// A read could not start: the staging room was taken.
pub fn refused() {
    REFUSED.fetch_add(1, Relaxed);
}

/// Card buffers committed on their own and the time the host took for them,
/// and buffers placed in a shared heap instead (`crate::ownedslab`).
static COMMITTED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static PLACED: AtomicU64 = AtomicU64::new(0);

/// A card buffer was committed on its own, in `took`.
pub(crate) fn committed(took: std::time::Duration) {
    COMMITTED[0].fetch_add(1, Relaxed);
    COMMITTED[1].fetch_add(took.as_micros() as u64, Relaxed);
}

/// Buffers committed on their own since the start, and the microseconds they took.
pub(crate) fn committed_so_far() -> [u64; 2] {
    [0, 1].map(|i| COMMITTED[i].load(Relaxed))
}

/// Says a creation in the card's memory the driver held for long (50 ms or more), with who asked:
/// where a long frame's time went. `on`: the thread's name, ours or the title's.
pub(crate) fn slow(what: &str, bytes: u64, took: std::time::Duration, at: &std::panic::Location) {
    if took.as_millis() < 50 {
        return;
    }
    let file = at.file().rsplit(['/', '\\']).next().unwrap_or("?");
    tracing::info!(
        ms = took.as_millis() as u64,
        kib = bytes >> 10,
        left_mb = crate::cardmem::room().min(u64::MAX >> 1) >> 20,
        by = %format_args!("{file}:{}", at.line()),
        on = std::thread::current().name().unwrap_or("a thread of the title"),
        "slow creation in the card's memory: {what}"
    );
}

/// A buffer object's copy was placed in a shared heap.
pub(crate) fn placed() {
    PLACED.fetch_add(1, Relaxed);
}

type Resource = windows::Win32::Graphics::Direct3D12::ID3D12Resource;

/// Copies' buffers let go, for the host to destroy on a thread of ours.
static GONE: Mutex<Vec<Resource>> = Mutex::new(Vec::new());
static GONE_COME: std::sync::Condvar = std::sync::Condvar::new();
/// With this many waiting, the rest are destroyed where they are let go.
const GONE_MOST: usize = 8192;

/// A copy with `buffer` goes: the thread of [`GONE`] takes a reference, so
/// that the last one is let go there. `ROCKSTCHE_LET_GO_THREAD=0` turns it off.
pub(crate) fn let_go(buffer: &Resource) {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = *ON.get_or_init(|| {
        std::env::var("ROCKSTCHE_LET_GO_THREAD").map_or(true, |v| v.trim() != "0")
            && std::thread::Builder::new()
                .name("rockstche let go".to_owned())
                .spawn(|| {
                    loop {
                        let mut gone = GONE.lock().unwrap_or_else(|e| e.into_inner());
                        while gone.is_empty() {
                            gone = GONE_COME.wait(gone).unwrap_or_else(|e| e.into_inner());
                        }
                        let batch = std::mem::take(&mut *gone);
                        drop(gone);
                        // The copy itself lets go of it right after it was
                        // queued: past that, this is the last reference.
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        drop(batch);
                    }
                })
                .is_ok()
    });
    if !on {
        return;
    }
    let mut gone = GONE.lock().unwrap_or_else(|e| e.into_inner());
    if gone.len() < GONE_MOST {
        gone.push(buffer.clone());
        GONE_COME.notify_one();
    }
}

/// The counters as the frame before left them.
#[derive(Default)]
pub(crate) struct Stutters {
    last: [u64; 7],
    said: u32,
}

/// A frame this long, in the world, is said ([`Stutters::frame`]).
const LONG_MS: u128 = 100;
/// And no more lines than this a run.
const MOST_LINES: u32 = 400;

impl Stutters {
    /// After each presented frame: a line for one that took [`LONG_MS`] or more.
    pub(crate) fn frame(&mut self, took: std::time::Duration, draws: u64) {
        if draws <= BARE_DRAWS {
            BARE.fetch_add(1, Relaxed);
        }
        let now = [
            SUBMIT_WAIT_US.load(Relaxed),
            READS.load(Relaxed),
            BYTES.load(Relaxed),
            REFUSED.load(Relaxed),
            COMMITTED[0].load(Relaxed),
            COMMITTED[1].load(Relaxed),
            PLACED.load(Relaxed),
        ];
        let d: [u64; 7] = std::array::from_fn(|i| now[i].wrapping_sub(self.last[i]));
        self.last = now;
        if took.as_millis() < LONG_MS || self.said >= MOST_LINES {
            return;
        }
        self.said += 1;
        tracing::info!(
            ms = took.as_millis() as u64,
            draws,
            submissions_waited_ms = d[0] / 1000,
            reads = d[1],
            read_mb = d[2] >> 20,
            reads_held_back = d[3],
            reads_waiting = WAITING.load(Relaxed),
            pipelines_being_made = crate::pipeline::making(),
            buffers_committed = d[4],
            buffers_ms = d[5] / 1000,
            buffers_placed = d[6],
            "stutter: a long frame"
        );
    }
}
