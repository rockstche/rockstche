//! One tracing setup for every binary.
//!
//! Filter with `ROCKSTCHE_LOG` (falls back to `RUST_LOG`), e.g.
//! `ROCKSTCHE_LOG=rockstche_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `ROCKSTCHE_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `ROCKSTCHE_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `rockstche`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,rockstche=debug"
} else {
    "info"
};

pub fn init() {
    let filter = std::env::var("ROCKSTCHE_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    // `ROCKSTCHE_LOG_FILE`: the lines go to that file (made anew), not to
    // stderr; the ROCKSTCHE launcher's runs have no console to read.
    let file = std::env::var_os("ROCKSTCHE_LOG_FILE")
        .filter(|p| !p.is_empty())
        .and_then(|p| std::fs::File::create(p).ok());
    let (to_file, to_stderr) = match file {
        Some(f) => (
            Some(
                tracing_subscriber::fmt::layer()
                    .with_target(true)
                    .with_ansi(false)
                    .with_writer(std::sync::Mutex::new(f)),
            ),
            None,
        ),
        None => (None, Some(tracing_subscriber::fmt::layer().with_target(true).with_writer(std::io::stderr))),
    };
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(to_file)
        .with(to_stderr)
        .try_init();
}
