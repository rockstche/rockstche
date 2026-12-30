//! `play <game> [--preload-only]`: what the ROCKSTCHE launcher starts
//! (`ROCKSTCHE-motor.exe play "<game>"`, with `VICTORY_HOME` its profile
//! folder, `%LOCALAPPDATA%\ScarlettPC`).
//!
//! The launcher's choices are the `RTCHE_*` lines of the profile's
//! `scarlett-pc-settings.txt` (its Configurações tab writes them). Those F10
//! has too go into the engine's settings file, and only when the launcher's
//! value changed (`rockstche_hle::settings::given`), so F10 can change them
//! and keep the change; the rest become the arguments and the variables of
//! the `run` this stands for. A variable already set wins.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rockstche_hle::settings::given;

mod shaders;

/// The launcher's profile file (`KEY=value` lines).
const PROFILE: &str = "scarlett-pc-settings.txt";

/// The title's id: its saves' folder under the data folder.
const TITLE: &str = "7952987A";

/// The launcher's choices of the rest of F10's options:
/// `RTCHE_OPCAO_<option>=<value>`, the value as the settings file takes it
/// (`default` gives the option back to the engine).
const OPTION: &str = "RTCHE_OPCAO_";

/// Its choices that are variables of this engine, `RTCHE_VAR_<name>` for
/// `ROCKSTCHE_<name>`: these alone, their values as they are.
const VARIABLE: &str = "RTCHE_VAR_";
const VARIABLES: [&str; 19] = [
    "ROCKSTCHE_GAME_LANGUAGE",
    "ROCKSTCHE_NO_LETTERBOX",
    "ROCKSTCHE_VSYNC",
    "ROCKSTCHE_DISPLAY",
    "ROCKSTCHE_RESIZABLE_BAR",
    "ROCKSTCHE_ASYNC_COMPUTE",
    "ROCKSTCHE_SUBRENDER_WORKERS",
    "ROCKSTCHE_LAZY_PIPELINES",
    "ROCKSTCHE_HIDE_PIPELINE_BANNER",
    "ROCKSTCHE_KEPT_MIPS_MB",
    "ROCKSTCHE_MIP_BIAS",
    "ROCKSTCHE_DSTORAGE_CACHE_GB",
    "ROCKSTCHE_WEATHER_FIX",
    "ROCKSTCHE_DS_TRIGGERS",
    "ROCKSTCHE_DS_HAPTICS",
    "ROCKSTCHE_DS_TRIGGER_STRENGTH",
    "ROCKSTCHE_DS_LIGHTBAR",
    "ROCKSTCHE_DLSS_PRESET",
    "ROCKSTCHE_RR_PRESET",
];

/// Set in the environment once [`prepare`] is done: a title that starts
/// itself again passes it on, and the new process names a log of its own and
/// does not look at the shaders again.
const PLAYING: &str = "ROCKSTCHE_PLAYING";

/// If this is a `play` command, sets the environment for it and returns the
/// arguments of the command it stands for. Must run before logging starts:
/// it names the log.
pub(crate) fn args() -> Option<Result<Vec<String>>> {
    let args: Vec<String> = std::env::args().collect();
    (args.get(1).map(String::as_str) == Some("play")).then(|| prepare(&args))
}

/// The launcher's profile, as its lines.
struct Profile(String);

impl Profile {
    /// The last value of `key`, `None` when it is empty.
    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .lines()
            .filter_map(|l| l.trim().split_once('='))
            .filter(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim())
            .next_back()
            .filter(|v| !v.is_empty())
    }

    /// What the earlier engine's F10 changed of the launcher's choices
    /// (`RTCHE_JOGO_<variable>=<value>`), by the variable's name. The
    /// launcher takes them into its own lines when it opens.
    fn in_game(&self, variable: &str) -> Option<&str> {
        self.get(&format!("RTCHE_JOGO_{variable}"))
    }

    /// The lines whose key starts with `start`: the rest of the key and the
    /// value, those with one.
    fn starting<'a>(&'a self, start: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        self.0
            .lines()
            .filter_map(|l| l.trim().split_once('='))
            .filter_map(move |(k, v)| Some((k.trim().strip_prefix(start)?, v.trim())))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
    }
}

/// The output's size, the upscaler ("off": the title's own) and its mode, by
/// the launcher's "Resolução" and "Qualidade do upscaler". Up to 1.33.2 one
/// line, `old`, said both. By default 1440p, the upscaler as anti-aliasing
/// only.
fn scene(old: Option<&str>, size: Option<&str>, part: Option<&str>) -> (&'static str, &'static str) {
    let (size, part) = match old {
        Some("qualidade") => (None, Some("qualidade")),
        Some("equilibrio") => (None, Some("equilibrio")),
        Some("desempenho") => (None, Some("desempenho")),
        Some("1080nativo") => (Some("1920x1080"), Some("desligado")),
        Some("720p1080") => (Some("1920x1080"), Some("qualidade")),
        Some("uw1440") => (Some("3440x1440"), None),
        Some("uw1440qualidade") => (Some("3440x1440"), Some("qualidade")),
        Some("4kqualidade") => (Some("3840x2160"), Some("qualidade")),
        Some("4kdesempenho") => (Some("3840x2160"), Some("desempenho")),
        Some(_) => (None, None),
        None => (size, part),
    };
    // Any size the engine offers; the launcher lists the usual ones.
    let output = size
        .and_then(|s| {
            let def = rockstche_game::settings::SETTINGS.iter().find(|d| d.key == "resolution")?;
            def.choices.iter().find(|c| c.text.eq_ignore_ascii_case(s)).map(|c| c.text)
        })
        .unwrap_or("2560x1440");
    let mode = match part {
        Some("desligado") => "off",
        Some("ultraqualidade") => "ultra quality",
        Some("qualidade") => "quality",
        Some("equilibrio") => "balanced",
        Some("desempenho") => "performance",
        Some("ultradesempenho") => "ultra performance",
        _ => "native",
    };
    (output, mode)
}

/// The upscaler mode nearest to a part of the output (`0.667`).
fn mode_of(scale: &str) -> Option<&'static str> {
    let scale: f64 = scale.parse().ok()?;
    let def = rockstche_game::settings::SETTINGS.iter().find(|d| d.key == "upscaler_mode")?;
    def.choices.iter().find(|c| (c.value - scale).abs() < 0.01).map(|c| c.text)
}

/// The launcher's choices F10 has too: an option of the settings file and
/// its value. `nvidia`: the card is an RTX one.
fn choices(profile: &Profile, nvidia: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut set = |key: &str, value: &str| {
        out.retain(|(k, _)| k != key);
        out.push((key.to_owned(), value.to_owned()));
    };
    let (_, mode) = scene(profile.get("RTCHE_FSR"), profile.get("RTCHE_RESOLUCAO"), profile.get("RTCHE_QUALIDADE"));
    let generation = profile.get("RTCHE_FG").unwrap_or("0");
    // Frame generation takes its inputs from the upscaler's pass: with it
    // asked for and no upscaler, FSR or DLSS as anti-aliasing only.
    let off = mode == "off" && generation == "0";
    let upscaler = match profile.get("RTCHE_UPSCALER") {
        _ if off => "off",
        Some("dlss") => "dlss",
        Some("xess") => "xess",
        // ("chimas": a test's upscaler, put aside.)
        Some("fsr" | "fsr31" | "chimas") => "fsr",
        // Neither chosen: DLSS on an RTX card, else FSR (the engine's own rule).
        _ if nvidia => "dlss",
        _ => "fsr",
    };
    set("upscaler", upscaler);
    set("upscaler_mode", if mode == "off" { "native" } else { mode });

    // Who makes the generated frames, and how many: "fsr3", "xess4", "dlss2"...
    let count = match generation.chars().last() {
        Some('3') if !generation.starts_with("fsr") => "3x",
        Some('4') if !generation.starts_with("fsr") => "4x",
        _ => "2x",
    };
    let maker = ["fsr", "xess", "dlss", "chimas"].into_iter().find(|m| generation.starts_with(m));
    match maker {
        Some(maker) => {
            set("frame_generation", count);
            set("frame_generator", if maker == "chimas" { "chimasnet" } else { maker });
        }
        None => set("frame_generation", "off"),
    }
    let fps = profile.get("RTCHE_FPS").unwrap_or("60");
    set("frame_rate", if fps == "300" { "unlimited" } else { fps });
    set("display_mode", if profile.get("RTCHE_WINDOW") == Some("windowed") { "windowed" } else { "borderless" });

    // What the earlier engine's F10 said over the launcher.
    for (variable, key) in [
        ("ROCKSTCHE_UPSCALER", "upscaler"),
        ("ROCKSTCHE_FRAME_GENERATION", "frame_generation"),
        ("ROCKSTCHE_FRAME_GENERATOR", "frame_generator"),
        ("ROCKSTCHE_SHARPENING", "upscaler_sharpening"),
        ("ROCKSTCHE_FRAME_PACING", "frame_pacing"),
        ("ROCKSTCHE_ANTILAG2", "anti_lag"),
        ("ROCKSTCHE_FIRST_PERSON", "first_person"),
        ("ROCKSTCHE_DARK_EDGES", "dark_edges"),
    ] {
        if let Some(value) = profile.in_game(variable) {
            set(key, value);
        }
    }
    if let Some(mode) = profile.in_game("ROCKSTCHE_UPSCALER_SCALE").and_then(mode_of) {
        set("upscaler_mode", mode);
    }
    if let Some(whole) = profile.in_game("ROCKSTCHE_BORDERLESS") {
        set("display_mode", if whole == "on" { "borderless" } else { "windowed" });
    }
    if let Some(fps) = profile.in_game("ROCKSTCHE_FRAME_RATE") {
        set("frame_rate", if fps == "300" { "unlimited" } else { fps });
    }
    // Every other option the launcher's lists have.
    for (key, value) in profile.starting(OPTION) {
        set(key, value);
    }
    out
}

/// The variables of a run, by the launcher's choices that F10 has not.
/// `nvidia`: the card is an RTX one.
fn variables(profile: &Profile, folder: &Path, nvidia: bool) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut set = |k: &'static str, v: &str| {
        out.retain(|(name, _)| *name != k);
        out.push((k, v.to_owned()));
    };
    let size = profile.in_game("ROCKSTCHE_RESOLUTION").or_else(|| profile.get("RTCHE_RESOLUCAO"));
    set("ROCKSTCHE_RESOLUTION", scene(profile.get("RTCHE_FSR"), size, None).0);
    // The PlayStation 5 Pro profile: its detail over the Series X's.
    if profile.get("RTCHE_CONSOLE") == Some("ps5-pro") {
        set("ROCKSTCHE_CONSOLE_PROFILE", "ps5-pro");
    }
    // A pad alone: the keyboard and the mouse stay out of the game.
    if profile.in_game("ROCKSTCHE_MNK") == Some("off") {
        set("ROCKSTCHE_MNK", "0");
    }
    if matches!(profile.in_game("ROCKSTCHE_NO_TEARING"), Some("1" | "on")) {
        set("ROCKSTCHE_NO_TEARING", "1");
    }
    set("ROCKSTCHE_LOG", "info");
    set("NO_COLOR", "1");
    set("ROCKSTCHE_RT", "hardware");
    set("ROCKSTCHE_ULTRAWIDE", "0");
    set("ROCKSTCHE_LAZY_PIPELINES", "0");
    set("ROCKSTCHE_RAIN_FIX", "1");
    set("ROCKSTCHE_DS_TRIGGER_STRENGTH", "strong");
    // "Placa e processador em paralelo": five recording threads let the title
    // use the card's second queue, eight do not. Not chosen: the engine's own.
    match profile.get("RTCHE_PARALELO") {
        Some("1") => set("ROCKSTCHE_SUBRENDER_WORKERS", "5"),
        Some("0") => set("ROCKSTCHE_SUBRENDER_WORKERS", "8"),
        _ => {}
    }
    // FSR 3.1 in place of the newest the card takes.
    if profile.get("RTCHE_UPSCALER") == Some("fsr31") {
        set("ROCKSTCHE_FSR_VERSION", "3.1");
    }
    // "Som mais estável": decoded further ahead, on Windows' audio schedule.
    if profile.get("RTCHE_SOM") == Some("1") {
        set("ROCKSTCHE_AUDIO_BUFFER_MS", "150");
        set("ROCKSTCHE_AUDIO_MMCSS", "1");
    }
    for name in VARIABLES {
        let line = name.replacen("ROCKSTCHE_", VARIABLE, 1);
        if let Some(value) = profile.get(&line) {
            set(name, value);
        }
    }
    // The components that come beside the engine.
    let beside = |set: &mut dyn FnMut(&'static str, &str), variable, name: &str, file: &str| {
        let dir = folder.join(name);
        if dir.join(file).is_file() {
            set(variable, &dir.to_string_lossy());
        }
    };
    set("ROCKSTCHE_SHADER_REPLACE", &folder.join("shader-replace").to_string_lossy());
    beside(&mut set, "ROCKSTCHE_FSR_PATH", "fidelityfx-fsr4", "amd_fidelityfx_loader_dx12.dll");
    beside(&mut set, "ROCKSTCHE_DLSS_PATH", "dlss", "nvngx_dlss.dll");
    beside(&mut set, "ROCKSTCHE_XESS_PATH", "xess", "libxell.dll");
    beside(&mut set, "ROCKSTCHE_SDL_PATH", "sdl", "SDL3.dll");
    beside(&mut set, "ROCKSTCHE_STREAMLINE_DIR", "streamline", "sl.interposer.dll");
    // Two add-ons for the RTX cards DLSS's frame generation leaves out. Both
    // take the same calls of the driver over: never the two together.
    if nvidia {
        let unlocker = folder.join("mfg").join("MFGUnlocker.dll");
        let int8 = folder.join("dlss-int8");
        if profile.get("RTCHE_MFG") == Some("1") && unlocker.is_file() {
            set("ROCKSTCHE_MFG_UNLOCKER", &unlocker.to_string_lossy());
        } else if let Some(mode) = profile.get("RTCHE_DLSS_INT8").filter(|m| *m != "off" && int8.join("dlssg_sm86.dll").is_file()) {
            set("ROCKSTCHE_DLSS_INT8", mode);
            set("ROCKSTCHE_DLSS_INT8_DIR", &int8.to_string_lossy());
            if profile.get("RTCHE_FG").is_some_and(|fg| fg.starts_with("dlss")) {
                set("ROCKSTCHE_DLSS_INT8_FG", "1");
            }
        }
    }
    out
}

/// How far textures keep their detail while F10 leaves it at the default, by
/// the card's memory in MB: half as far again from 12 GB on, for the ground
/// and the buildings in the distance, which the console's distance leaves
/// soft on a screen seen from near. Below that the title's own.
fn texture_distance(vram_mb: Option<u64>) -> Option<&'static str> {
    vram_mb.is_some_and(|mb| mb >= 11264).then_some("1.5")
}

/// "Painel F3 ao abrir": how the panel opens at every start, where it was
/// left (`last`) otherwise. "1", its old line for on: as large as it was left.
fn panel_at_start(asked: Option<&str>, last: Option<&str>) -> Option<&'static str> {
    let size = match (asked?, last) {
        ("0", _) => "off",
        ("simples", _) => "simple",
        ("completo", _) => "full",
        ("1", None | Some("off")) => "full",
        _ => return None,
    };
    (last.unwrap_or("off") != size).then_some(size)
}

/// The rest of the run's command line after the game: the console, the
/// texture budget, and the title's own arguments after `--`.
fn run_arguments(profile: &Profile, title: Option<&[String]>) -> Vec<String> {
    let console = if profile.get("RTCHE_CONSOLE") == Some("series-s") { "series-s" } else { "series-x" };
    let mut out: Vec<String> = ["--execute", "--console", console].map(str::to_owned).to_vec();
    // "Memória de texturas" in MB; "jogo" or nothing: the title's own.
    if let Some(mb) = profile.get("RTCHE_TEXTURAS").filter(|v| v.parse::<u64>().is_ok_and(|mb| mb >= 1024)) {
        out.extend(["--stream-budget".to_owned(), mb.to_owned()]);
    }
    // "Limite de memória da placa" in MB, for the whole game.
    if let Some(mb) = profile.get("RTCHE_VRAM").filter(|v| v.parse::<u64>().is_ok_and(|mb| mb >= 1024)) {
        out.extend(["--card-budget".to_owned(), mb.to_owned()]);
    }
    out.push("--".to_owned());
    match title {
        Some(args) if !args.is_empty() => out.extend(args.iter().cloned()),
        _ => out.push("-skipToIIS".to_owned()),
    }
    out
}

/// Sets a variable unless it is set to something already.
fn set_default(name: &str, value: impl AsRef<std::ffi::OsStr>) {
    if std::env::var_os(name).is_none_or(|v| v.is_empty()) {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var(name, value) };
    }
}

fn prepare(args: &[String]) -> Result<Vec<String>> {
    let game = PathBuf::from(args.get(2).context("play: the game's executable is missing")?);
    let title = args.iter().position(|a| a == "--").map(|at| &args[at + 1..]);
    let preload_only = args[..args.len() - title.map_or(0, <[String]>::len)].iter().any(|a| a == "--preload-only");
    let home = home();
    let profile = Profile(std::fs::read_to_string(home.join(PROFILE)).unwrap_or_default());
    let folder = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();

    // The launcher's own language, until another is chosen in F10.
    rockstche_core::i18n::start_in("pt-BR");
    // The log beside the profile's others, one a run: also when the title
    // starts itself again, in a process that has this one's variables.
    let logs = home.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let log = logs.join(format!("rockstche-{stamp}.log"));
    if std::env::var_os(PLAYING).is_some() {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("ROCKSTCHE_LOG_FILE", &log) };
    }
    set_default("ROCKSTCHE_LOG_FILE", &log);
    set_default("ROCKSTCHE_GAME_DIR", game.parent().unwrap_or(Path::new("")));
    set_default("ROCKSTCHE_DATA_DIR", home.join("data"));
    set_default("ROCKSTCHE_MNK_BINDINGS", home.join("teclas.ini"));
    // This engine's own shader cache, also on a disk chosen in the launcher:
    // the earlier engine's files there are of another kind.
    let cache = std::env::var_os("ROCKSTCHE_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join("cache-rtche"), PathBuf::from);
    if !cache.ends_with("motor2") {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("ROCKSTCHE_CACHE_DIR", cache.join("motor2")) };
    }
    let nvidia = std::env::var("RTCHE_GPU_NVIDIA").as_deref() == Ok("1");
    for (name, value) in variables(&profile, &folder, nvidia) {
        set_default(name, value);
    }
    let vram = std::env::var("RTCHE_VRAM_MB").ok().and_then(|mb| mb.trim().parse().ok());
    if let Some(distance) = texture_distance(vram) {
        set_default("ROCKSTCHE_TEX_DISTANCE", distance);
    }

    let data = PathBuf::from(std::env::var_os("ROCKSTCHE_DATA_DIR").unwrap_or_default()).join(TITLE);
    let options = data.join(rockstche_hle::runtime::SETTINGS_FILE);
    // F10's choices in the earlier engine, once. Its "taa = 0" only made
    // edges jagged under an upscaler.
    let mut said = given::start_from(&options, &data.join("settings.ini"), &["taa"]).unwrap_or_default();
    let always: Vec<_> = panel_at_start(profile.get("RTCHE_PANEL"), given::value(&options, "perf_overlay").as_deref())
        .map(|size| ("perf_overlay".to_owned(), size.to_owned()))
        .into_iter()
        .collect();
    match given::give(&options, &data.join("launcher-escolhas.txt"), &choices(&profile, nvidia), &always) {
        Ok(changed) => said.extend(changed),
        Err(e) => said.push(format!("the launcher's choices not written: {e}")),
    }
    if !said.is_empty() {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var(GIVEN, said.join(", ")) };
    }
    // XeSS's frame generation presents through a swap chain of its own, made
    // at the start: asked for here, with F10's count.
    if given::value(&options, "frame_generator").as_deref() == Some("xess") {
        let count = given::value(&options, "frame_generation");
        if let Some(n @ ("2x" | "3x" | "4x")) = count.as_deref() {
            set_default("ROCKSTCHE_XESS_FG", &n[..1]);
        }
    }
    // The 70% save that comes with the package (`save-70`): only as the
    // profile "perfil70", to pick in the launcher's Perfis for a test. Never
    // over a save there is.
    let shipped = folder.join("save-70");
    let kept = data.join("perfis").join("perfil70");
    if shipped.is_dir() && !kept.exists() {
        let _ = copy_dir(&shipped, &kept.join("saves"));
    }
    let _ = std::env::set_current_dir(&folder);

    let console = if profile.get("RTCHE_CONSOLE") == Some("series-s") { "series-s" } else { "series-x" };
    let again = std::env::var_os(PLAYING).is_some();
    if preload_only || !again {
        let ready = shaders::prepare(preload_only, game.parent().unwrap_or(Path::new("")), console, &options, &logs, stamp);
        if preload_only {
            std::process::exit(i32::from(!ready));
        }
    }
    // From here on a process this one starts is the title's own, started again.
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var(PLAYING, "1") };

    let me = args.first().cloned().unwrap_or_else(|| "rockstche".to_owned());
    let mut out = vec![me, "run".to_owned(), game.to_string_lossy().into_owned()];
    out.extend(run_arguments(&profile, title));
    Ok(out)
}

/// What the launcher's choices changed in the settings file, for the log
/// (set by [`prepare`], which runs before the log opens).
pub(crate) const GIVEN: &str = "ROCKSTCHE_GIVEN";

/// The launcher's profile folder.
pub(crate) fn home() -> PathBuf {
    std::env::var_os("VICTORY_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ScarlettPC"))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Leaves the console window Windows made for this process when the
/// launcher started it (nothing else shares it). What is printed goes on to
/// the end of the log's file.
///
/// The standard handles that named the console are closed with it, and the
/// next file or thread opened may get the same number: a print went to that,
/// was refused and ended the game at its start, now and then. So they name
/// the log's file, or nothing, before the console goes.
pub(crate) fn hide_console() {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{
        FreeConsole, GetConsoleMode, GetConsoleProcessList, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE, SetStdHandle,
    };
    let mut ids = [0u32; 4];
    // SAFETY: a buffer of that many ids.
    let sharing = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
    if sharing != 1 {
        return;
    }
    let log = std::env::var_os("ROCKSTCHE_LOG_FILE");
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        let mut mode = 0;
        // SAFETY: a query of this process's own handle. (One sent to a file
        // or a pipe is not the console's, and stays.)
        if unsafe { GetConsoleMode(GetStdHandle(which), &mut mode) } == 0 {
            continue;
        }
        let end_of_log = log
            .as_ref()
            .filter(|_| which != STD_INPUT_HANDLE)
            .and_then(|path| std::fs::File::options().append(true).open(path).ok());
        let nowhere = || std::fs::File::options().read(true).write(true).open("NUL").ok();
        let handle = end_of_log.or_else(nowhere).map_or(std::ptr::null_mut(), IntoRawHandle::into_raw_handle);
        // SAFETY: a handle of our own, left open for as long as the process runs.
        unsafe { SetStdHandle(which, handle) };
    }
    // SAFETY: no standard handle names the console any more.
    unsafe { FreeConsole() };
}

/// Says on the screen what ended a run the launcher started: nothing of the
/// engine is seen by then.
pub(crate) fn fatal_message(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (body, title) = (wide(text), wide("ROCKSTCHE"));
    // SAFETY: both strings end in a zero and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}

/// The Agility SDK's runtime (`D3D12\` beside this program, `agility`):
/// without it the title's own root signatures fail far from the cause. Said
/// plainly before anything starts.
pub(crate) fn require_agility() -> Result<()> {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("D3D12")))
        .unwrap_or_default();
    if folder.join("D3D12Core.dll").is_file() {
        return Ok(());
    }
    fatal_message(&format!(
        "Falta a pasta D3D12 (DirectX 12 da Microsoft que vem no pacote):\n{}\\D3D12Core.dll\n\n\
         Sem ela o jogo não abre.\n\n\
         No launcher: Configurações → Jogo e cache → Verificar e corrigir (baixa o que falta). \
         Ou extraia de novo o zip completo do ROCKSTCHE, por cima desta pasta, \
         e confira se o antivírus não apagou a pasta D3D12.",
        folder.display()
    ));
    anyhow::bail!("the D3D12 folder (Agility SDK) is missing: {}", folder.display())
}

/// The message for an error that ended a run the launcher started.
pub(crate) fn say_error(error: &anyhow::Error) {
    fatal_message(&format!(
        "O jogo não pôde abrir:\n\n{error:#}\n\n\
         Os logs para análise ficam nesta pasta:\n{}\n\
         (o mais recente é o rockstche-....log mais novo; no launcher, \
         o botão Logs de erros abre essa pasta).\n\n\
         Se continuar sem abrir pelo launcher, abra o ABRIR-SEM-LAUNCHER.cmd \
         que está na pasta do ROCKSTCHE: ele abre o motor direto.",
        home().join("logs").display()
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(text: &str, nvidia: bool) -> std::collections::BTreeMap<String, String> {
        choices(&Profile(text.to_owned()), nvidia).into_iter().collect()
    }

    /// Every option and value given is one the settings file takes.
    #[test]
    fn the_launcher_s_choices_are_values_of_the_options() {
        let parts = ["nativo", "qualidade", "equilibrio", "desempenho", "desligado", "ultraqualidade", "ultradesempenho"];
        let makers = ["0", "fsr3", "fsr4", "xess2", "xess3", "xess4", "dlss", "dlss2", "dlss3", "dlss4", "chimas", "chimas3"];
        for (part, maker, fps) in parts
            .iter()
            .flat_map(|p| makers.iter().map(move |m| (p, m)))
            .flat_map(|(p, m)| ["30", "40", "50", "60", "120", "300"].map(|f| (*p, *m, f)))
        {
            let text = format!("RTCHE_QUALIDADE={part}\nRTCHE_FG={maker}\nRTCHE_FPS={fps}\nRTCHE_WINDOW=windowed");
            for (key, value) in chosen(&text, false) {
                let def = rockstche_game::settings::SETTINGS.iter().find(|d| d.key == key).unwrap_or_else(|| panic!("{key}"));
                assert!(def.choice_index(&value).is_some(), "{key}={value} for {text}");
            }
        }
    }

    #[test]
    fn each_line_of_the_launcher_says_what_it_did() {
        let of = |text: &str, key: &str| chosen(text, false).get(key).cloned();
        assert_eq!(of("", "upscaler").as_deref(), Some("fsr"));
        assert_eq!(chosen("", true)["upscaler"], "dlss");
        assert_eq!(of("RTCHE_UPSCALER=fsr\nRTCHE_QUALIDADE=desempenho", "upscaler_mode").as_deref(), Some("performance"));
        assert_eq!(of("RTCHE_QUALIDADE=desligado", "upscaler").as_deref(), Some("off"));
        // Generated frames need an upscaler's pass, as anti-aliasing only.
        let both = chosen("RTCHE_QUALIDADE=desligado\nRTCHE_FG=xess3", false);
        assert_eq!((&*both["upscaler"], &*both["upscaler_mode"]), ("fsr", "native"));
        assert_eq!((&*both["frame_generation"], &*both["frame_generator"]), ("3x", "xess"));
        // "fsr3" and "fsr4" are FSR's versions, not how many frames.
        for one in ["fsr3", "fsr4"] {
            let fsr = chosen(&format!("RTCHE_FG={one}"), false);
            assert_eq!((&*fsr["frame_generation"], &*fsr["frame_generator"]), ("2x", "fsr"));
        }
        assert_eq!(of("RTCHE_FPS=300", "frame_rate").as_deref(), Some("unlimited"));
        // What the earlier engine's F10 had over the launcher's line.
        let over = "RTCHE_QUALIDADE=nativo\nRTCHE_JOGO_ROCKSTCHE_UPSCALER_SCALE=0.667\nRTCHE_JOGO_ROCKSTCHE_ANTILAG2=on";
        assert_eq!(of(over, "upscaler_mode").as_deref(), Some("quality"));
        assert_eq!(of(over, "anti_lag").as_deref(), Some("on"));
    }

    #[test]
    fn the_size_the_console_and_the_budget_go_by_the_command() {
        let profile = Profile("RTCHE_RESOLUCAO=3440x1440\nRTCHE_CONSOLE=series-s\nRTCHE_TEXTURAS=2500\n".into());
        let env = variables(&profile, Path::new("."), false);
        assert!(env.contains(&("ROCKSTCHE_RESOLUTION", "3440x1440".to_owned())));
        assert_eq!(run_arguments(&profile, None).join(" "), "--execute --console series-s --stream-budget 2500 -- -skipToIIS");
        let again = ["-a".to_owned(), "b".to_owned()];
        assert_eq!(run_arguments(&Profile(String::new()), Some(&again)).join(" "), "--execute --console series-x -- -a b");
        let pro = variables(&Profile("RTCHE_CONSOLE=ps5-pro".into()), Path::new("."), false);
        assert!(pro.contains(&("ROCKSTCHE_CONSOLE_PROFILE", "ps5-pro".to_owned())));
        assert!(pro.contains(&("ROCKSTCHE_RESOLUTION", "2560x1440".to_owned())));
        // Up to 1.33.2 one line said both the size and the mode.
        assert_eq!(scene(Some("4kdesempenho"), None, None), ("3840x2160", "performance"));
        assert_eq!(scene(Some("1080nativo"), None, None), ("1920x1080", "off"));
    }

    #[test]
    fn the_launcher_s_other_options_and_variables_go_through_by_name() {
        let text = "RTCHE_OPCAO_texture_sharpness=soft\r\nRTCHE_OPCAO_neural_rendering=on\r\nRTCHE_OPCAO_vignette=default\r\n\
                    RTCHE_OPCAO_draw_scale=\r\nRTCHE_OPCAO_upscaler_mode=ultra quality";
        assert_eq!(chosen(text, false)["texture_sharpness"], "soft");
        assert_eq!(chosen(text, false)["neural_rendering"], "on");
        assert_eq!(chosen(text, false)["vignette"], "default");
        assert_eq!(chosen(text, false)["upscaler_mode"], "ultra quality");
        assert!(!chosen(text, false).contains_key("draw_scale"));

        let of = |text: &str, nvidia: bool, name: &str| {
            let env = variables(&Profile(text.to_owned()), Path::new("."), nvidia);
            assert!(env.iter().filter(|(k, _)| *k == name).count() <= 1, "{name} twice for {text}");
            env.into_iter().find(|(k, _)| *k == name).map(|(_, v)| v)
        };
        assert_eq!(of("RTCHE_VAR_GAME_LANGUAGE=pt-BR", false, "ROCKSTCHE_GAME_LANGUAGE").as_deref(), Some("pt-BR"));
        assert_eq!(of("RTCHE_VAR_LOG=trace", false, "ROCKSTCHE_LOG").as_deref(), Some("info"));
        assert_eq!(of("RTCHE_UPSCALER=fsr31", false, "ROCKSTCHE_FSR_VERSION").as_deref(), Some("3.1"));
        assert_eq!(of("RTCHE_UPSCALER=fsr", false, "ROCKSTCHE_FSR_VERSION"), None);
        assert_eq!(of("RTCHE_PARALELO=1", false, "ROCKSTCHE_SUBRENDER_WORKERS").as_deref(), Some("5"));
        assert_eq!(of("RTCHE_PARALELO=1\nRTCHE_VAR_SUBRENDER_WORKERS=7", false, "ROCKSTCHE_SUBRENDER_WORKERS").as_deref(), Some("7"));
        assert_eq!(of("", false, "ROCKSTCHE_SUBRENDER_WORKERS"), None);
        // An add-on that is not there, or on another maker's card, is not asked for.
        assert_eq!(of("RTCHE_MFG=1\nRTCHE_DLSS_INT8=m-perf\nRTCHE_FG=dlss", true, "ROCKSTCHE_MFG_UNLOCKER"), None);
        assert_eq!(of("RTCHE_DLSS_INT8=m-perf\nRTCHE_FG=dlss", true, "ROCKSTCHE_DLSS_INT8"), None);
        let vram = Profile("RTCHE_VRAM=7000".into());
        assert!(run_arguments(&vram, None).join(" ").contains("--card-budget 7000 -- "));
    }

    #[test]
    fn the_panel_opens_as_the_launcher_says() {
        assert_eq!(panel_at_start(None, Some("full")), None);
        assert_eq!(panel_at_start(Some("0"), Some("simple")), Some("off"));
        assert_eq!(panel_at_start(Some("0"), None), None);
        assert_eq!(panel_at_start(Some("simples"), Some("full")), Some("simple"));
        assert_eq!(panel_at_start(Some("completo"), Some("full")), None);
        assert_eq!(panel_at_start(Some("1"), None), Some("full"));
        assert_eq!(panel_at_start(Some("1"), Some("simple")), None);
    }

    #[test]
    fn far_textures_stay_sharp_where_the_card_has_the_memory() {
        assert_eq!(texture_distance(None), None);
        assert_eq!(texture_distance(Some(8176)), None);
        let far = texture_distance(Some(16368)).unwrap();
        let def = rockstche_game::settings::SETTINGS.iter().find(|d| d.key == "tex_lod_scale_global").unwrap();
        assert!(def.choice_index(far).is_some());
    }

    /// Of the RTX add-ons, one at a time.
    #[test]
    fn the_rtx_add_ons_never_come_together() {
        let dir = std::env::temp_dir().join(format!("rockstche-play-rtx-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("mfg")).unwrap();
        std::fs::create_dir_all(dir.join("dlss-int8")).unwrap();
        std::fs::write(dir.join("mfg").join("MFGUnlocker.dll"), b"x").unwrap();
        std::fs::write(dir.join("dlss-int8").join("dlssg_sm86.dll"), b"x").unwrap();
        let names = |text: &str, nvidia: bool| -> Vec<&'static str> {
            let env = variables(&Profile(text.to_owned()), &dir, nvidia);
            env.iter().map(|(k, _)| *k).filter(|k| k.contains("MFG") || k.contains("INT8")).collect()
        };
        assert_eq!(names("RTCHE_MFG=1\nRTCHE_DLSS_INT8=m-perf", true), ["ROCKSTCHE_MFG_UNLOCKER"]);
        assert_eq!(names("RTCHE_DLSS_INT8=m-perf", true), ["ROCKSTCHE_DLSS_INT8", "ROCKSTCHE_DLSS_INT8_DIR"]);
        assert_eq!(names("RTCHE_DLSS_INT8=m-perf\nRTCHE_FG=dlss", true).len(), 3);
        assert!(names("RTCHE_DLSS_INT8=off", true).is_empty());
        assert!(names("RTCHE_MFG=1\nRTCHE_DLSS_INT8=m-perf", false).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
