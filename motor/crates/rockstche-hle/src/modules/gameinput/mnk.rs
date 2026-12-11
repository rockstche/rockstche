//! Mouse and keyboard as one gamepad (`ROCKSTCHE_MNK=1`; off unless set).
//!
//! Ported from an earlier fork (GPL-3.0,
//! release v2026.12.04.01: `gameinput.rs` and
//! `mnk.rs`, `pad.rs`), so a player gets the same keys
//! and the same mouse as there:
//!
//! - the mouse turns the title's camera 1:1 (`crate::mousehook`): Windows raw
//!   input, no pointer speed or acceleration, `ROCKSTCHE_MOUSE_SENS` radians per
//!   count (default 0.0015) times the title's own zoom scale, `[` and `]` a
//!   step of 15% down and up while playing (logged, not saved),
//!   `ROCKSTCHE_MOUSE_INVERT_Y=1` turns up and down around;
//! - the mouse is captured (hidden, kept in the window) while the world is
//!   played, and let go on pause menus, the map, the F10 menu, the title's
//!   own menus, when the window loses focus, and with F6 (F6 again, or a
//!   click in the window, takes it back);
//! - the mouse buttons by seat: on foot, as a passenger and flying, left =
//!   RT (fire), right = LT (aim); driving, left = RB, right = LB; middle = R3
//!   everywhere;
//! - the keys: the original stand-in table (WASD move, I/J/K/L look, Z/C
//!   triggers, Space, R, Shift and Ctrl, the letters by where they are on
//!   the keyboard) plus `bindings.ini` (`ROCKSTCHE_MNK_BINDINGS`, the original file
//!   format; unset: `bindings.ini` in the package's folder or `bin\`, else
//!   the original default): a key the file binds drives
//!   only what the file says. `ROCKSTCHE_BINDINGS_ONLY=1`: the file's keys alone.
//!   In the driver's seat W and S are throttle and brake (RT, LT);
//! - the weapon wheel: while it is open the mouse pushes the right stick
//!   toward where it moves (`ROCKSTCHE_WHEEL_SENS`, default 0.008).
//!
//! Left out from the original port: the world map's mouse cursor and drag, mouse hover
//! and clicks in the title's menus, mouse wheel bindings, the vehicle camera
//! auto-center bypass and the F1 settings rows. The keyboard keeps pressing
//! the pad when a host pad is in use as well.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, RwLock};
use std::time::Instant;

use rockstche_core::pad::{PadControl, letter_in_layout};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, UP, VIEW, X, Y,
};
use crate::mousehook::{self, VehicleSeat};

const DEFAULT_MOUSE_SENS: f32 = 0.0015;
const MIN_MOUSE_SENS: f32 = 0.00005;
const MAX_MOUSE_SENS: f32 = 0.05;
const DEFAULT_WHEEL_SENS: f32 = 0.008;
const WHEEL_DEADZONE: f32 = 0.28;
/// The key that lets the mouse go and takes it back (F7 to F10 are the layer's own).
pub(crate) const VK_TOGGLE: u32 = 0x75; // F6
/// Mouse and keyboard on or off ([`set_enabled`]).
pub(crate) const VK_SWITCH: u32 = 0x70; // F1
pub(crate) const VK_SENS_DOWN: u32 = 0xDB; // [
pub(crate) const VK_SENS_UP: u32 = 0xDD; // ]

fn var_is(name: &str, value: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == value)
}

fn var_f32(name: &str) -> Option<f32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
}

/// Mouse and keyboard is on: `ROCKSTCHE_MNK=1` at the start, then the F10 menu's switch
/// ([`set_enabled`]).
static ON: LazyLock<std::sync::atomic::AtomicBool> =
    LazyLock::new(|| std::sync::atomic::AtomicBool::new(var_is("ROCKSTCHE_MNK", "1")));
/// The mouse may turn the camera while mouse and keyboard is on (`ROCKSTCHE_NATIVE_MOUSE=0` never).
static NATIVE_MOUSE_ALLOWED: LazyLock<bool> = LazyLock::new(|| !var_is("ROCKSTCHE_NATIVE_MOUSE", "0"));
/// Up and down turned around: `ROCKSTCHE_MOUSE_INVERT_Y` (1 or on) at the start, then F10.
static MOUSE_INVERT_Y: LazyLock<std::sync::atomic::AtomicBool> = LazyLock::new(|| {
    let on = std::env::var("ROCKSTCHE_MOUSE_INVERT_Y").is_ok_and(|v| matches!(v.trim(), "1" | "on" | "ON" | "On"));
    std::sync::atomic::AtomicBool::new(on)
});
/// The F10 menu's mouse sensitivities, times the usual (`set_mouse_option`):
/// camera, vertical against horizontal, while aiming, the weapon wheel.
static MOUSE_SCALES: LazyLock<[AtomicU32; 4]> = LazyLock::new(|| {
    ["ROCKSTCHE_MOUSE_SCALE", "ROCKSTCHE_MOUSE_Y_SCALE", "ROCKSTCHE_MOUSE_AIM_SCALE", "ROCKSTCHE_WHEEL_SCALE"]
        .map(|name| AtomicU32::new(var_f32(name).filter(|v| (0.1..=6.0).contains(v)).unwrap_or(1.0).to_bits()))
});

fn mouse_scale(k: usize) -> f32 {
    f32::from_bits(MOUSE_SCALES[k].load(Ordering::Relaxed))
}

/// An F10 mouse option (`rockstche_game::settings::Target::Mouse`): 0 to 3
/// a sensitivity times the usual (`None`: 1.0), 4 invert Y.
pub fn set_mouse_option(k: u8, value: Option<f64>) {
    match k {
        0..=3 => {
            let v = value.map_or(1.0, |v| v as f32).clamp(0.1, 6.0);
            MOUSE_SCALES[usize::from(k)].store(v.to_bits(), Ordering::Relaxed);
            tracing::info!(option = k, scale = v, "mouse and keyboard: mouse sensitivity set in the menu");
        }
        4 => {
            MOUSE_INVERT_Y.store(value == Some(1.0), Ordering::Relaxed);
            tracing::info!(invert = value == Some(1.0), "mouse and keyboard: invert Y set in the menu");
        }
        _ => {}
    }
}

/// The right button is held on foot with the mouse captured: the camera
/// aims, and turns at the aiming sensitivity.
fn aiming() -> bool {
    if !mouse_captured() {
        return false;
    }
    let held = LATCHED.load(Ordering::Relaxed) & !SWALLOWED.load(Ordering::Relaxed);
    held & 1 << 2 != 0 && mousehook::vehicle_seat() != VehicleSeat::Driver
}

/// The camera's turn per mouse count, left and right then up and down:
/// the sensitivity ([`mouse_sensitivity`]) times the F10 menu's camera
/// sensitivity, its aiming one while aiming, and the vertical one for up
/// and down.
pub fn look_sensitivity() -> (f32, f32) {
    let mut x = mouse_sensitivity() * mouse_scale(0);
    if aiming() {
        x *= mouse_scale(2);
    }
    (x, x * mouse_scale(1))
}
static BINDINGS_ONLY: LazyLock<bool> = LazyLock::new(|| var_is("ROCKSTCHE_BINDINGS_ONLY", "1"));
static MOUSE_SENS_BITS: LazyLock<AtomicU32> = LazyLock::new(|| {
    let sens = var_f32("ROCKSTCHE_MOUSE_SENS")
        .unwrap_or(DEFAULT_MOUSE_SENS)
        .clamp(MIN_MOUSE_SENS, MAX_MOUSE_SENS);
    AtomicU32::new(sens.to_bits())
});
static WHEEL_SENS: LazyLock<f32> = LazyLock::new(|| {
    var_f32("ROCKSTCHE_WHEEL_SENS")
        .unwrap_or(DEFAULT_WHEEL_SENS)
        .clamp(0.0005, 0.1)
});

/// Mouse and keyboard is on (`ROCKSTCHE_MNK=1`, or the F10 menu's switch).
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The F10 menu's switch: mouse and keyboard on or off while the title runs. Off lets the
/// mouse go at once; the camera hook and the raw mouse input stay in place and only act
/// while it is on.
pub fn set_enabled(on: bool) {
    if ON.swap(on, Ordering::SeqCst) == on {
        return;
    }
    if !on {
        on_focus_lost();
    }
    tracing::info!(on, "mouse and keyboard: switched in the menu");
}

/// The mouse turns the camera (on with mouse and keyboard; `ROCKSTCHE_NATIVE_MOUSE=0` off).
pub fn native_mouse_enabled() -> bool {
    enabled() && *NATIVE_MOUSE_ALLOWED
}

/// Whether the camera hook and the raw mouse input are put in place at the start, so the
/// menu's switch can turn mouse and keyboard on later (`ROCKSTCHE_NATIVE_MOUSE=0`: not).
pub(crate) fn native_mouse_allowed() -> bool {
    *NATIVE_MOUSE_ALLOWED
}

pub fn mouse_sensitivity() -> f32 {
    f32::from_bits(MOUSE_SENS_BITS.load(Ordering::Relaxed))
}

pub fn mouse_invert_y() -> bool {
    MOUSE_INVERT_Y.load(Ordering::Relaxed)
}

/// Sensitivity times `factor` (`[`, `]`), within its bounds; logged.
pub fn adjust_mouse_sensitivity(factor: f32) -> f32 {
    let next = (mouse_sensitivity() * factor).clamp(MIN_MOUSE_SENS, MAX_MOUSE_SENS);
    MOUSE_SENS_BITS.store(next.to_bits(), Ordering::Relaxed);
    tracing::info!(
        sensitivity = format_args!("{next:.5}"),
        "mouse and keyboard: mouse sensitivity (ROCKSTCHE_MOUSE_SENS) now"
    );
    next
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_us() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_micros() as u64
}

// ---------------------------------------------------------------------------
// Keys: the original stand-in table and `bindings.ini`.
// ---------------------------------------------------------------------------

const VK_ESCAPE: u8 = 0x1B;
const VK_TAB: u8 = 0x09;
const VK_RETURN: u8 = 0x0D;
const VK_BACK: u8 = 0x08;
const VK_UP: u8 = 0x26;
const VK_DOWN: u8 = 0x28;
const VK_LEFT: u8 = 0x25;
const VK_RIGHT: u8 = 0x27;

/// The stand-in pad's keys (the original table): key, button. The letters are
/// read by where they are on the keyboard ([`pad_key`]).
const FALLBACK_BUTTONS: [(u8, u32); 20] = [
    (VK_ESCAPE, MENU),
    (VK_TAB, VIEW),
    (VK_RETURN, A),
    (VK_BACK, B),
    (b'X', X),
    (b'Y', Y),
    (VK_UP, UP),
    (VK_DOWN, DOWN),
    (VK_LEFT, LEFT),
    (VK_RIGHT, RIGHT),
    (b'Q', LEFT_SHOULDER),
    (b'E', RIGHT_SHOULDER),
    (b'F', LEFT_STICK),
    (b'H', RIGHT_STICK),
    (0x20, A),           // Space
    (b'R', B),           // reload / back
    (0xA0, LEFT_STICK),  // LShift
    (0xA1, LEFT_STICK),  // RShift
    (0xA2, RIGHT_STICK), // LCtrl
    (0xA3, RIGHT_STICK), // RCtrl
];
const KEY_LT: u8 = b'Z';
const KEY_RT: u8 = b'C';
const KEY_MOVE_UP: u8 = b'W';
const KEY_MOVE_DOWN: u8 = b'S';
const KEY_MOVE_LEFT: u8 = b'A';
const KEY_MOVE_RIGHT: u8 = b'D';
const KEY_LOOK_UP: u8 = b'I';
const KEY_LOOK_DOWN: u8 = b'K';
const KEY_LOOK_LEFT: u8 = b'J';
const KEY_LOOK_RIGHT: u8 = b'L';

/// Where the table's letters are (scan code, set 1) and the letter a US
/// layout prints there: the same keys under the fingers on every layout.
const LETTER_POSITIONS: [(u32, u8); 17] = [
    (0x10, b'Q'),
    (0x11, b'W'),
    (0x12, b'E'),
    (0x13, b'R'),
    (0x15, b'Y'),
    (0x17, b'I'),
    (0x1E, b'A'),
    (0x1F, b'S'),
    (0x20, b'D'),
    (0x21, b'F'),
    (0x23, b'H'),
    (0x24, b'J'),
    (0x25, b'K'),
    (0x26, b'L'),
    (0x2C, b'Z'),
    (0x2D, b'X'),
    (0x2E, b'C'),
];

/// Which of the table's keys `key` is: a letter by its place, other keys by
/// their virtual key; 0 for a letter in none of the table's places.
fn pad_key(key: &KeyState) -> u8 {
    match LETTER_POSITIONS
        .iter()
        .find(|(scan, _)| *scan == key.scan_code)
    {
        Some(&(_, letter)) => letter,
        None if key.virtual_key.is_ascii_uppercase() => 0,
        None => key.virtual_key,
    }
}

/// Whether a held key is the one a binding names: the same key, or the left
/// or right one of a binding to plain Shift, Ctrl or Alt.
fn same_key(bound: u8, held: u8) -> bool {
    bound == held
        || matches!(
            (bound, held),
            (0x10, 0xA0 | 0xA1) | (0x11, 0xA2 | 0xA3) | (0x12, 0xA4 | 0xA5)
        )
}

/// Whether `key` is the key a `bindings.ini` binding `bound` names. A key at one of the
/// table's letter places is read by its place only ([`pad_key`]): on AZERTY the key printed Q
/// sits at the US A place and is A, not also the Q a binding like `RB = Q` names (issue 741:
/// moving left took cover too). Other keys (M, V, G, ...) by the layout's virtual key, and
/// Shift, Ctrl and Alt either side ([`same_key`]).
fn binding_held(bound: u8, key: &KeyState) -> bool {
    if LETTER_POSITIONS.iter().any(|(scan, _)| *scan == key.scan_code) {
        pad_key(key) == bound
    } else {
        same_key(bound, key.virtual_key)
    }
}

const BUTTON_NAMES: &[(&str, u32)] = &[
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("LB", LEFT_SHOULDER),
    ("RB", RIGHT_SHOULDER),
    ("LS", LEFT_STICK),
    ("RS", RIGHT_STICK),
    ("Menu", MENU),
    ("View", VIEW),
    ("DpadUp", UP),
    ("DpadDown", DOWN),
    ("DpadLeft", LEFT),
    ("DpadRight", RIGHT),
];
/// The triggers, the left stick's four ways, the right stick's.
const AXES: [&str; 10] = [
    "LT",
    "RT",
    "MoveLeft",
    "MoveRight",
    "MoveDown",
    "MoveUp",
    "LookLeft",
    "LookRight",
    "LookDown",
    "LookUp",
];

/// the original `bindings.ini`, for when `ROCKSTCHE_MNK_BINDINGS` names none.
const DEFAULT_BINDINGS: &str = "\
Sensitivity = 0.135
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
RT = Mouse1
LT = Mouse2
A = Shift, Enter
B = R, Backspace
X = Space
Y = F
LB = Tab
RB = Q
LS = Ctrl
RS = Mouse3
Menu = Esc
View = V
DpadUp = Up
DpadDown = Down
DpadLeft = Left
DpadRight = Right
";

struct Bindings {
    buttons: Vec<(u8, u32)>,
    axes: [Vec<u8>; 10],
}

fn key(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16)
            .ok()
            .filter(|v| *v > 0 && *v < 255);
    }
    Some(match name.as_str() {
        // The mouse buttons are the seat's (see the module); the wheel is not
        // read. Both are accepted so the original file loads as it is.
        "MOUSE1" => 1,
        "MOUSE2" => 2,
        "MOUSE3" => 4,
        "MOUSE4" => 5,
        "MOUSE5" => 6,
        "WHEELUP" => 0x0E,
        "WHEELDOWN" => 0x0F,
        "BACKSPACE" => 8,
        "TAB" => 9,
        "ENTER" => 13,
        "SHIFT" => 16,
        "CTRL" => 17,
        "ALT" => 18,
        "ESC" => 27,
        "SPACE" => 32,
        "LEFT" => 37,
        "UP" => 38,
        "RIGHT" => 39,
        "DOWN" => 40,
        _ => return None,
    })
}

fn parse(file: &str) -> Result<Bindings, String> {
    let mut b = Bindings {
        buttons: Vec::new(),
        axes: Default::default(),
    };
    // A byte-order mark (Notepad, PowerShell 5's `Set-Content -Encoding utf8`) is no binding.
    let file = file.strip_prefix('\u{feff}').unwrap_or(file);
    for (i, line) in file.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let err = || format!("line {}: {}", i + 1, line);
        let (out, input) = line.split_once('=').ok_or_else(err)?;
        let out = out.trim();
        // The old stick mode's setting; the native mouse has its own.
        if out.eq_ignore_ascii_case("Sensitivity") {
            continue;
        }
        let keys = input
            .split(',')
            .map(|k| key(k).ok_or_else(err))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some((_, bit)) = BUTTON_NAMES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(out))
        {
            b.buttons.extend(keys.into_iter().map(|k| (k, *bit)));
        } else {
            let index = AXES
                .iter()
                .position(|s| s.eq_ignore_ascii_case(out))
                .ok_or_else(err)?;
            b.axes[index].extend(keys);
        }
    }
    Ok(b)
}

/// The bindings in force, the file they came from (where the F10
/// CONTROLES tab writes them), and its text. The menu changes them while
/// the game runs ([`rebind`]).
struct Loaded {
    bindings: Bindings,
    file: Option<std::path::PathBuf>,
    text: String,
}

/// Where `bindings.ini` is looked for when `ROCKSTCHE_MNK_BINDINGS` names
/// none: the package's folder (beside `series-x.cmd`), `bin\`, then the
/// profile folder (`VICTORY_HOME`), where the menu writes a new one.
fn bindings_places() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent()
    {
        out.extend(bin.parent().map(|r| r.join("bindings.ini")));
        out.push(bin.join("bindings.ini"));
    }
    out.extend(profile_bindings());
    out
}

fn profile_bindings() -> Option<std::path::PathBuf> {
    std::env::var_os("VICTORY_HOME").filter(|h| !h.is_empty()).map(|h| std::path::PathBuf::from(h).join("bindings.ini"))
}

static BINDINGS: LazyLock<RwLock<Loaded>> = LazyLock::new(|| {
    let (file, text) = match std::env::var_os("ROCKSTCHE_MNK_BINDINGS") {
        Some(path) => match std::fs::read_to_string(&path) {
            Ok(text) => (Some(std::path::PathBuf::from(&path)), text),
            Err(e) => {
                tracing::warn!(path = %path.to_string_lossy(), error = %e, "mouse and keyboard: bindings file not read, the original defaults used");
                (Some(std::path::PathBuf::from(&path)), DEFAULT_BINDINGS.to_owned())
            }
        },
        None => bindings_places()
            .into_iter()
            .find(|f| f.is_file())
            .and_then(|file| std::fs::read_to_string(&file).ok().map(|text| (Some(file), text)))
            .unwrap_or_else(|| (profile_bindings(), DEFAULT_BINDINGS.to_owned())),
    };
    let from = file.as_ref().filter(|f| f.is_file()).map_or("the defaults".to_owned(), |f| f.display().to_string());
    let bindings = match parse(&text) {
        Ok(b) => {
            tracing::info!(
                from,
                buttons = b.buttons.len(),
                bindings_only = *BINDINGS_ONLY,
                "mouse and keyboard: key bindings"
            );
            b
        }
        Err(e) => {
            tracing::warn!(
                from,
                error = e,
                "mouse and keyboard: a binding is wrong, the original defaults used"
            );
            parse(DEFAULT_BINDINGS).unwrap_or(Bindings {
                buttons: Vec::new(),
                axes: Default::default(),
            })
        }
    };
    RwLock::new(Loaded { bindings, file, text })
});

fn bindings() -> std::sync::RwLockReadGuard<'static, Loaded> {
    BINDINGS.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The rows of the F10 CONTROLES tab: the file's name for each control and
/// the menu's label for it, in the menu's order.
pub const CONTROLS: [(&str, &str); 24] = [
    ("MoveUp", "Andar para frente"),
    ("MoveDown", "Andar para trás"),
    ("MoveLeft", "Andar para a esquerda"),
    ("MoveRight", "Andar para a direita"),
    ("RT", "Atirar / acelerar (RT)"),
    ("LT", "Mirar / frear (LT)"),
    ("A", "Correr / confirmar (A)"),
    ("B", "Recarregar / voltar (B)"),
    ("X", "Pular / corpo a corpo (X)"),
    ("Y", "Entrar no veículo (Y)"),
    ("LB", "Roda de armas (LB)"),
    ("RB", "Cobertura (RB)"),
    ("LS", "Agachar / buzina (LS)"),
    ("RS", "Olhar para trás (RS)"),
    ("Menu", "Pausa / menu (Start)"),
    ("View", "Câmera / mapa (Back)"),
    ("DpadUp", "Celular (D-pad cima)"),
    ("DpadDown", "D-pad baixo"),
    ("DpadLeft", "D-pad esquerda"),
    ("DpadRight", "Interagir (D-pad direita)"),
    ("LookUp", "Olhar para cima (teclado)"),
    ("LookDown", "Olhar para baixo (teclado)"),
    ("LookLeft", "Olhar para a esquerda (teclado)"),
    ("LookRight", "Olhar para a direita (teclado)"),
];

/// The name `bindings.ini` uses for key `vk` (the inverse of [`key`]).
pub fn key_name(vk: u8) -> String {
    match vk {
        b'A'..=b'Z' | b'0'..=b'9' => (vk as char).to_string(),
        1 => "Mouse1".into(),
        2 => "Mouse2".into(),
        4 => "Mouse3".into(),
        5 => "Mouse4".into(),
        6 => "Mouse5".into(),
        0x0E => "WheelUp".into(),
        0x0F => "WheelDown".into(),
        8 => "Backspace".into(),
        9 => "Tab".into(),
        13 => "Enter".into(),
        16 | 0xA0 | 0xA1 => "Shift".into(),
        17 | 0xA2 | 0xA3 => "Ctrl".into(),
        18 | 0xA4 | 0xA5 => "Alt".into(),
        27 => "Esc".into(),
        32 => "Space".into(),
        37 => "Left".into(),
        38 => "Up".into(),
        39 => "Right".into(),
        40 => "Down".into(),
        _ => format!("0x{vk:02X}"),
    }
}

/// The value of control `name` in the file (its keys), `None` if unbound.
fn file_value(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.split('#').next().unwrap_or("");
        let (k, v) = line.split_once('=')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned()).filter(|v| !v.is_empty())
    })
}

/// The keys of control `name` as the menu shows them ("W", "Shift, Enter").
pub fn binding_text(name: &str) -> Option<String> {
    let b = bindings();
    let value = file_value(&b.text, name)?;
    Some(value.split(',').map(|k| key(k).map_or_else(|| k.trim().to_owned(), key_name)).collect::<Vec<_>>().join(", "))
}

/// `text` with control `name` set to `value` (`None`: the line dropped).
fn with_value(text: &str, name: &str, value: Option<&str>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut done = false;
    for line in text.lines() {
        let body = line.split('#').next().unwrap_or("");
        if let Some((k, _)) = body.split_once('=')
            && k.trim().eq_ignore_ascii_case(name)
        {
            if !done && let Some(v) = value {
                out.push(format!("{name} = {v}"));
            }
            done = true;
            continue;
        }
        out.push(line.to_owned());
    }
    if !done && let Some(v) = value {
        out.push(format!("{name} = {v}"));
    }
    let mut s = out.join("\r\n");
    s.push_str("\r\n");
    s
}

/// Puts `text` in force and in its file. A wrong text changes nothing.
fn put_in_force(text: String) -> Result<(), String> {
    let parsed = parse(&text)?;
    let mut b = BINDINGS.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let saved = match &b.file {
        Some(f) => {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::write(f, &text).map(|()| f.display().to_string()).map_err(|e| e.to_string())
        }
        None => Err("no file to keep them in (the profile folder is not known)".to_owned()),
    };
    match &saved {
        Ok(f) => tracing::info!(file = f, "mouse and keyboard: bindings changed in the menu, written"),
        Err(e) => tracing::warn!(error = e, "mouse and keyboard: bindings changed in the menu for this run only"),
    }
    b.bindings = parsed;
    b.text = text;
    saved.map(|_| ())
}

/// Control `name` driven by key `vk` alone, or by `vk` too (`add`); at once and in the file.
pub fn rebind(name: &str, vk: u8, add: bool) -> Result<(), String> {
    let text = bindings().text.clone();
    let mut keys: Vec<String> = if add {
        file_value(&text, name).map(|v| v.split(',').map(|k| k.trim().to_owned()).collect()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let new = key_name(vk);
    if !keys.iter().any(|k| key(k) == Some(vk) || k.eq_ignore_ascii_case(&new)) {
        keys.push(new);
    }
    put_in_force(with_value(&text, name, Some(&keys.join(", "))))
}

/// Control `name` with no key.
pub fn unbind(name: &str) -> Result<(), String> {
    let text = bindings().text.clone();
    put_in_force(with_value(&text, name, None))
}

/// Every control back to the original keys.
pub fn reset_bindings() -> Result<(), String> {
    put_in_force(DEFAULT_BINDINGS.replace('\n', "\r\n"))
}

/// The keys bound to each gamepad control, first choice first, for the keyboard
/// prompts (`rockstche_game::prompts::use_bound_keys`); `None` while mouse and keyboard
/// is off. The right stick is the mouse, so a look way without a key has none.
/// Ported from the original port (`mnk::prompt_keys`).
pub fn prompt_keys() -> Option<Vec<(PadControl, Vec<u8>)>> {
    enabled().then(|| bound_controls(&bindings().bindings))
}

/// [`prompt_keys`] for one set of bindings.
fn bound_controls(b: &Bindings) -> Vec<(PadControl, Vec<u8>)> {
    const BUTTON_CONTROLS: [(u32, PadControl); 14] = [
        (A, PadControl::A),
        (B, PadControl::B),
        (X, PadControl::X),
        (Y, PadControl::Y),
        (LEFT_SHOULDER, PadControl::LeftShoulder),
        (RIGHT_SHOULDER, PadControl::RightShoulder),
        (LEFT_STICK, PadControl::LeftStick),
        (RIGHT_STICK, PadControl::RightStick),
        (MENU, PadControl::Menu),
        (VIEW, PadControl::View),
        (UP, PadControl::Up),
        (DOWN, PadControl::Down),
        (LEFT, PadControl::Left),
        (RIGHT, PadControl::Right),
    ];
    // In `AXES`' order.
    const AXIS_CONTROLS: [PadControl; 10] = [
        PadControl::LeftTrigger,
        PadControl::RightTrigger,
        PadControl::LeftStickLeft,
        PadControl::LeftStickRight,
        PadControl::LeftStickDown,
        PadControl::LeftStickUp,
        PadControl::RightStickLeft,
        PadControl::RightStickRight,
        PadControl::RightStickDown,
        PadControl::RightStickUp,
    ];
    let buttons = BUTTON_CONTROLS.iter().map(|&(bit, control)| {
        let keys = b
            .buttons
            .iter()
            .filter(|&&(_, on)| on == bit)
            .map(|&(key, _)| key);
        (control, keys.collect())
    });
    let axes = AXIS_CONTROLS
        .iter()
        .zip(&b.axes)
        .enumerate()
        .filter(|(i, (_, keys))| *i < 6 || !keys.is_empty())
        .map(|(_, (&control, keys))| (control, keys.clone()));
    buttons.chain(axes).collect()
}

/// For the keyboard prompts: the letter the player's layout prints where the US
/// layout has each of A to Z (Z for W on AZERTY). From the original port.
pub fn printed_letters() -> [u8; 26] {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MAPVK_VSC_TO_VK, MapVirtualKeyExW,
    };
    // SAFETY: plain queries of the calling thread's layout; no pointers.
    let layout = unsafe { GetKeyboardLayout(0) };
    std::array::from_fn(|i| {
        letter_in_layout(b'A' + i as u8, |scan| unsafe {
            MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK, layout)
        })
    })
}

/// The pad from `bindings.ini` alone (`ROCKSTCHE_BINDINGS_ONLY=1`). Driving, MoveUp
/// and MoveDown also press the right and left triggers.
fn bound_only_pad(keys: &[KeyState], b: &Bindings, driving: bool) -> PadState {
    let held = |vk: u8| {
        keys.iter()
            .any(|k| binding_held(vk, k))
    };
    let axis = |i: usize| -> f32 {
        if b.axes[i].iter().any(|&vk| held(vk)) {
            1.0
        } else {
            0.0
        }
    };
    let buttons = b
        .buttons
        .iter()
        .fold(0, |all, &(vk, bit)| if held(vk) { all | bit } else { all });
    let (lt, rt, left_x, up, down) = (axis(0), axis(1), axis(3) - axis(2), axis(5), axis(4));
    let (left_trigger, right_trigger, left_y) = if driving {
        (lt.max(down), rt.max(up), 0.0)
    } else {
        (lt, rt, up - down)
    };
    PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x,
        left_y,
        right_x: axis(7) - axis(6),
        right_y: axis(9) - axis(8),
    }
}

/// The keys' pad: the table, and the file's buttons, a key the file binds
/// driving only that. Driving: W and S are the triggers, Shift and Ctrl
/// pitch (the table's stick clicks on them are off).
fn stand_in_pad(keys: &[KeyState], seat: VehicleSeat) -> PadState {
    let loaded = bindings();
    let b = &loaded.bindings;
    let driving = seat == VehicleSeat::Driver;
    if *BINDINGS_ONLY {
        return bound_only_pad(keys, b, driving);
    }
    let on_key = |vk: u8| -> f32 {
        if keys.iter().any(|k| pad_key(k) == vk) {
            1.0
        } else {
            0.0
        }
    };
    let rebound = |vk: u8| b.buttons.iter().any(|&(key, _)| same_key(key, vk));
    let on = |vk: u8| if rebound(vk) { 0.0 } else { on_key(vk) };
    let buttons = FALLBACK_BUTTONS
        .iter()
        .filter(|&&(vk, _)| {
            !(driving && matches!(vk, 0xA0..=0xA3)) && !rebound(vk) && on_key(vk) != 0.0
        })
        .fold(0, |all, (_, bit)| all | bit);
    let buttons = b.buttons.iter().fold(buttons, |all, &(vk, bit)| {
        if keys
            .iter()
            .any(|k| binding_held(vk, k))
        {
            all | bit
        } else {
            all
        }
    });
    let (left_trigger, right_trigger, left_y) = if driving {
        (
            on(KEY_LT).max(on(KEY_MOVE_DOWN)),
            on(KEY_RT).max(on(KEY_MOVE_UP)),
            on_key(0xA0) - on_key(0xA2),
        )
    } else {
        (on(KEY_LT), on(KEY_RT), on(KEY_MOVE_UP) - on(KEY_MOVE_DOWN))
    };
    PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x: on(KEY_MOVE_RIGHT) - on(KEY_MOVE_LEFT),
        left_y,
        right_x: on(KEY_LOOK_RIGHT) - on(KEY_LOOK_LEFT),
        right_y: on(KEY_LOOK_UP) - on(KEY_LOOK_DOWN),
    }
}

// ---------------------------------------------------------------------------
// The mouse.
// ---------------------------------------------------------------------------

static GAME_HWND: AtomicUsize = AtomicUsize::new(0);
static RAW_DX: AtomicI32 = AtomicI32::new(0);
static RAW_DY: AtomicI32 = AtomicI32::new(0);
static CAPTURED: AtomicBool = AtomicBool::new(false);
/// The player has not let the mouse go with F6.
static USER_WANTS: AtomicBool = AtomicBool::new(true);
/// The mouse buttons the window's messages have seen down (bit = virtual key 1, 2, 4).
static LATCHED: AtomicU32 = AtomicU32::new(0);
/// Buttons held when the mouse was taken: not given to the title until let go.
static SWALLOWED: AtomicU32 = AtomicU32::new(0);
/// The block and time of the last delta handed out, and the delta: both of
/// the title's look cameras may ask within one frame.
static BLEND_LATCH: Mutex<(usize, u64, i32, i32)> = Mutex::new((0, 0, 0, 0));
/// The weapon wheel's stick, from the mouse, and whether the wheel was open.
static WHEEL: Mutex<(f32, f32, bool)> = Mutex::new((0.0, 0.0, false));

pub fn mouse_captured() -> bool {
    CAPTURED.load(Ordering::Relaxed)
}

/// The mouse's motion since the last call, for the look hook; repeated for
/// the second camera that asks within 1.5 ms.
pub fn take_mouse_delta_for_block(block: usize) -> (i32, i32) {
    if !mouse_captured() {
        RAW_DX.store(0, Ordering::Relaxed);
        RAW_DY.store(0, Ordering::Relaxed);
        return (0, 0);
    }
    let now = now_us();
    let mut latch = lock(&BLEND_LATCH);
    let (last_block, last_us, last_dx, last_dy) = *latch;
    if block != 0 && last_block != 0 && block != last_block && now.saturating_sub(last_us) < 1_500 {
        return (last_dx, last_dy);
    }
    let dx = RAW_DX.swap(0, Ordering::AcqRel);
    let dy = RAW_DY.swap(0, Ordering::AcqRel);
    *latch = (block, now, dx, dy);
    (dx, dy)
}

/// Asks for raw mouse input on the title's window (its own thread).
pub(crate) fn register_raw_mouse(hwnd: HWND) {
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RegisterRawInputDevices};
    if !native_mouse_allowed() || hwnd.is_null() {
        return;
    }
    // SAFETY: a plain query.
    if !unsafe { wm::GetParent(hwnd) }.is_null() {
        return;
    }
    GAME_HWND.store(hwnd as usize, Ordering::Relaxed);
    let rid = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: 0,
        hwndTarget: hwnd,
    };
    // SAFETY: one valid entry for `hwnd`.
    if unsafe { RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        tracing::warn!(error = %std::io::Error::last_os_error(), "mouse and keyboard: RegisterRawInputDevices failed");
    } else {
        tracing::info!("mouse and keyboard: raw mouse input on the title's window");
    }
}

/// `WM_INPUT`: the mouse's motion, while captured.
pub(crate) fn on_raw_input(lparam: isize) {
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTHEADER, RID_INPUT,
        RIM_TYPEMOUSE,
    };
    let mut buf = [0u64; 8];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: a buffer large enough for a mouse's `RAWINPUT` (48 bytes).
    let read = unsafe {
        GetRawInputData(
            lparam as HRAWINPUT,
            RID_INPUT,
            buf.as_mut_ptr().cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || (read as usize) < size_of::<RAWINPUTHEADER>() {
        return;
    }
    // SAFETY: 8-byte aligned, holds at least the header.
    let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };
    if raw.header.dwType != RIM_TYPEMOUSE {
        return;
    }
    // SAFETY: a mouse's data.
    let mouse = unsafe { &raw.data.mouse };
    // Absolute pointers (tablets, remote desktop) give positions, not motion: left out.
    if (mouse.usFlags & MOUSE_MOVE_ABSOLUTE) == 0 {
        RAW_DX.fetch_add(mouse.lLastX, Ordering::Relaxed);
        RAW_DY.fetch_add(mouse.lLastY, Ordering::Relaxed);
    }
}

/// Keeps the cursor inside the window's client area (1 px in).
pub(crate) fn refresh_cursor_clip(hwnd: HWND) {
    if !mouse_captured() || hwnd.is_null() {
        return;
    }
    let mut rect = RECT::default();
    // SAFETY: plain queries on a live window.
    unsafe {
        if wm::GetClientRect(hwnd, &mut rect) == 0 {
            return;
        }
        let mut tl = POINT {
            x: rect.left,
            y: rect.top,
        };
        let mut br = POINT {
            x: rect.right,
            y: rect.bottom,
        };
        if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 {
            return;
        }
        if br.x - tl.x > 4 && br.y - tl.y > 4 {
            tl.x += 1;
            tl.y += 1;
            br.x -= 1;
            br.y -= 1;
        }
        wm::ClipCursor(&RECT {
            left: tl.x,
            top: tl.y,
            right: br.x,
            bottom: br.y,
        });
    }
}

/// Asks the window's thread to set its cursor again (hidden while captured).
fn notify_window_cursor(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    // SAFETY: a posted message to a window of ours.
    unsafe {
        wm::PostMessageW(
            hwnd,
            wm::WM_SETCURSOR,
            hwnd as usize,
            (wm::HTCLIENT as isize) | ((wm::WM_MOUSEMOVE as isize) << 16),
        );
    }
}

/// Takes the mouse or lets it go.
fn apply_capture(capture: bool) {
    let capture = capture && native_mouse_enabled();
    if CAPTURED.swap(capture, Ordering::SeqCst) == capture {
        return;
    }
    RAW_DX.store(0, Ordering::Relaxed);
    RAW_DY.store(0, Ordering::Relaxed);
    let hwnd = GAME_HWND.load(Ordering::Relaxed) as HWND;
    if capture {
        // Buttons already down (the click that took it) stay the player's own.
        SWALLOWED.store(LATCHED.load(Ordering::Relaxed), Ordering::Relaxed);
        refresh_cursor_clip(hwnd);
        tracing::info!("mouse and keyboard: mouse captured");
    } else {
        SWALLOWED.store(0, Ordering::Relaxed);
        // SAFETY: lets the cursor go.
        unsafe { wm::ClipCursor(std::ptr::null()) };
        tracing::info!(
            cause = mousehook::menu_or_paused_cause(),
            "mouse and keyboard: mouse let go"
        );
    }
    notify_window_cursor(hwnd);
}

fn focused() -> bool {
    let hwnd = GAME_HWND.load(Ordering::Relaxed);
    // SAFETY: a plain query.
    hwnd != 0 && unsafe { wm::GetForegroundWindow() } as usize == hwnd
}

/// The window's mouse button messages (the title's thread). Returns true
/// for a click the title is not to see: the one that takes the mouse back.
pub(crate) fn on_button(message: u32) -> bool {
    let (bit, down) = match message {
        wm::WM_LBUTTONDOWN => (1 << 1, true),
        wm::WM_LBUTTONUP => (1 << 1, false),
        wm::WM_RBUTTONDOWN => (1 << 2, true),
        wm::WM_RBUTTONUP => (1 << 2, false),
        wm::WM_MBUTTONDOWN => (1 << 4, true),
        wm::WM_MBUTTONUP => (1 << 4, false),
        _ => return false,
    };
    if down {
        LATCHED.fetch_or(bit, Ordering::Relaxed);
    } else {
        LATCHED.fetch_and(!bit, Ordering::Relaxed);
        SWALLOWED.fetch_and(!bit, Ordering::Relaxed);
    }
    // A left click in the window while the player let the mouse go takes it back.
    if message == wm::WM_LBUTTONDOWN && !mouse_captured() && !USER_WANTS.load(Ordering::Relaxed) {
        USER_WANTS.store(true, Ordering::Relaxed);
        return true;
    }
    false
}

/// The window lost the focus: no button-up messages are coming.
pub(crate) fn on_focus_lost() {
    LATCHED.store(0, Ordering::Relaxed);
    apply_capture(false);
}

/// F6: let the mouse go, or take it back.
pub(crate) fn toggle_capture() {
    let wants = !USER_WANTS.load(Ordering::Relaxed);
    USER_WANTS.store(wants, Ordering::Relaxed);
    tracing::info!(wants, "mouse and keyboard: F6");
}

/// The mouse buttons as the pad, by seat, and the weapon wheel's stick.
fn mouse_pad(seat: VehicleSeat) -> PadState {
    let mut pad = PadState::default();
    let wheel = mouse_captured() && mousehook::is_radial_wheel_active();
    {
        let mut w = lock(&WHEEL);
        if wheel {
            let (dx, dy) = (
                RAW_DX.swap(0, Ordering::AcqRel),
                RAW_DY.swap(0, Ordering::AcqRel),
            );
            let (mut x, mut y) = (w.0 + dx as f32 * *WHEEL_SENS * mouse_scale(3), w.1 - dy as f32 * *WHEEL_SENS * mouse_scale(3));
            let len = (x * x + y * y).sqrt();
            if len > 1.0 {
                (x, y) = (x / len, y / len);
            }
            *w = (x, y, true);
            if len >= WHEEL_DEADZONE {
                // Pushed all the way toward the sector.
                (pad.right_x, pad.right_y) = (x / len, y / len);
            }
        } else if w.2 {
            // The wheel closed: what the mouse did on it does not turn the camera.
            *w = (0.0, 0.0, false);
            RAW_DX.store(0, Ordering::Relaxed);
            RAW_DY.store(0, Ordering::Relaxed);
        }
    }
    if !mouse_captured() {
        return pad;
    }
    let held = LATCHED.load(Ordering::Relaxed) & !SWALLOWED.load(Ordering::Relaxed);
    let (lmb, rmb, mmb) = (held & 1 << 1 != 0, held & 1 << 2 != 0, held & 1 << 4 != 0);
    if mmb {
        pad.buttons |= RIGHT_STICK;
    }
    if seat == VehicleSeat::Driver {
        if !wheel {
            if rmb {
                pad.buttons |= LEFT_SHOULDER;
            }
            if lmb {
                pad.buttons |= RIGHT_SHOULDER;
            }
        }
    } else {
        pad.left_trigger = if rmb { 1.0 } else { 0.0 };
        pad.right_trigger = if lmb { 1.0 } else { 0.0 };
    }
    pad
}

/// One poll's stand-in pad from the keys and the mouse; also takes the mouse
/// or lets it go for what is on the screen.
pub(super) fn pad(keys: &[KeyState]) -> PadState {
    let in_menu = mousehook::is_menu_or_paused() || crate::settings::is_open();
    apply_capture(USER_WANTS.load(Ordering::Relaxed) && focused() && !in_menu);
    let seat = mousehook::vehicle_seat();
    let k = stand_in_pad(keys, seat);
    let m = mouse_pad(seat);
    let further = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
    PadState {
        buttons: k.buttons | m.buttons,
        left_trigger: further(k.left_trigger, m.left_trigger),
        right_trigger: further(k.right_trigger, m.right_trigger),
        left_x: k.left_x,
        left_y: k.left_y,
        right_x: further(k.right_x, m.right_x),
        right_y: further(k.right_y, m.right_y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_with_a_byte_order_mark_are_read() {
        let with = format!("\u{feff}{DEFAULT_BINDINGS}");
        let a = parse(&with).expect("read with a byte-order mark");
        let b = parse(DEFAULT_BINDINGS).expect("the defaults");
        assert_eq!(a.buttons.len(), b.buttons.len());
    }

    fn held(vks: &[u8]) -> Vec<KeyState> {
        vks.iter()
            .map(|&vk| KeyState {
                virtual_key: vk,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn mnk_default_file_parses() {
        let b = parse(DEFAULT_BINDINGS).unwrap();
        assert!(b.buttons.contains(&(0x20, X)));
        assert_eq!(b.axes[5], vec![b'W']);
    }

    #[test]
    fn a_bound_key_drives_only_its_binding() {
        // Space is A in the table and X in the file: X alone.
        let pad = stand_in_pad(&held(&[0x20]), VehicleSeat::None);
        assert_eq!(pad.buttons, X);
    }

    #[test]
    fn azerty_keys_match_bindings_by_place_only() {
        let key = |scan_code, vk: u8| KeyState { scan_code, virtual_key: vk, ..Default::default() };
        // AZERTY: printed Q at the US A place, printed A at the US Q place.
        assert!(binding_held(b'A', &key(0x1E, b'Q')));
        assert!(!binding_held(b'Q', &key(0x1E, b'Q')));
        assert!(binding_held(b'Q', &key(0x10, b'A')));
        // A letter outside the places goes by what the layout prints; Shift either side.
        assert!(binding_held(b'M', &key(0x27, b'M')));
        assert!(binding_held(0x10, &key(0x2A, 0xA0)));
    }

    #[test]
    fn driving_w_is_the_throttle() {
        let w = [KeyState {
            scan_code: 0x11,
            virtual_key: b'W',
            ..Default::default()
        }];
        let on_foot = stand_in_pad(&w, VehicleSeat::None);
        assert_eq!((on_foot.left_y, on_foot.right_trigger), (1.0, 0.0));
        let driving = stand_in_pad(&w, VehicleSeat::Driver);
        assert_eq!((driving.left_y, driving.right_trigger), (0.0, 1.0));
    }
}
