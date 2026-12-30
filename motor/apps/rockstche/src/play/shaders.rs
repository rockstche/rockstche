//! The game's shaders are prepared before its first start (`rockstche
//! prepare-shaders`, in a process of its own), so that none is made while
//! playing. A mark beside them says for which engine, console, driver and
//! picture options that was; while it holds, a start goes straight on.
//!
//! The console window the launcher's `play` gets shows how far it is.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rockstche_hle::settings::given;

/// Beside the shaders, in the cache folder.
const MARK: &str = "preparado.txt";

/// The options whose change makes some shaders anew.
const OPTIONS: &[&str] =
    &["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze", "anisotropic_filtering"];

/// Prepares the shaders unless the mark says they are, or `always`. Whether
/// they are ready.
pub(super) fn prepare(always: bool, game: &Path, console: &str, options: &Path, logs: &Path, stamp: u64) -> bool {
    let Some(cache) = std::env::var_os("ROCKSTCHE_CACHE_DIR").map(std::path::PathBuf::from) else { return false };
    let wanted = key(console, options);
    let mark = cache.join(MARK);
    if !always && std::fs::read_to_string(&mark).is_ok_and(|kept| kept.trim() == wanted) {
        return true;
    }
    title("ROCKSTCHE: preparando os shaders");
    println!("\nROCKSTCHE: preparando os shaders do jogo para a sua placa.");
    println!("Isso acontece na primeira vez e quando o motor ou o driver da placa muda.");
    println!("Pode levar alguns minutos. {}\n", if always { "Não feche esta janela." } else { "Depois o jogo abre sozinho." });
    let _ = std::fs::remove_file(&mark);
    let ready = match run(game, console, &logs.join(format!("preparo-{stamp}.log"))) {
        Ok(true) => std::fs::write(&mark, format!("{wanted}\n")).is_ok(),
        Ok(false) => false,
        Err(e) => {
            println!("\nNão consegui preparar os shaders: {e}");
            false
        }
    };
    println!("\n{}", if ready { "Shaders prontos." } else { "Nem todos ficaram prontos; os que faltam são feitos durante o jogo." });
    ready
}

/// What the shaders are prepared for: the translator, which another version of
/// the engine may share, the console, the driver and the options.
fn key(console: &str, options: &Path) -> String {
    let chosen = |key: &&str| given::value(options, key).unwrap_or_else(|| "default".to_owned());
    let mut options: Vec<String> = OPTIONS.iter().map(chosen).collect();
    // (named only when left out, so the marks made before this option stay good)
    if chosen(&"film_grain") == "off" {
        options.push("film_grain=off".to_owned());
    }
    [rockstche_shader::emit::key::SOURCES_DIGEST, console, &drivers(), &options.join(",")].join("|")
}

/// Runs the preparation and says how far it is; whether it ended well.
fn run(game: &Path, console: &str, log: &Path) -> std::io::Result<bool> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("prepare-shaders")
        .arg(game)
        .args(["--console", console, "--prepare-mode", "full"])
        .env("ROCKSTCHE_LOG_FILE", log)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    let lines = std::io::BufReader::new(child.stdout.take().expect("piped above")).lines();
    let mut last = 0;
    for line in lines.map_while(Result::ok) {
        let Some((done, total)) = progress(&line) else { continue };
        let text = status(done, total, start.elapsed());
        // The rest of a longer line before is wiped.
        print!("\r{text}{}", " ".repeat(usize::saturating_sub(last, text.chars().count())));
        last = text.chars().count();
        let _ = std::io::stdout().flush();
    }
    Ok(child.wait()?.success())
}

/// "PROGRESS 64/129" of `prepare-shaders`.
fn progress(line: &str) -> Option<(u64, u64)> {
    let (done, total) = line.strip_prefix("PROGRESS ")?.split_once('/')?;
    let (done, total) = (done.trim().parse().ok()?, total.trim().parse().ok()?);
    (total > 0).then_some((done, total))
}

fn status(done: u64, total: u64, gone: Duration) -> String {
    let mut text = format!("  {:>3}%   {done} de {total}", done * 100 / total);
    // The first ones say nothing about the rest.
    if done > 0 && done < total && gone.as_secs() >= 10 {
        let left = gone.as_secs_f64() * (total - done) as f64 / done as f64;
        text += &if left < 60.0 { "   falta menos de 1 minuto".to_owned() } else { format!("   faltam uns {:.0} min", (left / 60.0).ceil()) };
    }
    text
}

fn title(text: &str) {
    use windows_sys::Win32::System::Console::SetConsoleTitleW;
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a string that ends in a zero and outlives the call.
    unsafe { SetConsoleTitleW(wide.as_ptr()) };
}

/// The cards and their drivers' versions, as DirectX lists them: another
/// driver makes the shaders' compiled form anew.
fn drivers() -> String {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
        RegOpenKeyExW,
    };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let mut found = Vec::new();
    let mut root: HKEY = std::ptr::null_mut();
    // SAFETY: strings that end in a zero, buffers with their sizes, and a
    // key closed once.
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(r"SOFTWARE\Microsoft\DirectX").as_ptr(), 0, KEY_READ, &mut root) != 0 {
            return String::new();
        }
        for index in 0.. {
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            let none: *mut std::ffi::c_void = std::ptr::null_mut();
            if RegEnumKeyExW(root, index, name.as_mut_ptr(), &mut length, none.cast(), none.cast(), none.cast(), none.cast()) != 0 {
                break;
            }
            let mut version = 0u64;
            let mut size = size_of::<u64>() as u32;
            let (key, value) = (name.as_ptr(), wide("DriverVersion"));
            if RegGetValueW(root, key, value.as_ptr(), RRF_RT_REG_QWORD, none.cast(), (&raw mut version).cast(), &mut size) != 0 {
                continue;
            }
            let mut text = [0u16; 128];
            let mut size = size_of_val(&text) as u32;
            let value = wide("Description");
            let _ = RegGetValueW(root, key, value.as_ptr(), RRF_RT_REG_SZ, none.cast(), text.as_mut_ptr().cast(), &mut size);
            let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
            found.push(format!("{} {version:x}", String::from_utf16_lossy(&text[..end])));
        }
        RegCloseKey(root);
    }
    // Each start of the PC may list them in another order.
    found.sort();
    found.dedup();
    found.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_is_read_and_said() {
        assert_eq!(progress("PROGRESS 64/128"), Some((64, 128)));
        assert_eq!(progress("PROGRESS 0/0"), None);
        assert_eq!(progress("prepared 1/2"), None);
        assert_eq!(status(0, 200, Duration::ZERO), "    0%   0 de 200");
        assert_eq!(status(50, 200, Duration::from_secs(60)), "   25%   50 de 200   faltam uns 3 min");
        assert_eq!(status(190, 200, Duration::from_secs(60)), "   95%   190 de 200   falta menos de 1 minuto");
        assert_eq!(status(200, 200, Duration::from_secs(60)), "  100%   200 de 200");
    }

    #[test]
    fn the_key_changes_with_the_console_and_the_picture_options() {
        let path = std::env::temp_dir().join(format!("rockstche-preparo-{}.ini", std::process::id()));
        std::fs::write(&path, "vignette = off\n").unwrap();
        let off = key("series-x", &path);
        assert!(off.contains("default,off,default"), "{off}");
        assert_ne!(off, key("series-s", &path));
        std::fs::write(&path, "vignette = default\n").unwrap();
        assert_ne!(off, key("series-x", &path));
        assert_eq!(key("series-x", &path), key("series-x", Path::new("nothing-here.ini")));
        std::fs::remove_file(path).unwrap();
    }
}
