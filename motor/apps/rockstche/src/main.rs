//! `rockstche`: the command-line front end.
//!
//! Every command reads the user's own files and writes only to stdout or to
//! the user's cache directory (outside the repository).

mod advisor;
mod agility;
mod census;
mod copyback;
mod heap_events;
mod hooks;
mod inspect;
mod mips;
mod mods;
#[cfg(windows)]
mod nvprofile;
mod pieces;
mod play;
mod reflections;
mod run;
mod shader;
mod subrender;
mod translate;
mod ultrawide;
mod ziplogs;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

/// The process's allocator: mimalloc v3 (3.3.2, as the `mimalloc` crate
/// bundles it with its default features), whose per-thread heaps keep the
/// translation workers and the recording threads from queueing on the
/// system heap's locks. It replaces no `malloc`: only what goes through
/// Rust's global allocator comes from mimalloc (ours, and the blocks
/// `XMemAllocDefault` takes with `std::alloc::alloc`), while the title's
/// CRT `malloc`, `XMemVirtualAlloc`, the graphics runtime and the driver
/// keep the system's heaps and `VirtualAlloc`, and no block is freed by an
/// allocator other than its own. Its memory comes from `VirtualAlloc` with
/// no fixed address, only a hint from 2 TiB up that falls back to an
/// address the OS picks when that range is taken, so its blocks normally
/// lie above 2^40 as the system heap's do: the same exposure, not a
/// guarantee. Freed pages are scheduled for decommit once
/// `MIMALLOC_PURGE_DELAY` (1000 ms by default) has passed, and that expiry
/// is checked while the allocator runs or collects, so idle time alone
/// does not promise the memory back.
#[cfg(not(feature = "diagnostics"))]
#[global_allocator]
static HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// In diagnostics builds every block of ours is counted on its way to
/// mimalloc (`rockstche_gpu` `copystat`'s memory lines). Only this binary's own
/// `diagnostics` feature selects it: other binaries and the tests, and a
/// build that turns on just `rockstche-gpu/diagnostics` (feature unification
/// included), leave their allocator uncounted and those counters at zero.
#[cfg(feature = "diagnostics")]
#[global_allocator]
static HEAP: rockstche_gpu::Counting<mimalloc::MiMalloc> = rockstche_gpu::Counting(mimalloc::MiMalloc);

#[derive(Parser)]
#[command(
    name = "rockstche",
    version = option_env!("ROCKSTCHE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
    about = "Run an Xbox Series title natively on Windows"
)]
struct Cli {
    /// Display language (e.g. en, de, fr, pl, tr, zh-CN, zh-TW, auto).
    #[arg(long, global = true, value_name = "TAG")]
    lang: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Summarise one PE image: headers, sections, imports, TLS, build id.
    Inspect {
        file: PathBuf,
        /// List every imported function.
        #[arg(long)]
        imports: bool,
        /// List every exported function.
        #[arg(long)]
        exports: bool,
    },
    /// Aggregate the imports of every PE image under the given paths and
    /// show which ones our runtime covers. Defaults to the game directory
    /// (`ROCKSTCHE_GAME_DIR`).
    Census {
        paths: Vec<PathBuf>,
        /// Do not count host pass-through as covered.
        #[arg(long)]
        strict: bool,
        /// List every missing `dll!function`, most used first.
        #[arg(long)]
        missing: bool,
    },
    /// List the `dll!export` pairs an import library describes.
    LibExports {
        lib: PathBuf,
        /// List every export, not just per-DLL counts.
        #[arg(long)]
        list: bool,
    },
    /// Find shader containers in files or directories (also inside engine
    /// archives, if uncompressed) and report their layout.
    ShaderInfo {
        paths: Vec<PathBuf>,
        /// Print one line per container found.
        #[arg(long)]
        verbose: bool,
        /// Also list the decoded native instructions (implies --verbose).
        #[arg(long)]
        disasm: bool,
    },
    /// Run every shader found (containers, SGD5 files) through the
    /// translator and report what it cannot handle yet.
    Translate {
        paths: Vec<PathBuf>,
        /// Check emitted DXIL with dxil.dll's validator (`ROCKSTCHE_DXIL`,
        /// else the newest Windows SDK's).
        #[arg(long)]
        validate: bool,
        /// Also create a host D3D12 pipeline for each emitted shader.
        #[arg(long)]
        pipelines: bool,
        /// Print one line per program and outcome.
        #[arg(long)]
        list: bool,
        /// Worker threads (default: every logical core).
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Prepare, map and bind a title executable; with --execute, run it.
    Run {
        exe: PathBuf,
        /// What unimplemented imports do when called.
        #[arg(long, value_enum, default_value_t = Unimplemented::Trap)]
        unimplemented: Unimplemented,
        /// Disable host pass-through (everything must be implemented by us).
        #[arg(long)]
        strict: bool,
        /// Actually start the title. Without it, stop after binding.
        #[arg(long)]
        execute: bool,
        /// The console model the title sees (device type, memory).
        #[arg(long, value_enum, default_value_t = Console::SeriesX)]
        console: Console,
        /// The title's budget for streamed memory (texture levels and
        /// geometry) in MB, in place of the one it sets for the console it
        /// sees: for a card with less memory than that console. Lower
        /// only; the title drops levels to fit.
        #[arg(long, value_name = "MB")]
        stream_budget: Option<u64>,
        /// The budget of the card's memory the layer goes by, in MB, in
        /// place of the system's where it is lower: for a card other
        /// programs share, or to run as a smaller card.
        #[arg(long, value_name = "MB")]
        card_budget: Option<u64>,
        /// Arguments for the title, after `--` (it reads the whole command
        /// line; a title that relaunches itself passes some).
        #[arg(last = true)]
        title_args: Vec<String>,
    },
    /// Show the paths the environment gives (`ROCKSTCHE_GAME_DIR`,
    /// `ROCKSTCHE_CACHE_DIR`, `ROCKSTCHE_DATA_DIR`) and check them.
    Config,
    /// Make every pipeline earlier runs listed, with no title running (the
    /// launcher's preload): the next start finds them made.
    #[command(hide = true)]
    Preload,
    /// Bundle the latest logs and settings into a `.zip` with the Windows
    /// username stripped out for safe bug reports.
    ZipLogs,
    /// Inspect or set NVIDIA's shader heap (driver setting `0x001ABC0F`) to
    /// 1024 or 2048 MiB to prevent `0x887A0005` Device Lost crashes.
    #[cfg(windows)]
    NvProfile {
        /// Set the shader heap to 1024 or 2048 MiB (requires Administrator).
        #[arg(long, value_name = "MB")]
        mb: Option<u32>,
        /// Remove the "ROCKSTCHE (shader heap)" profile (requires Administrator).
        #[arg(long)]
        remove: bool,
        /// Extra executable names to include alongside `rockstche.exe`.
        #[arg(long = "exe", value_name = "EXE")]
        exes: Vec<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Unimplemented {
    Trap,
    Zero,
}

#[derive(Clone, Copy, ValueEnum)]
enum Console {
    SeriesX,
    SeriesS,
}

fn real_main() -> Result<()> {
    // The ROCKSTCHE launcher's `play`: its settings, then the `run` it stands for.
    let play = play::args().transpose()?;
    rockstche_core::logging::init();
    rockstche_tracy::thread_name("rockstche-main");
    rockstche_tracy::wait_for_profiler();
    let cli = match play {
        Some(args) => {
            // The preload keeps its window: its progress shows there.
            if args.get(1).is_none_or(|a| a != "preload") {
                play::hide_console();
            }
            Cli::parse_from(args)
        }
        None => Cli::parse(),
    };
    rockstche_core::i18n::initialize(cli.lang.as_deref());
    match cli.command {
        Command::Inspect {
            file,
            imports,
            exports,
        } => inspect::run(&file, imports, exports),
        Command::Census {
            paths,
            strict,
            missing,
        } => census::run(paths, strict, missing),
        Command::LibExports { lib, list } => inspect::lib_exports(&lib, list),
        Command::ShaderInfo {
            paths,
            verbose,
            disasm,
        } => shader::run(paths, verbose || disasm, disasm),
        Command::Translate {
            paths,
            validate,
            pipelines,
            list,
            jobs,
        } => {
            // `ROCKSTCHE_VIEW_LIMIT=<null slot>`: translate as on a host whose view heap is capped
            // there, with the end of the title's slots that follows from it.
            if let Some(n) = view_limit_from_env(std::env::var("ROCKSTCHE_VIEW_LIMIT").ok().as_deref()) {
                rockstche_hle::translate_as_host(n);
            }
            translate::run(paths, validate, pipelines, list, jobs)
        }
        Command::Run {
            exe,
            unimplemented,
            strict,
            execute,
            console,
            stream_budget,
            card_budget,
            title_args,
        } => {
            if execute {
                advisor::check();
                mods::load_mfg();
                mods::load_mods();
            }
            run::run(
                &exe,
                unimplemented,
                strict,
                execute,
                console,
                stream_budget,
                card_budget,
                &title_args,
            )
        }
        Command::Config => show_config(),
        Command::Preload => preload(),
        Command::ZipLogs => ziplogs::run(),
        #[cfg(windows)]
        Command::NvProfile { mb, remove, exes } => {
            let own = std::env::current_exe()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
            let names = nvprofile::exe_names(own.as_deref(), &exes);
            if remove {
                nvprofile::remove()
            } else if let Some(mb) = mb {
                nvprofile::install(mb, &names)
            } else {
                nvprofile::status(&names)
            }
        }
    }
}

/// The launcher's preload: the caches as a run opens them, then every
/// listed pipeline made on all the workers, its progress on the console.
fn preload() -> Result<()> {
    use std::io::Write;
    let cfg = rockstche_core::Config::load()?;
    rockstche_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
    rockstche_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    let began = std::time::Instant::now();
    println!("ROCKSTCHE: pre-carregando shaders e pipelines com todos os nucleos...");
    let made = rockstche_hle::modules::d3d12x::preload(|made, waiting| {
        print!("\r  prontos {made}  faltam {waiting}        ");
        let _ = std::io::stdout().flush();
    })
    .ok_or_else(|| anyhow::anyhow!("preload: no D3D12 device"))?;
    let secs = began.elapsed().as_secs();
    println!("\nROCKSTCHE: pronto, {made} pipelines em {secs} s.");
    tracing::info!(made, secs, "preload: every listed pipeline is made");
    Ok(())
}

fn show_config() -> Result<()> {
    let cfg = rockstche_core::Config::load()?;
    let game = match &cfg.game_dir {
        Some(p) if p.exists() => format!("{}", p.display()),
        Some(p) => format!("{}  (does not exist)", p.display()),
        None => "(not set)".to_owned(),
    };
    let tag = rockstche_core::i18n::language();
    let lang_name = rockstche_core::i18n::language_name(tag).unwrap_or(tag);
    println!("language    : {tag} ({lang_name})");
    println!("game_dir    : {game}");
    println!("cache_dir   : {}", cfg.cache_dir.display());
    println!("data_dir    : {}", cfg.data_dir.display());
    for p in cfg.game_dir.iter().chain([&cfg.cache_dir, &cfg.data_dir]) {
        if let Err(e) = rockstche_core::ensure_outside_repo(p) {
            println!("POLICY VIOLATION: {e}");
        }
    }
    Ok(())
}

/// Paths given on the command line, or the game directory (`ROCKSTCHE_GAME_DIR`).
pub(crate) fn default_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    if !paths.is_empty() {
        return Ok(paths);
    }
    let game = rockstche_core::Config::load()?.game_dir;
    anyhow::ensure!(game.is_some(), "no paths given and ROCKSTCHE_GAME_DIR is not set");
    Ok(game.into_iter().collect())
}

/// Opened by the launcher (`play`, its window hidden), an error that ends
/// the game (panics: `rockstche_loader::crash`) would leave nothing behind: it goes to the log and to
/// a message on the screen too.
fn main() -> Result<()> {
    // A panic's message and place into the log (the console is not seen when the launcher opens
    // the engine; code 0x65 alone says nothing of where). Then as before.
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        tracing::error!(
            thread = thread.name().unwrap_or("?"),
            "the engine panicked: {info}\n{}",
            std::backtrace::Backtrace::force_capture()
        );
        before(info);
    }));
    let command = std::env::args().nth(1);
    let launched = command.as_deref() == Some("play");
    // The Agility SDK's runtime (D3D12\ beside this exe, `agility.rs`): without
    // it the game's own root signatures fail ("D3D12SerializeVersionedRootSignature")
    // far from the cause. Said plainly before anything starts.
    if matches!(command.as_deref(), Some("play" | "run")) {
        let folder = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("D3D12")))
            .unwrap_or_default();
        if !folder.join("D3D12Core.dll").is_file() {
            fatal_message(&format!(
                "Falta a pasta D3D12 (DirectX 12 da Microsoft que vem no pacote):\n{}\\D3D12Core.dll\n\n\
                 Sem ela o jogo não abre (erro \"D3D12SerializeVersionedRootSignature\").\n\n\
                 No launcher: Configurações → Jogo e cache → Verificar arquivos (baixa o que falta). \
                 Ou extraia de novo o zip completo do ROCKSTCHE, por cima desta pasta, \
                 e confira se o antivírus não apagou a pasta D3D12.",
                folder.display()
            ));
            anyhow::bail!("the D3D12 folder (Agility SDK) is missing: {}", folder.display());
        }
    }
    let result = real_main();
    if let Err(error) = &result {
        tracing::error!("the engine stopped: {error:#}");
        if launched {
            // Where `play` puts the logs: the launcher's profile folder.
            let logs = std::env::var_os("VICTORY_HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ScarlettPC")
                })
                .join("logs");
            fatal_message(&format!(
                "O jogo não pôde abrir:\n\n{error:#}\n\n\
                 Os logs para análise ficam nesta pasta:\n{}\n\
                 (o mais recente é o rockstche-....log mais novo; no launcher, \
                 o botão Logs de erros abre essa pasta).\n\n\
                 Se continuar sem abrir pelo launcher, abra o ABRIR-SEM-LAUNCHER.cmd \
                 que está na pasta do ROCKSTCHE: ele abre o motor direto.",
                logs.display()
            ));
        }
    }
    result
}

fn fatal_message(text: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (body, title) = (wide(text), wide("ROCKSTCHE"));
        // SAFETY: both strings end in a zero and outlive the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// Parses the diagnostic null-slot override. Trim shell-added whitespace, as other ROCKSTCHE switches do.
fn view_limit_from_env(value: Option<&str>) -> Option<u32> {
    value.and_then(|value| value.trim().parse().ok())
}

#[cfg(test)]
mod view_limit_tests {
    use super::view_limit_from_env;

    #[test]
    fn view_limit_accepts_shell_whitespace() {
        assert_eq!(view_limit_from_env(Some(" 1024 ")), Some(1024));
        assert_eq!(view_limit_from_env(Some("1024 ")), Some(1024));
        assert_eq!(view_limit_from_env(Some("\t1024\n")), Some(1024));
    }

    #[test]
    fn view_limit_ignores_missing_or_invalid_values() {
        for value in [None, Some(""), Some("   "), Some("abc"), Some("4294967296")] {
            assert_eq!(view_limit_from_env(value), None, "{value:?}");
        }
    }
}
