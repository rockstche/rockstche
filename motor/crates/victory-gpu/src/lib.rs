//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

/// The in-game F1 settings menu is open (the title then gets no keyboard
/// or mouse input).
static MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the in-game F1 settings menu is open.
pub fn menu_open() -> bool {
    MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn set_menu_open(open: bool) {
    MENU_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
}

/// PC keyboard: whether the player is taken to be driving (W gas, S reverse),
/// and when that last changed (ms since the first change, plus one; 0 never),
/// for the short notice on the picture.
static VEHICLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static VEHICLE_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static VEHICLE_CLOCK: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

/// The keyboard's vehicle mode changed (input side tells the picture side).
pub fn set_vehicle_mode(driving: bool) {
    VEHICLE.store(driving, std::sync::atomic::Ordering::Relaxed);
    VEHICLE_AT.store(VEHICLE_CLOCK.elapsed().as_millis() as u64 + 1, std::sync::atomic::Ordering::Relaxed);
}

/// The vehicle mode, if it changed within the last `ms` milliseconds.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn vehicle_notice(ms: u64) -> Option<bool> {
    let at = VEHICLE_AT.load(std::sync::atomic::Ordering::Relaxed);
    let now = VEHICLE_CLOCK.elapsed().as_millis() as u64 + 1;
    (at != 0 && now.saturating_sub(at) < ms).then(|| VEHICLE.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(all(test, windows))]
mod agility;
mod tally;
#[cfg(windows)]
mod ambient;
#[cfg(windows)]
mod lightprobe;
#[cfg(windows)]
mod texlate;
#[cfg(windows)]
mod texstore;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
#[cfg(windows)]
mod compose;
pub mod console;
mod wc;
#[cfg(windows)]
mod census;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
#[cfg(windows)]
mod cores;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
mod draw;
pub mod dxgi;
#[cfg(windows)]
pub mod external;
pub mod fence;
pub mod frame;
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
#[cfg(windows)]
mod framegen;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
#[cfg(windows)]
mod port;
#[cfg(windows)]
mod port_cbv;
#[cfg(windows)]
pub mod port_descriptors;
#[cfg(windows)]
mod port_journal;
#[cfg(windows)]
mod land;
pub mod list;
pub mod object;
pub mod pipeline;
#[cfg(windows)]
mod picked;
#[cfg(windows)]
pub(crate) mod phase2_prof;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod primitive;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod sampler;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod memory;
#[cfg(windows)]
mod shadow;
#[cfg(windows)]
mod tiles;
pub mod signature;
mod switch;
#[cfg(all(windows, feature = "diagnostics"))]
mod ab;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod texture;
pub mod timeline;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod texback;

#[cfg(windows)]
pub use host::{on_failure, world_entered};
#[cfg(windows)]
pub use memory::prepare_inputs;

/// Whether `switch` is on now, if it is one of those `VICTORY_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, feature = "diagnostics"))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}

/// Frames the title has begun (its frame waits that ended), for logs.
pub fn frames_begun() -> u64 {
    frame::current()
}
#[cfg(windows)]
pub use inplace::{title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view};
pub use wc::title_memory_protection;
#[cfg(windows)]
pub use watch::{
    kernel_writing, title_memory_allocated, title_memory_freed, title_memory_reading, title_memory_remapped,
    title_memory_remapping, title_memory_splitting, title_memory_unmapping, title_memory_written,
    writing as kernel_will_write, writing_with_aliases as kernel_wrote_plain,
};
