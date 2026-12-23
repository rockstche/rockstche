//! `play <game> [--preload-only]`: what the ROCKSTCHE launcher starts
//! (`ROCKSTCHE-motor.exe play "<game>"`, with `VICTORY_HOME` its profile
//! folder, `%LOCALAPPDATA%\ScarlettPC`).
//!
//! The launcher's choices are the `RTCHE_*` lines of the profile's
//! `scarlett-pc-settings.txt` (its Configurações tab writes them); here they
//! become this engine's own settings (`ROCKSTCHE_*`, the F10 menu's options)
//! and the arguments of the `run` they stand for. A value already in the
//! environment wins.
//!
//! Kept from the ROCKSTCHE engine: the picture fills a wider screen (the
//! stretch), every logical core works, textures are never made coarser, the
//! menus in Portuguese, the log beside the profile's other logs.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// The ROCKSTCHE profile file (`KEY=value` lines).
const PROFILE: &str = "scarlett-pc-settings.txt";

/// The title's id: its saves' folder under the data folder.
const TITLE: &str = "7952987A";

/// If this is a `play` command, sets the environment for it and returns the
/// arguments of the `run` it stands for. Must run before logging starts: it
/// names the log.
pub(crate) fn args() -> Option<Result<Vec<String>>> {
    let args: Vec<String> = std::env::args().collect();
    (args.get(1).map(String::as_str) == Some("play")).then(|| prepare(&args))
}

/// The PC's RAM in GiB (what Windows can use, so a little under the sticks').
fn total_ram_gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in, its size said.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullTotalPhys >> 30)
    }
}

/// The output's size, the upscaler (FSR, or "off": the title's own) and the scene's part of
/// the output, by the launcher's "Resolução" and "Qualidade do upscaler". A profile of the
/// launcher up to 1.33.2 has both in one line, `old` (the launcher makes the two of it when
/// it opens). By default 1440p, FSR as anti-aliasing only.
fn scene(old: Option<&str>, size: Option<&str>, part: Option<&str>) -> (&'static str, &'static str, &'static str) {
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
    let output = match size {
        Some("1920x1080") => "1920x1080",
        // Ultrawide: the title widened, Hor+.
        Some("3440x1440") => "3440x1440",
        Some("3840x2160") => "3840x2160",
        _ => "2560x1440",
    };
    match part {
        Some("desligado") => (output, "off", ""),
        Some("qualidade") => (output, "fsr", "0.667"),
        Some("equilibrio") => (output, "fsr", "0.58"),
        Some("desempenho") => (output, "fsr", "0.5"),
        _ => (output, "fsr", "1.0"),
    }
}

fn prepare(args: &[String]) -> Result<Vec<String>> {
    let game = PathBuf::from(args.get(2).context("play: the game's executable is missing")?);
    let preload_only = args.iter().any(|a| a == "--preload-only");
    let home = std::env::var_os("VICTORY_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ScarlettPC")
    });
    let text = std::fs::read_to_string(home.join(PROFILE)).unwrap_or_default();
    let get = |key: &str| {
        text.lines()
            .filter_map(|l| l.trim().split_once('='))
            .filter(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_owned())
            .next_back()
            .filter(|v| !v.is_empty())
    };

    let mut env: Vec<(&str, String)> = Vec::new();
    let mut set = |k: &'static str, v: &str| env.push((k, v.to_owned()));

    // Rendering: output size, upscaler and the scene's part of the output.
    let (output, mut upscaler, scale) =
        scene(get("RTCHE_FSR").as_deref(), get("RTCHE_RESOLUCAO").as_deref(), get("RTCHE_QUALIDADE").as_deref());
    // Frame generation takes its inputs from the upscaler's pass: at "1080
    // nativo" with one asked for, FSR comes on as anti-aliasing only (the
    // scene stays at 1920x1080, nothing is lowered).
    let mut scale = scale;
    if upscaler == "off" && get("RTCHE_FG").is_some_and(|fg| fg != "0") {
        upscaler = "fsr";
        scale = "1.0";
    }
    // The launcher's "Upscaler": DLSS in FSR's place when chosen, or by
    // default on an NVIDIA card (the launcher says so: RTCHE_GPU_NVIDIA).
    if upscaler == "fsr" {
        let nvidia = std::env::var("RTCHE_GPU_NVIDIA").as_deref() == Ok("1");
        match get("RTCHE_UPSCALER").as_deref() {
            Some("dlss") => upscaler = "dlss",
            // ("chimas": a test's upscaler, put aside.)
            Some("fsr" | "chimas") => {}
            // FSR 3.1: lighter than FSR 4 on the cards without its hardware (RX 6000, 7000), less clean.
            Some("fsr31") => set("ROCKSTCHE_FSR_VERSION", "3.1"),
            _ if nvidia => upscaler = "dlss",
            _ => {}
        }
    }
    // The launcher's "Perfil do console": Series S is the console the title
    // sees (below, `--console`); PlayStation 5 Pro, that profile's detail over
    // the Series X (`rockstche_hle::settings`).
    let console = get("RTCHE_CONSOLE");
    if console.as_deref() == Some("ps5-pro") {
        set("ROCKSTCHE_CONSOLE_PROFILE", "ps5-pro");
    }
    set("ROCKSTCHE_RESOLUTION", output);
    set("ROCKSTCHE_UPSCALER", upscaler);
    if !scale.is_empty() {
        set("ROCKSTCHE_UPSCALER_SCALE", scale);
    }
    // NVIDIA's model files (nvngx_dlss.dll, nvngx_dlssg.dll), if the player
    // put them in the dlss folder beside the engine; else the driver's own.
    if let Some(dlss) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("dlss"))) {
        if dlss.is_dir() {
            set("ROCKSTCHE_DLSS_PATH", &dlss.to_string_lossy());
        }
    }
    // Intel's XeSS frame generation and XeLL (libxess_fg.dll, libxell.dll),
    // if they are in the xess folder beside the engine.
    if let Some(xess) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("xess"))) {
        if xess.join("libxess_fg.dll").is_file() {
            set("ROCKSTCHE_XESS_PATH", &xess.to_string_lossy());
        }
    }
    // Frame generation (one picture between two frames): FSR's, DLSS's or
    // XeSS's (with XeLL, 2x to 4x), with any of the upscalers.
    match get("RTCHE_FG").as_deref() {
        Some(fg @ ("xess2" | "xess3" | "xess4")) if upscaler != "off" => {
            // On in the F10 menu (its off pauses XeSS); FSR's and DLSS's stay off while XeSS presents.
            set("ROCKSTCHE_FRAME_GENERATION", "2x");
            set("ROCKSTCHE_XESS_FG", &fg[4..]);
        }
        Some("fsr3" | "fsr4") if upscaler != "off" => {
            set("ROCKSTCHE_FRAME_GENERATION", "2x");
            set("ROCKSTCHE_FRAME_GENERATOR", "fsr");
        }
        Some("dlss") if upscaler != "off" => {
            set("ROCKSTCHE_FRAME_GENERATION", "2x");
            set("ROCKSTCHE_FRAME_GENERATOR", "dlss");
        }
        // Chimas Gen: o gerador próprio do ROCKSTCHE (em teste), pelo DirectML do Windows.
        Some(fg @ ("chimas" | "chimas3")) if upscaler != "off" => {
            set("ROCKSTCHE_FRAME_GENERATION", if fg == "chimas3" { "3x" } else { "2x" });
            set("ROCKSTCHE_FRAME_GENERATOR", "chimasnet");
        }
        _ => set("ROCKSTCHE_FRAME_GENERATION", "off"),
    }
    let fps = get("RTCHE_FPS").filter(|v| matches!(v.as_str(), "30" | "40" | "50" | "60" | "120" | "300"));
    set("ROCKSTCHE_FRAME_RATE", fps.as_deref().unwrap_or("60"));
    // The launcher's "Placa e processador": without it the engine measures and
    // chooses (`rockstche_gpu::balance`).
    match get("RTCHE_PARALELO").as_deref() {
        Some("1") => {
            set("ROCKSTCHE_SUBRENDER_WORKERS", "5");
            set("ROCKSTCHE_ASYNC_COMPUTE", "1");
        }
        Some("0") => set("ROCKSTCHE_SUBRENDER_WORKERS", "8"),
        _ => {}
    }
    let windowed = get("RTCHE_WINDOW").as_deref() == Some("windowed");
    set("ROCKSTCHE_DISPLAY_MODE", if windowed { "windowed" } else { "borderless" });
    // The picture fills a wider screen, as the ROCKSTCHE engine's does.
    set("ROCKSTCHE_STRETCH", "1");
    // The launcher's old "Sensibilidade do mouse" (1.0 to 4.0): times the
    // usual, as the F10 menu's camera sensitivity. (It went to
    // ROCKSTCHE_MOUSE_SENS, radians per count, where any of them was the
    // fastest there is.) The menu's own choice, kept as
    // RTCHE_JOGO_ROCKSTCHE_MOUSE_SCALE, comes after and wins.
    if let Some(sens) = get("RTCHE_MOUSE").filter(|v| v.parse::<f32>().is_ok_and(|s| (0.1..=6.0).contains(&s))) {
        set("ROCKSTCHE_MOUSE_SCALE", &sens);
    }
    // The launcher's "Painel F3 ao abrir": the performance panel from the start.
    if get("RTCHE_PANEL").as_deref() == Some("1") {
        set("ROCKSTCHE_PERF_OVERLAY", "1");
    }
    set("ROCKSTCHE_MOUSE_INVERT_Y", if get("RTCHE_INVERT").as_deref() == Some("1") { "1" } else { "0" });
    // Never coarser textures than the game asks for.
    set("ROCKSTCHE_TEXTURE_DETAIL", "0");
    // Ground, roads and plants stay sharp at an angle and farther away. The
    // farther distance asks for more texture memory: cards of 12 GB on only.
    // A value the player set outside (or RTCHE_JOGO_ROCKSTCHE_*) wins.
    if std::env::var_os("ROCKSTCHE_ANISOTROPY").is_none() {
        set("ROCKSTCHE_ANISOTROPY", "16");
    }
    if std::env::var_os("ROCKSTCHE_TEX_DISTANCE").is_none()
        && std::env::var("RTCHE_VRAM_MB").ok().and_then(|mb| mb.parse::<u64>().ok()).is_some_and(|mb| mb >= 11264)
    {
        set("ROCKSTCHE_TEX_DISTANCE", "1.5");
    }
    // The world loads ahead of a fast car: more room for what is being unpacked
    // (the console's is 32 MB) and the loading's threads above the normal
    // priority, letting go while a frame waits. Not on NVIDIA, not tried there.
    if std::env::var("RTCHE_GPU_NVIDIA").as_deref() != Ok("1") {
        let staging = match total_ram_gib() {
            Some(gb) if gb >= 24 => "256",
            Some(gb) if gb >= 14 => "128",
            _ => "64",
        };
        for (name, value) in [
            ("ROCKSTCHE_DSTORAGE_STAGING_MB", staging),
            ("ROCKSTCHE_DSTORAGE_PRIORITY", "above"),
            ("ROCKSTCHE_DSTORAGE_YIELD_MS", "4"),
        ] {
            if std::env::var_os(name).is_none() {
                set(name, value);
            }
        }
    }
    // The launcher's "Memória de texturas": the title's budget for streamed
    // textures in MB, or "jogo" for its own; "Padrão" (no line): automatic
    // by the card's memory (rockstche-gpu's pager).
    if let Some(mb) = get("RTCHE_TEXTURAS").filter(|v| v == "jogo" || v.parse::<u64>().is_ok_and(|mb| mb >= 1024)) {
        set("ROCKSTCHE_STREAM_BUDGET", if mb == "jogo" { "off" } else { &mb });
    }
    // Every logical core: shader making and storage reads.
    set("ROCKSTCHE_PRELOAD_THREADS", "max");
    set("ROCKSTCHE_LANGUAGE", "pt-BR");
    // (The button pictures and the DualSense's triggers are the F10 menu's: auto and on there.)

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    // Two files the earlier engine's shader-replace had and this one's has not:
    // an update over an older package leaves them behind, describing programs
    // that changed since. Gone before the replacements are read.
    for stale in ["6871d6e4b3ac9a10.compute.interface", "926c46bab3b86bd6.compute.interface"] {
        let _ = std::fs::remove_file(exe_dir.join("shader-replace").join(stale));
    }
    let logs = home.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let game_dir = game.parent().map(Path::to_path_buf).unwrap_or_default();
    // The saves where the launcher keeps them (its save profiles move
    // `data\<title>\saves`).
    let data = home.join("data");
    let folders = [
        ("ROCKSTCHE_GAME_DIR", game_dir),
        // A test package (`cache-separado.txt` beside the engine) keeps a
        // shader cache of its own: a changed translator rebuilds it, and the
        // official package's stays as it is.
        (
            "ROCKSTCHE_CACHE_DIR",
            home.join(if exe_dir.join("cache-separado.txt").is_file() { "cache-rtche-teste" } else { "cache-rtche" }),
        ),
        ("ROCKSTCHE_DATA_DIR", data.clone()),
        ("ROCKSTCHE_FSR_PATH", exe_dir.join("fidelityfx-fsr4")),
        ("ROCKSTCHE_LOG_FILE", logs.join(format!("rockstche-{stamp}.log"))),
    ];

    for (k, v) in env {
        if std::env::var_os(k).is_none_or(|v| v.is_empty()) {
            // SAFETY: nothing else runs yet.
            unsafe { std::env::set_var(k, v) };
        }
    }
    // What F10 changed of the launcher's choices (`rockstche_hle::settings`
    // menu, `keep_for_launcher`): `RTCHE_JOGO_<variable>=<value>` in the
    // profile, over the launcher's value. An empty one (written by 1.24.0 and
    // before for F10's "padrão") leaves the launcher's value: it took the
    // size chosen there away while the launcher went on showing it.
    for (k, v) in text.lines().filter_map(|l| l.trim().strip_prefix("RTCHE_JOGO_")?.split_once('=')) {
        let (k, v) = (k.trim(), v.trim());
        if k.starts_with("ROCKSTCHE_") && !v.is_empty() {
            // SAFETY: nothing else runs yet.
            unsafe { std::env::set_var(k, v) };
            // Another generator picked in F10 takes the place of XeSS's,
            // which the launcher asks for and which would go before it.
            if k == "ROCKSTCHE_FRAME_GENERATOR" && !v.eq_ignore_ascii_case("xess") {
                // SAFETY: nothing else runs yet.
                unsafe { std::env::remove_var("ROCKSTCHE_XESS_FG") };
            }
        }
    }
    // Pads through SDL3 (F10 "sdl_pads", off unless asked): its SDL3.dll waits in the sdl folder,
    // where nothing loads it unless this points there (with SDL the pads leave the direct DualSense).
    if std::env::var("ROCKSTCHE_SDL").is_ok_and(|v| matches!(v.trim(), "on" | "1")) {
        if let Some(sdl) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("sdl"))) {
            if sdl.join("SDL3.dll").is_file() {
                // SAFETY: nothing else runs yet.
                unsafe { std::env::set_var("ROCKSTCHE_SDL_PATH", &sdl) };
            }
        }
    }
    // Intel XeSS picked in F10 (frame generator "xess"): it presents through a swap chain of its
    // own, made at the start, so it is asked for here, with F10's count (2x to 4x; 2x unless set).
    if std::env::var("ROCKSTCHE_FRAME_GENERATOR").is_ok_and(|g| g.trim().eq_ignore_ascii_case("xess")) {
        let count = std::env::var("ROCKSTCHE_FRAME_GENERATION").unwrap_or_default();
        let count = count.trim().trim_end_matches(['x', 'X']);
        if count != "off" && count != "0" {
            let n = count.parse::<u32>().ok().filter(|n| (2..=4).contains(n)).unwrap_or(2);
            // SAFETY: nothing else runs yet.
            unsafe {
                std::env::set_var("ROCKSTCHE_XESS_FG", n.to_string());
                std::env::set_var("ROCKSTCHE_FRAME_GENERATION", format!("{n}x"));
            }
        }
    }
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("RTCHE_PROFILE_FILE", home.join(PROFILE)) };
    for (k, v) in folders {
        if std::env::var_os(k).is_none_or(|v| v.is_empty()) {
            // SAFETY: nothing else runs yet.
            unsafe { std::env::set_var(k, v) };
        }
    }
    // The 70% save that comes with the package (`save-70`): only as the
    // profile "perfil70", to pick in the launcher's Perfis for a test. The
    // game itself starts from the beginning (players did not know how to
    // leave the 70% save when it was put in use on a first run). Never over
    // a save there is.
    let data = std::env::var_os("ROCKSTCHE_DATA_DIR").map_or(data, PathBuf::from);
    let shipped = exe_dir.join("save-70");
    if shipped.is_dir() {
        let profile = data.join(TITLE).join("perfis").join("perfil70");
        if !profile.exists() {
            let _ = copy_dir(&shipped, &profile.join("saves"));
        }
    }
    let _ = std::env::set_current_dir(&exe_dir);

    let me = args.first().cloned().unwrap_or_else(|| "rockstche".to_owned());
    Ok(if preload_only {
        // Every pipeline of earlier runs made, with no game running.
        vec![me, "preload".to_owned()]
    } else {
        let console = if console.as_deref() == Some("series-s") { "series-s" } else { "series-x" };
        let game = game.to_string_lossy().into_owned();
        [me.as_str(), "run", &game, "--execute", "--console", console, "--", "-skipToIIS"].map(str::to_owned).to_vec()
    })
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
/// launcher started it (nothing else shares it): the log is in its file.
///
/// What is printed then goes nowhere. The standard handles that named the
/// console are closed with it, and the next file or thread opened may get
/// the same number: a print went to that, was refused ("failed printing to
/// stderr: access denied") and ended the game at its start, now and then.
pub(crate) fn hide_console() {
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
    // (One sent to a file or a pipe is not the console's, and stays.)
    let ours = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| {
        let mut mode = 0;
        // SAFETY: a query of this process's own handle.
        (which, unsafe { GetConsoleMode(GetStdHandle(which), &mut mode) } != 0)
    });
    for (which, _) in ours.into_iter().filter(|o| o.1) {
        // Before the console goes: no moment with a handle of another thing.
        // Null, which prints take as nowhere, if there is no NUL.
        let nowhere = std::fs::File::options()
            .read(true)
            .write(true)
            .open("NUL")
            .map_or(std::ptr::null_mut(), std::os::windows::io::IntoRawHandle::into_raw_handle);
        // SAFETY: a handle of our own, left open for as long as the process runs.
        unsafe { SetStdHandle(which, nowhere) };
    }
    // SAFETY: no standard handle names the console any more.
    unsafe { FreeConsole() };
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_scene_by_the_launchers_lists_old_and_new() {
        // What each line of the launcher up to 1.33.2 asked for.
        for (old, want) in [
            ("nativo", ("2560x1440", "fsr", "1.0")),
            ("qualidade", ("2560x1440", "fsr", "0.667")),
            ("equilibrio", ("2560x1440", "fsr", "0.58")),
            ("desempenho", ("2560x1440", "fsr", "0.5")),
            ("1080nativo", ("1920x1080", "off", "")),
            ("720p1080", ("1920x1080", "fsr", "0.667")),
            ("uw1440", ("3440x1440", "fsr", "1.0")),
            ("uw1440qualidade", ("3440x1440", "fsr", "0.667")),
            ("4kqualidade", ("3840x2160", "fsr", "0.667")),
            ("4kdesempenho", ("3840x2160", "fsr", "0.5")),
        ] {
            assert_eq!(super::scene(Some(old), None, None), want, "{old}");
        }
        assert_eq!(super::scene(None, None, None), ("2560x1440", "fsr", "1.0"));
        for size in ["1920x1080", "2560x1440", "3440x1440", "3840x2160"] {
            for (part, upscaler, scale) in [
                ("nativo", "fsr", "1.0"),
                ("qualidade", "fsr", "0.667"),
                ("equilibrio", "fsr", "0.58"),
                ("desempenho", "fsr", "0.5"),
                ("desligado", "off", ""),
            ] {
                assert_eq!(super::scene(None, Some(size), Some(part)), (size, upscaler, scale));
            }
        }
    }

    /// Run by `teste-console.ps1` in a process with a console of its own, as
    /// the launcher starts the engine: files opened after the console is gone
    /// take its handles' numbers, and the prints must not reach them.
    #[test]
    #[ignore = "needs a console of its own"]
    fn a_print_after_the_console_is_gone_goes_nowhere() {
        use std::io::Write;
        let out = std::env::var("ROCKSTCHE_TEST_CONSOLE_OUT").unwrap();
        if std::env::var_os("ROCKSTCHE_TEST_CONSOLE_OLD").is_some() {
            // SAFETY: what the engine did before, for comparison.
            unsafe { windows_sys::Win32::System::Console::FreeConsole() };
        } else {
            super::hide_console();
        }
        let me = std::env::current_exe().unwrap();
        let files: Vec<_> = (0..500).map(|_| std::fs::File::open(&me).unwrap()).collect();
        let said = (std::io::stdout().write_all(b"x\n"), std::io::stdout().flush(), std::io::stderr().write_all(b"x\n"));
        std::fs::write(out, format!("{said:?}")).unwrap();
        drop(files);
    }
}
