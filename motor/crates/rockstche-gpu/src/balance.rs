//! Which side has time to spare, the card or the processor, and the way the
//! title records its frames that uses it.
//!
//! There are two ways, picked before the title runs. With eight recording
//! threads (`apps/rockstche`, subrender) the processor's work is spread
//! wider, and the title's own asynchronous compute is off. With the title's
//! five, that compute is on, and on the card's compute queue
//! (`crate::queues`) it runs beside the graphics work: more for a card that
//! is always busy, at the price of fewer recording threads.
//!
//! While a frame of the world is drawn below the frame-rate cap, a thread of
//! its own measures how busy the card's graphics engine and the processor
//! are ([`looked`]), and keeps what it found for the next start
//! ([`decide`]), in `equilibrio.txt` of the data folder. The first run on a
//! PC has the eight threads.
//!
//! The second way has been played on one card. So a run in it leaves a mark
//! in the file, which the title's ordinary end takes away: the next start
//! finds the mark of a run that fell, and stays with the threads until the
//! engine is another one. The same where the card, in the second way, turns
//! out to wait for the processor.
//!
//! `ROCKSTCHE_SUBRENDER_WORKERS` (the launcher's "Placa e processador") picks
//! by hand, and nothing is then kept.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, Once};
use std::time::Duration;

const FILE: &str = "equilibrio.txt";
/// The card is what holds the frame rate from this share of its time on.
const CARD_FULL: f64 = 90.0;
/// Below it the card waits for the processor.
const CARD_WAITS: f64 = 80.0;
/// Below it the counter does not show the card's work at all.
const NOTHING: f64 = 1.0;
/// The processor has no time to give from this share on.
const PROCESSOR_FULL: f64 = 85.0;
/// Looks before the first decision, the looks kept, and the time between two.
const FIRST: usize = 6;
const KEPT: usize = 30;
const BETWEEN: Duration = Duration::from_secs(20);
/// Draws a frame of the world has at least; menus and loading have fewer.
const WORLD: f64 = 2500.0;

/// This run has the title's compute beside the graphics work, picked here.
static TOGETHER: AtomicBool = AtomicBool::new(false);
/// [`at_start`] picked: what is measured is kept for the next start.
static PICKED: AtomicBool = AtomicBool::new(false);
/// Counts the frame lines of the world below the cap.
static LINES: AtomicU64 = AtomicU64::new(0);
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    /// The engine it was written by ([`engine`]).
    engine: String,
    /// The card was full and the processor was not.
    together: bool,
    /// A run in the second way is on, or fell.
    running: bool,
    /// One fell with this engine.
    fell: bool,
    /// The card waited for the processor in it, with this engine.
    slower: bool,
}

impl State {
    fn read(text: &str) -> State {
        let mut s = State::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let (k, v) = (k.trim(), v.trim());
            match k {
                "motor" => s.engine = v.to_owned(),
                "paralelo" => s.together = v == "1",
                "rodando" => s.running = v == "1",
                "caiu" => s.fell = v == "1",
                "mais_lento" => s.slower = v == "1",
                _ => {}
            }
        }
        s
    }

    fn text(&self) -> String {
        let n = u8::from;
        format!(
            "motor={}\r\nparalelo={}\r\nrodando={}\r\ncaiu={}\r\nmais_lento={}\r\n",
            self.engine,
            n(self.together),
            n(self.running),
            n(self.fell),
            n(self.slower)
        )
    }

    /// The state as a run of `engine` starts; `running` says its way.
    fn started(mut self, engine: &str) -> State {
        if self.engine != engine {
            self = State { engine: engine.to_owned(), together: self.together, ..State::default() };
        }
        self.fell |= self.running;
        self.running = self.together && !self.fell && !self.slower;
        self
    }

    /// The state with what a run measured: the card's and the processor's
    /// busy shares in percent.
    fn decide(&mut self, card: f64, processor: f64) {
        if card < CARD_WAITS {
            self.slower |= self.running;
            self.together = false;
        } else if card >= CARD_FULL && processor < PROCESSOR_FULL {
            self.together = true;
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("ROCKSTCHE_DATA_DIR")?).join(FILE))
}

/// Tells one build of the engine from another: its file's size and time.
fn engine() -> String {
    std::env::current_exe()
        .and_then(std::fs::metadata)
        .map(|m| {
            let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            format!("{}-{}", m.len(), at.map_or(0, |d| d.as_secs()))
        })
        .unwrap_or_default()
}

fn write(state: &State) -> bool {
    path().is_some_and(|p| {
        p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&p, state.text()).is_ok()
    })
}

/// Before the title runs, with nothing asked for: whether this run leaves the
/// title its own recording threads and asynchronous compute. Never without
/// the mark of such a run in the file.
pub fn at_start() -> bool {
    let Some(p) = path() else { return false };
    let state = State::read(&std::fs::read_to_string(&p).unwrap_or_default()).started(&engine());
    let mut together = state.running;
    if together && !crate::queues::may_compute() {
        together = false;
    }
    let state = State { running: together, ..state };
    let kept = write(&state);
    together &= kept;
    tracing::info!(
        fell = state.fell,
        slower = state.slower,
        kept,
        "balance: {}",
        if together {
            "the card was the limit and the processor had time to spare: the title's compute runs beside its graphics"
        } else {
            "more recording threads; the card and the processor are measured for the next start"
        }
    );
    TOGETHER.store(together, Ordering::Release);
    PICKED.store(kept, Ordering::Release);
    *lock() = Some(State { running: together, ..state });
    together
}

/// Whether [`at_start`] chose the title's compute beside its graphics.
pub(crate) fn together() -> bool {
    TOGETHER.load(Ordering::Acquire)
}

fn lock() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The title ends as it should: the run's mark goes.
pub fn ended() {
    if let Some(state) = lock().as_mut()
        && state.running
    {
        // (Nothing is decided after it, which would write the mark again.)
        PICKED.store(false, Ordering::Release);
        state.running = false;
        write(state);
    }
}

/// With each frame line: the frame rate and the draws of a frame.
pub(crate) fn frame_line(fps: f64, draws: f64) {
    let cap = 1.0 / crate::frame::clock_interval().as_secs_f64().max(1e-4);
    if draws < WORLD || fps >= 0.93 * cap {
        return;
    }
    LINES.fetch_add(1, Ordering::Relaxed);
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        let _ = std::thread::Builder::new().name("rockstche: balance".to_owned()).spawn(watch);
    });
}

/// Looks now and then, only while the world is drawn below the cap.
fn watch() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
    let (mut looks, mut seen, mut said) = (std::collections::VecDeque::new(), 0, 0u32);
    let mut blank = 0;
    loop {
        std::thread::sleep(BETWEEN);
        let lines = LINES.load(Ordering::Relaxed);
        if std::mem::replace(&mut seen, lines) == lines {
            continue;
        }
        let Some(look) = looked(std::process::id()) else {
            tracing::info!("balance: how busy the card is cannot be read here; nothing is chosen by it");
            return;
        };
        // A world drawn by a card at rest: the counter does not show this card's work, and
        // says nothing of who waits (seen on an RX 9070 XT, 0 % at every look).
        if look.0 < NOTHING {
            blank += 1;
            if blank == FIRST {
                tracing::info!("balance: the card's counter shows no work while the world is drawn; those looks are left out");
            }
            continue;
        }
        if looks.len() == KEPT {
            looks.pop_front();
        }
        looks.push_back(look);
        if looks.len() < FIRST {
            continue;
        }
        let n = looks.len() as f64;
        let card = looks.iter().map(|l: &(f64, f64)| l.0).sum::<f64>() / n;
        let processor = looks.iter().map(|l| l.1).sum::<f64>() / n;
        if said % 6 == 0 {
            tracing::info!("balance: the card {card:.0} % busy, the processor {processor:.0} % ({} looks)", looks.len());
        }
        said += 1;
        if let Some(state) = lock().as_mut()
            && PICKED.load(Ordering::Acquire)
        {
            let was = state.clone();
            state.decide(card, processor);
            if *state != was {
                write(state);
                tracing::info!(
                    "balance: at the next start {}",
                    if state.together && !state.fell && !state.slower {
                        "the title's compute runs beside its graphics"
                    } else {
                        "there are more recording threads"
                    }
                );
            }
        }
    }
}

/// One look, a second long: the busy share, in percent, of the card's
/// graphics engine process `pid` draws on (whoever uses it) and of the
/// processor.
fn looked(pid: u32) -> Option<(f64, f64)> {
    use windows_sys::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
        PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    let name = windows_sys::core::w!("\\GPU Engine(*)\\Utilization Percentage");
    let (mut query, mut counter) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: a query of our own, closed below on every way out; the array is
    // read inside the buffer its call filled, whose names lie in it too.
    unsafe {
        if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
            return None;
        }
        let shares = (|| {
            if PdhAddEnglishCounterW(query, name, 0, &mut counter) != 0 || PdhCollectQueryData(query) != 0 {
                return None;
            }
            let before = processor_times();
            std::thread::sleep(Duration::from_secs(1));
            if PdhCollectQueryData(query) != 0 {
                return None;
            }
            let processor = processor_share(before, processor_times())?;
            let (mut bytes, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, std::ptr::null_mut())
                != PDH_MORE_DATA
            {
                return None;
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) != 0 {
                return None;
            }
            let engines: Vec<(String, f64)> = std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus <= 1 && !i.szName.is_null())
                .map(|i| {
                    let len = (0..).take_while(|&n| *i.szName.add(n) != 0).count();
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len));
                    (name, i.FmtValue.Anonymous.doubleValue)
                })
                .collect();
            Some((card_share(&engines, pid)?, processor))
        })();
        PdhCloseQuery(query);
        shares
    }
}

/// The busy share of the graphics engine process `pid` uses most, every
/// process's part of it together, from the system's counters by
/// `pid_<n>_<engine>_engtype_3D`.
fn card_share(engines: &[(String, f64)], pid: u32) -> Option<f64> {
    let graphics = || {
        engines.iter().filter_map(|(name, v)| {
            let name = name.to_ascii_lowercase();
            let (who, engine) = name.strip_prefix("pid_")?.split_once('_')?;
            engine.ends_with("engtype_3d").then(|| (who.parse::<u32>().ok(), engine.to_owned(), *v))
        })
    };
    let (_, ours, _) = graphics().filter(|(who, ..)| *who == Some(pid)).max_by(|a, b| a.2.total_cmp(&b.2))?;
    Some(graphics().filter(|(_, engine, _)| *engine == ours).map(|(_, _, v)| v).sum::<f64>().min(100.0))
}

/// The processor's time so far, idle and all, every core's together.
fn processor_times() -> (u64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 3];
    let [idle, kernel, user] = &mut t;
    // SAFETY: three times of our own. (The kernel's holds the idle time.)
    unsafe { windows_sys::Win32::System::Threading::GetSystemTimes(idle, kernel, user) };
    let n = t.map(|t| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime));
    (n[0], n[1] + n[2])
}

fn processor_share(before: (u64, u64), after: (u64, u64)) -> Option<f64> {
    let (idle, all) = (after.0.checked_sub(before.0)?, after.1.checked_sub(before.1)?);
    (all > 0).then(|| 100.0 * (1.0 - idle as f64 / all as f64).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run of `engine`, which measured this and ended, or fell.
    fn run(kept: &mut String, engine: &str, look: Option<(f64, f64)>, falls: bool) -> bool {
        let mut s = State::read(kept).started(engine);
        let way = s.running;
        if let Some((card, processor)) = look {
            s.decide(card, processor);
        }
        s.running &= falls;
        *kept = s.text();
        way
    }

    #[test]
    fn a_full_card_gets_its_compute_at_the_next_start() {
        let mut kept = String::new();
        assert!(!run(&mut kept, "a", Some((98.0, 60.0)), false), "the first run measures");
        assert!(run(&mut kept, "a", Some((99.0, 70.0)), false));
        assert!(run(&mut kept, "a", None, false), "a run too short to measure changes nothing");
        assert!(run(&mut kept, "b", None, false), "nor does a new engine");
    }

    #[test]
    fn a_full_processor_keeps_the_threads() {
        for look in [(70.0, 60.0), (70.0, 95.0), (97.0, 95.0), (85.0, 60.0)] {
            let mut kept = String::new();
            run(&mut kept, "a", Some(look), false);
            assert!(!run(&mut kept, "a", None, false), "{look:?}");
        }
    }

    #[test]
    fn a_run_that_fell_is_not_tried_again_by_the_same_engine() {
        let mut kept = String::new();
        run(&mut kept, "a", Some((98.0, 60.0)), false);
        assert!(run(&mut kept, "a", None, true));
        for _ in 0..3 {
            assert!(!run(&mut kept, "a", Some((98.0, 60.0)), false));
        }
        assert!(run(&mut kept, "b", None, false), "another engine tries once");
        // A fall with the threads says nothing of the other way.
        let mut kept = String::new();
        run(&mut kept, "a", Some((98.0, 60.0)), true);
        assert!(run(&mut kept, "a", None, false));
    }

    #[test]
    fn a_card_that_waits_in_the_second_way_does_not_go_back_and_forth() {
        let mut kept = String::new();
        run(&mut kept, "a", Some((95.0, 60.0)), false);
        assert!(run(&mut kept, "a", Some((70.0, 60.0)), false));
        for _ in 0..3 {
            assert!(!run(&mut kept, "a", Some((95.0, 60.0)), false));
        }
    }

    #[test]
    fn the_engine_of_the_process_is_found_among_the_others() {
        let e = |n: &str, v| (n.to_owned(), v);
        let engines = [
            e("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 80.0),
            e("pid_10_luid_0x0_0x1_phys_0_eng_3_engtype_Compute 0", 99.0),
            e("pid_20_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 5.0),
            e("pid_20_luid_0x0_0x2_phys_0_eng_0_engtype_3D", 60.0),
            e("pid_10_luid_0x0_0x2_phys_0_eng_0_engtype_3D", 0.0),
        ];
        assert_eq!(card_share(&engines, 10), Some(85.0));
        assert_eq!(card_share(&engines, 1), None);
        assert_eq!(processor_share((10, 100), (30, 200)), Some(80.0));
        assert_eq!(processor_share((10, 100), (10, 100)), None);
    }

    #[test]
    #[ignore = "reads this PC's counters"]
    fn a_look_at_this_pc() {
        // Of a process that draws: this one does not.
        let pid = std::env::var("ROCKSTCHE_TEST_LOOK_PID").unwrap().trim().parse().unwrap();
        let look = looked(pid);
        eprintln!("{look:?}");
        assert!(look.is_some());
    }
}
