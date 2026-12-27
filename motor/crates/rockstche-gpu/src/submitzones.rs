//! The submit path's zones in the profiler (builds that are its client,
//! `rockstche_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".
//!
//! In every build the stages of the submissions are timed too, and said
//! beside the frame line ([`line`]): which of them a slow preparing is.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use rockstche_tracy::Zone;

/// A place or stage that has a zone.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

/// The stages timed: `Host::submit`'s, by their place in [`Place`].
const NAMES: [&str; 17] = [
    "lock", "plan", "blocked", "sweep", "begin", "write-watch asking", "steps", "preludes", "refreshes", "snapshots",
    "pieces", "textures", "small and heap copies", "card before", "execute", "after", "sync",
];
static TIMED_NS: [AtomicU64; NAMES.len()] = [const { AtomicU64::new(0) }; NAMES.len()];
/// The submissions' own: how many, clock cycles from begin to end, and those of them their
/// threads were running.
static WHOLE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Microseconds submissions waited for the last of the helpers' jobs ([`helped`]).
static HELP_US: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The stage of the submission this thread is timing, and since when.
    static TIMING: Cell<Option<(usize, Instant)>> = const { Cell::new(None) };
}

/// The stage timed now is over: `next` begins.
fn turn(next: Option<usize>) {
    let now = Instant::now();
    if let Some((at, since)) = TIMING.replace(next.map(|n| (n, now))) {
        TIMED_NS[at].fetch_add((now - since).as_nanos() as u64, Relaxed);
    }
}

/// The clock's cycles, and those this thread has run.
fn cycles() -> (u64, u64) {
    use windows_sys::Win32::System::Threading::GetCurrentThread;
    use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;
    let mut ran = 0;
    // SAFETY: this thread's pseudo-handle and a local; the clock has no preconditions.
    unsafe {
        QueryThreadCycleTime(GetCurrentThread(), &mut ran);
        (std::arch::x86_64::_rdtsc(), ran)
    }
}

/// A preparing waited `took` for the helpers after its own share of a spread refresh.
pub(crate) fn helped(took: std::time::Duration) {
    HELP_US.fetch_add(took.as_micros() as u64, Relaxed);
}

/// The parts of the stage "textures".
#[derive(Clone, Copy)]
pub(crate) enum Part {
    /// The mip handles' copies recorded and sent.
    Mips,
    /// The slots showing them made again.
    MipSlots,
    /// The drain's reads of textures' bytes.
    Reads,
    /// The uploads recorded and sent.
    Uploads,
    /// The slots the events wrote, made.
    Slots,
    /// The held slots due, and those whose released texture no list reads.
    Flips,
    /// Of the mips' copies: the look at the card's memory, with what it drops.
    MipTrim,
    /// Of them: textures found, and made where nobody had yet.
    MipFinds,
    /// Of them: the list closed and put on the queue.
    MipSends,
    /// Of them: what is let go after the send.
    MipDrops,
    /// Objects used under an open write lock, up ahead of their lists (`crate::openobj`).
    Open,
}
const PART_NAMES: [&str; 11] =
    ["mip copies", "mip slots", "reads", "uploads", "slots", "flips", "of the copies trim", "finds", "sends", "drops", "open objects"];
static PART_NS: [AtomicU64; PART_NAMES.len()] = [const { AtomicU64::new(0) }; PART_NAMES.len()];

/// What the stage "textures" had to do.
#[derive(Clone, Copy)]
pub(crate) enum Tally {
    Reads,
    ReadBytes,
    MipSlots,
    Slots,
    Flips,
    OnCard,
    OnCardBytes,
    Open,
    OpenBytes,
    OpenWrote,
}
static TALLY: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
/// The lines said ([`line`]).
static LINES: AtomicU64 = AtomicU64::new(0);
/// Frames presented since the last line.
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// `part` took from `since` until now.
pub(crate) fn part(part: Part, since: Instant) {
    PART_NS[part as usize].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
}

pub(crate) fn tally(of: Tally, n: u64) {
    TALLY[of as usize].fetch_add(n, Relaxed);
}

pub(crate) fn lines() -> u64 {
    LINES.load(Relaxed)
}

/// A frame was presented.
pub(crate) fn frame() {
    FRAMES.fetch_add(1, Relaxed);
}

/// Per frame, the stages of the submissions since the last line, the longest first.
pub(crate) fn line() {
    let frames = FRAMES.swap(0, Relaxed) as f64;
    let shared = crate::texevents::spread();
    LINES.fetch_add(1, Relaxed);
    if frames <= 0.0 {
        return;
    }
    let parts: Vec<String> = PART_NS
        .iter()
        .zip(PART_NAMES)
        .map(|(t, n)| format!("{n} {:.2}", t.swap(0, Relaxed) as f64 / 1e6 / frames))
        .collect();
    let [reads, bytes, mip_slots, slots, flips, on_card, on_card_bytes, open, open_bytes, open_wrote] = std::array::from_fn(|i| TALLY[i].swap(0, Relaxed) as f64 / frames);
    let mut stages: Vec<(f64, &str)> =
        TIMED_NS.iter().zip(NAMES).map(|(t, n)| (t.swap(0, Relaxed) as f64 / 1e6 / frames, n)).collect();
    let [count, clock, ran] = std::array::from_fn(|i| WHOLE[i].swap(0, Relaxed) as f64);
    let help = HELP_US.swap(0, Relaxed) as f64 / 1e3 / frames;
    if count < 1.0 {
        return;
    }
    let whole: f64 = stages.iter().map(|s| s.0).sum();
    stages.sort_by(|a, b| b.0.total_cmp(&a.0));
    let said: Vec<String> = stages.iter().filter(|s| s.0 >= 0.01).map(|(ms, n)| format!("{n} {ms:.2}")).collect();
    tracing::info!(
        "submissions, per frame over {frames:.0} frames: {:.1}, {whole:.2} ms, their threads running {:.0}% of it; \
         waiting for helpers {help:.2} ms; by stage, ms: {}",
        count / frames,
        ran / clock.max(1.0) * 100.0,
        said.join(", ")
    );
    tracing::info!(
        "submissions, the textures' stage per frame, ms: {}; it read {reads:.1} textures of {:.2} MB and made {mip_slots:.0} \
         slots of mips, {slots:.0} of events, {flips:.0} held; detiled on the card {on_card:.1} of {:.2} MB; the reads shared with the helpers: {shared}; \
         {open:.1} open objects of {:.2} MB, {:.2} MB of them sent",
        parts.join(", "),
        bytes / 1e6,
        on_card_bytes / 1e6,
        open_bytes / 1e6,
        open_wrote / 1e6
    );
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
}

fn of(place: Place) -> Zone {
    use rockstche_tracy::location as at;
    if !rockstche_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
    /// The stage timed that goes on after it.
    paused: Option<usize>,
    /// A submission's: the cycles at its begin.
    whole: Option<(u64, u64)>,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    let paused = TIMING.get().map(|t| t.0);
    if paused.is_some() {
        turn(None);
    }
    if !rockstche_tracy::ON {
        return Opened { zone: None, outer: None, paused, whole: None };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer, paused, whole: None }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    let paused = TIMING.get().map(|t| t.0);
    turn(Some(Place::Lock as usize));
    let whole = Some(cycles());
    if !rockstche_tracy::ON {
        return Opened { zone: None, outer: None, paused, whole };
    }
    let zone = rockstche_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer, paused, whole }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Some((clock, ran)) = self.whole {
            let now = cycles();
            WHOLE[0].fetch_add(1, Relaxed);
            WHOLE[1].fetch_add(now.0.saturating_sub(clock), Relaxed);
            WHOLE[2].fetch_add(now.1.saturating_sub(ran), Relaxed);
        }
        if self.whole.is_some() || self.paused.is_some() {
            turn(self.paused);
        }
        if !rockstche_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        drop(STAGE.with(|s| s.take()));
        drop(self.zone.take());
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    if TIMING.get().is_some() && (place as usize) < NAMES.len() {
        turn(Some(place as usize));
    }
    if !rockstche_tracy::ON {
        return;
    }
    drop(STAGE.with(|s| s.take()));
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use rockstche_tracy::location as at;
    if !rockstche_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}
