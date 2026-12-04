//! `play <game> [launcher options]`: what the ROCKSTCHE launcher starts
//! (`ROCKSTCHE.exe play "<game>" --series-s --dlss off ... [--set K=V]
//! [--preload-only]`). The settings are the ones the 1440p test proved on
//! this PC (Series X, textures uncapped, 1440p output with the scene at
//! 1920x1080 through FSR 4, FSR 3 frame generation, 30 fps lock): each one
//! is set only when the environment does not already have it. The profile
//! folder is `VICTORY_HOME` (the launcher's `%LOCALAPPDATA%\ScarlettPC`).
//! The launcher's own options are for the old engine and are left out.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// The proven settings (the R1440 test's environment). Pipeline workers are
/// left to the engine: two thirds of any processor's threads (2 to 16), below
/// the title's own threads, so the shaders load fast on every PC.
const SETTINGS: &[(&str, &str)] = &[
    ("MIMALLOC_ARENA_EAGER_COMMIT", "0"),
    ("MIMALLOC_PURGE_DELAY", "0"),
    ("VICTORY_ALLOW_TEARING", "1"),
    ("VICTORY_AMBIENT", "0.75"),
    ("VICTORY_AMBIENT_AIR", "1.5"),
    ("VICTORY_AMBIENT_REFLECT", "1"),
    ("VICTORY_BURY_LAG", "4"),
    ("VICTORY_CARD_AWAKE", "1"),
    ("VICTORY_CARD_BUFFERS_MB", "512"),
    ("VICTORY_CARD_BUFFERS_MIN_MB", "1"),
    ("VICTORY_CARD_REHASH_RUNS", "1"),
    ("VICTORY_CARD_STEPS", "2"),
    ("VICTORY_CARD_WINDOW_IDLE_MS", "30000"),
    ("VICTORY_CARD_WINDOWS_MB", "2560"),
    ("VICTORY_CLOSED_PLAN", "1"),
    ("VICTORY_COMPUTE_LATE_WAIT_MS", "400"),
    ("VICTORY_COMPUTE_WAIT_MS", "5000"),
    ("VICTORY_DISPLAY_MODE", "2560x1440"),
    ("VICTORY_FETCH_CHECK", "1"),
    ("VICTORY_FIDELITYFX_FRAMEGEN", "1"),
    ("VICTORY_FILE_CACHE", "1"),
    ("VICTORY_FILE_PHYSICAL", "0"),
    ("VICTORY_FILL_TITLE", "2"),
    ("VICTORY_FRAME_INTERVAL_MS", "33.333"),
    ("VICTORY_FRAMEGEN_AHEAD", "1"),
    ("VICTORY_FRAMEGEN_HUDLESS", "1"),
    ("VICTORY_FSR_1440_SCALE", "0.75"),
    ("VICTORY_FSR_4K", "performance"),
    ("VICTORY_FSR_PC", "1"),
    ("VICTORY_HELPER_PRIORITY", "0"),
    ("VICTORY_HOLES_ONCE", "30"),
    ("VICTORY_INDIRECT_BATCH", "1"),
    ("VICTORY_INDIRECT_WINDOW", "0"),
    ("VICTORY_JOIN_BARRIERS", "1"),
    ("VICTORY_JOIN_COPIES", "1"),
    ("VICTORY_JOIN_PARTS", "12"),
    ("VICTORY_KBM_PC", "1"),
    ("VICTORY_KEEP_FREED", "0"),
    ("VICTORY_KEEP_SHOWN", "2"),
    ("VICTORY_LAND_SKIP", "1"),
    ("VICTORY_LAND_THREADS", "2"),
    ("VICTORY_LATE_WAIT_LISTS", "128"),
    ("VICTORY_LIBRARY", "1"),
    ("VICTORY_LIBRARY_SAVE_S", "60"),
    ("VICTORY_LIBRARY_STORE_LATER", "1"),
    ("VICTORY_LIST_IDLE_MOST", "128"),
    ("VICTORY_LIST_IDLE_TRIM_S", "30"),
    ("VICTORY_LOG", "info"),
    ("VICTORY_MAP_THREADS", "1"),
    ("VICTORY_MEMORY_MAP", "0"),
    ("VICTORY_NATIVE_1440P", "1"),
    ("VICTORY_PANEL", "1"),
    ("VICTORY_PIPELINE_BOOK", "1"),
    ("VICTORY_PLACED_ORDER", "1"),
    ("VICTORY_PORT_ALL", "1"),
    ("VICTORY_PORT_CBV", "1"),
    ("VICTORY_PORT_CONSTANTS", "1"),
    ("VICTORY_PORT_DESCRIPTORS", "1"),
    ("VICTORY_PORT_GUARD", "1"),
    ("VICTORY_PORT_JOURNAL", "1"),
    ("VICTORY_READ_KEEP_MB", "8"),
    ("VICTORY_RELAY", "2"),
    ("VICTORY_RELAY_COPY", "1"),
    ("VICTORY_RESIDENCY", "1"),
    ("VICTORY_SCALAR_SPLITS", "0"),
    ("VICTORY_SCRATCH_SPARE_MB", "128"),
    ("VICTORY_SEGMENT_TIGHT", "92"),
    ("VICTORY_SEND_BAR", "0"),
    ("VICTORY_SEND_SPARE_MB", "128"),
    ("VICTORY_SHOW_AFTER", "1"),
    ("VICTORY_SKIP_INTRO", "0"),
    ("VICTORY_SKIP_PIPELINES", "240cb516c1af0bc3"),
    ("VICTORY_SNAPSHOT_POOL", "24"),
    ("VICTORY_STAGING_BAR", "0"),
    ("VICTORY_STAGING_IDLE_MS", "1000"),
    ("VICTORY_STAGING_MAX_MB", "96"),
    ("VICTORY_SUBMIT_FRAMES", "1"),
    ("VICTORY_SWEEP_ASYNC", "1"),
    ("VICTORY_TEXTURE_AWAY_MS", "10000"),
    ("VICTORY_TEXTURE_LOOK_MS", "350"),
    ("VICTORY_TEXTURE_MAX", "0"),
    ("VICTORY_TEXTURE_NO_WAIT", "1"),
    ("VICTORY_THIN", "1"),
    ("VICTORY_THIN_THREADS", "4"),
    ("VICTORY_UP_QUEUE", "1"),
    ("VICTORY_UPLOAD_AHEAD", "1"),
    ("VICTORY_VIEW_HEAP_BITS", "22"),
    ("VICTORY_VSYNC", "0"),
    ("VICTORY_WAIT_RESIDENT", "textures"),
    ("VICTORY_WC_KEEP_STORES", "1"),
    ("VICTORY_WC_NO_BACK", "1"),
    ("VICTORY_WIDE_BACK", "1"),
    ("VICTORY_WIDE_SPIN", "100"),
    ("VICTORY_WINDOW_IDLE_MS", "2000"),
    ("VICTORY_WINDOW_KB", "512"),
    ("VICTORY_WINDOW_MODE", "borderless"),
    ("VICTORY_WINDOWS_BAR_MB", "1024"),
];

/// What `play` was asked: the title and whether only to translate its shaders.
pub(crate) struct Play {
    pub(crate) game: PathBuf,
    pub(crate) preload_only: bool,
}

/// Reads `play`'s arguments (after `play`), sets the environment and the
/// profile's folders. Must run before logging starts (it names the log file).
pub(crate) fn prepare(args: &[String]) -> Result<Play> {
    let game = PathBuf::from(args.first().context("play: the game's executable is missing")?);
    let preload_only = args.iter().any(|a| a == "--preload-only");
    let set = |k: &str, v: &str| {
        if std::env::var_os(k).is_none() {
            // SAFETY: nothing else runs yet.
            unsafe { std::env::set_var(k, v) };
        }
    };
    let home = std::env::var_os("VICTORY_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ScarlettPC")
    });
    // The player's choices (launcher settings and F1 in the game) come first.
    for (k, v) in choices(&home.join(PROFILE)) {
        if matches!(k, "VICTORY_FIDELITYFX_FRAMEGEN" | "VICTORY_PLAY_DISPLAY_FPS") {
            // An explicit menu choice takes precedence over an inherited setting.
            unsafe { std::env::set_var(k, &v) };
        } else {
            set(k, &v);
        }
    }
    // The work threads follow the processor (before the fixed settings, which
    // then only fill what is left; a value already in the environment wins).
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    for (k, v) in threads_for(threads) {
        set(k, &v);
    }
    for (k, v) in SETTINGS {
        set(k, v);
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let logs = home.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    let stamp = chrono_stamp();
    let game_dir = game.parent().map(Path::to_path_buf).unwrap_or_default();
    for (k, v) in [
        ("VICTORY_GAME_DIR", game_dir),
        ("VICTORY_CACHE_DIR", home.join("cache-rockstche")),
        ("VICTORY_DATA_DIR", home.join("data")),
        ("VICTORY_FIDELITYFX_DIR", exe_dir.join("fidelityfx-fsr4")),
        ("VICTORY_LOG_FILE", logs.join(format!("rockstche-{stamp}.log"))),
    ] {
        set(k, &v.to_string_lossy());
    }
    Ok(Play { game, preload_only })
}

/// How many of the engine's work threads a processor with `threads` logical
/// processors gets, so the game uses most of any CPU: half of them translate
/// draw lists, a quarter lands, the submission is cut in as many parts as
/// there are threads. With 12 or more, the helpers run at raised priority and
/// two frames may be in flight. On 16 threads this is what the 04/12 test kept
/// (8 / 4 / 16 / raised / 2: the game ran worse without it).
fn threads_for(threads: usize) -> [(&'static str, String); 5] {
    let many = threads >= 12;
    [
        ("VICTORY_THIN_THREADS", (threads / 2).clamp(2, 16).to_string()),
        ("VICTORY_LAND_THREADS", (threads / 4).clamp(1, 8).to_string()),
        ("VICTORY_JOIN_PARTS", threads.clamp(12, 32).to_string()),
        ("VICTORY_HELPER_PRIORITY", if many { "1" } else { "0" }.to_owned()),
        ("VICTORY_SUBMIT_FRAMES", if many { "2" } else { "1" }.to_owned()),
    ]
}

#[cfg(test)]
mod tests {
    use super::threads_for;

    fn values(threads: usize) -> Vec<String> {
        threads_for(threads).into_iter().map(|(_, v)| v).collect()
    }

    #[test]
    fn work_threads_follow_the_processor() {
        // The 16-thread values the 04/12 test kept.
        assert_eq!(values(16), ["8", "4", "16", "1", "2"]);
        assert_eq!(values(12), ["6", "3", "12", "1", "2"]);
        assert_eq!(values(8), ["4", "2", "12", "0", "1"]);
        assert_eq!(values(4), ["2", "1", "12", "0", "1"]);
        assert_eq!(values(32), ["16", "8", "32", "1", "2"]);
        assert_eq!(values(64), ["16", "8", "32", "1", "2"]);
    }
}

/// The profile file the launcher and the F1 menu write (`KEY=value` lines).
pub(crate) const PROFILE: &str = "scarlett-pc-settings.txt";

/// The engine settings the profile's `RTCHE_*` choices stand for.
fn choices(profile: &Path) -> Vec<(&'static str, String)> {
    let text = std::fs::read_to_string(profile).unwrap_or_default();
    let get = |key: &str| {
        text.lines()
            .filter_map(|l| l.trim().split_once('='))
            .filter(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_owned())
            .next_back()
            .filter(|v| !v.is_empty())
    };
    let mut out = Vec::new();
    // FSR 4 scene share of the 1440p output, with the matching FidelityFX mode.
    let render_mode = get("RTCHE_FSR");
    match render_mode.as_deref() {
        Some("nativo") => out.extend([("VICTORY_FSR_1440_SCALE", "1.0".to_owned()), ("VICTORY_FSR_4K", "quality".to_owned())]),
        Some("equilibrio") => out.extend([("VICTORY_FSR_1440_SCALE", "0.6667".to_owned()), ("VICTORY_FSR_4K", "balanced".to_owned())]),
        Some("desempenho") => out.extend([("VICTORY_FSR_1440_SCALE", "0.5".to_owned()), ("VICTORY_FSR_4K", "performance".to_owned())]),
        _ => {}
    }
    // 1080p output: native, or a 1280x720 scene the PC FSR scales up to it.
    let output_1080 = matches!(render_mode.as_deref(), Some("1080nativo" | "720p1080"));
    if output_1080 {
        out.push(("VICTORY_NATIVE_1080P", "1".to_owned()));
    }
    if render_mode.as_deref() == Some("720p1080") {
        out.push(("VICTORY_NATIVE_1080P_SCALE", "0.6667".to_owned()));
    }
    let framegen = match get("RTCHE_FG").as_deref() {
        Some("0") => Some("0"),
        Some("fsr3") => Some("1"),
        Some("fsr4") => Some("4"),
        _ if output_1080 => Some("0"),
        _ => None,
    };
    if let Some(mode) = framegen {
        out.push(("VICTORY_FIDELITYFX_FRAMEGEN", mode.to_owned()));
    }
    if let Some(fps) = get("RTCHE_FPS").filter(|fps| matches!(fps.as_str(), "30" | "40" | "50" | "60")) {
        out.push(("VICTORY_PLAY_DISPLAY_FPS", fps));
    }
    if get("RTCHE_PANEL").as_deref() == Some("0") {
        out.push(("VICTORY_PANEL_HIDDEN", "1".to_owned()));
    }
    if let Some(sens) = get("RTCHE_MOUSE").filter(|v| v.parse::<f32>().is_ok_and(|s| s > 0.0)) {
        out.push(("VICTORY_MOUSE_SENS", sens));
    }
    if get("RTCHE_INVERT").as_deref() == Some("1") {
        out.push(("VICTORY_MOUSE_INVERT_Y", "1".to_owned()));
    }
    if get("RTCHE_WINDOW").as_deref() == Some("windowed") {
        out.push(("VICTORY_WINDOW_MODE", "windowed".to_owned()));
    }
    out
}

/// `yyyymmdd-hhmmss-pid` from the system clock (UTC), for the log's name.
fn chrono_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let (h, m, s) = (secs % 86_400 / 3600, secs % 3600 / 60, secs % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}-{}", std::process::id())
}
