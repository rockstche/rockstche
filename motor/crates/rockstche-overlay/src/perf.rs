//! The F3 performance panel: simple, or with everything.

use crate::canvas::Picture;
use crate::geometry::Size;
use crate::{Limiter, Vram};

mod card;
mod font;
mod panel;
mod rows;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PerfView {
    /// The version of the program that runs.
    pub version: String,
    pub words: Words,
    /// The title's own frames a second, over the last second.
    pub fps: Option<f32>,
    pub frame_ms: Option<f32>,
    /// The last frames' times in milliseconds, oldest first.
    pub frames_ms: Vec<f32>,
    /// What reaches the screen while frame generation runs.
    pub frame_generation: Option<FrameGeneration>,
    /// The size rendered at and the size put out, while an upscaler runs.
    pub render: Option<([u32; 2], [u32; 2])>,
    pub lows: Option<Lows>,
    pub limiter: Option<Limiter>,
    pub cpu: Option<Cpu>,
    /// The graphics card's busy share of the last second.
    pub gpu_percent: Option<f32>,
    /// Everything else; `None` draws the simple panel.
    pub full: Option<Box<Full>>,
}

/// Gives a label, English, in the player's language.
#[derive(Clone, Copy)]
pub struct Words(pub fn(&'static str) -> &'static str);

impl Default for Words {
    fn default() -> Self {
        Self(|text| text)
    }
}

impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Words")
    }
}

/// A view is compared by its figures.
impl PartialEq for Words {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The last minute's slowest frames, as frame times.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lows {
    pub one_percent_ms: f32,
    pub tenth_percent_ms: f32,
    pub longest_ms: f32,
}

/// Counted from the presents and the frames the generator reports as shown.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameGeneration {
    pub backend: String,
    pub ratio: f32,
    pub fps: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Full {
    pub machine: Machine,
    /// Seconds since the program started.
    pub session: Option<u64>,
    pub copied_mb: Option<f32>,
    /// The program's own memory.
    pub ram: u64,
    pub vram: Option<Vram>,
    /// What holds the card's memory, in any order.
    pub memory: Vec<Share>,
    /// The PC's memory shared with the card: used and budget.
    pub shared: Option<(u64, u64)>,
    pub ray_tracing: RayTracing,
    /// The upscaler chosen, `None` for the title's own, and its version.
    pub upscaler: Option<String>,
    pub upscaler_version: Option<String>,
    /// What generates frames now: "FSR 2x".
    pub generator: Option<String>,
    /// The vendor's latency reduction, and whether it runs.
    pub latency: Option<(&'static str, bool)>,
    pub frame_warp: Option<FrameWarp>,
    pub pipelines: Pipelines,
}

/// The PC the game runs on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Machine {
    pub cpu: String,
    pub gpu: String,
    /// The memory installed, what of it all programs use, and that in percent.
    pub ram: u64,
    pub ram_used: u64,
    pub ram_load: u32,
}

/// A part of the card's memory with a name and a colour of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    pub name: &'static str,
    pub bytes: u64,
    pub colour: [u8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RayTracing {
    /// Structures were built in the last second.
    Runs,
    /// The title asks for none.
    Idle,
    #[default]
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cpu {
    /// Of all processors, in percent: this process and the whole PC.
    pub own: f32,
    pub pc: f32,
    /// Of one processor.
    pub busiest_thread: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FrameWarp {
    Active { input_age_ms: f32, gpu_ms: f32, degrees: f32 },
    /// "Ready", or why it does not run.
    Note { text: String, problem: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pipelines {
    pub ready: u64,
    pub making: u64,
    pub queued: u64,
}

impl PerfView {
    pub fn size(&self) -> Size {
        if self.full.is_none() {
            return card::SIZE;
        }
        let (width, height) = self.panel().size();
        Size::new(width as f32, height as f32)
    }

    /// `opacity` is the background's, in percent.
    pub fn draw(&self, scale: f32, opacity: u32) -> Picture {
        if self.full.is_none() {
            return card::draw(self, scale, opacity);
        }
        self.panel().draw(scale, opacity)
    }
}
