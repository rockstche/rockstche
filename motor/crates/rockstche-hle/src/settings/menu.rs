//! F10 owns input until the closing press has been handed back to GameInput.
//! Keyboard, pad and pointer all operate on the same selected catalog item.
//!
//! Enter, left or right open the list of the row's values, at the right: up
//! and down mark one, Enter uses it, Escape leaves without a change. So the
//! title only ever gets the value chosen.

mod catalog;
mod change;
mod controls;
mod framegen;
mod input;
mod mouse;
pub(crate) mod pointer;
mod view;

#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use rockstche_gpu::overlay;
use rockstche_overlay::{SettingsView, settings::{Status, Target}};

use super::{Opt, State};
use catalog::{Item, Tab};
use controls::Id;
pub use input::{input, input_with_keys};
pub(crate) use input::{input_with_pad_ids, suspend};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// F7 switches the `first_person` option even when the menu is closed.
pub const FIRST_PERSON: u32 = 0x200;
/// Keep each host slot and the selected HID input distinct from Escape
/// until we compute navigation edges. Only the closing sources get a hold.
pub(crate) const PAD_BACK: u32 = 0x400;
pub(crate) const BACK_PADS: usize = 5;
pub(crate) const SCRIPT_BACK: u32 = PAD_BACK << BACK_PADS;
pub(crate) const RESET: u32 = SCRIPT_BACK << 1;
/// Every option of the menu back to its default, asked first (R, the pad's X).
pub(crate) const RESTORE: u32 = RESET << 1;
const BACK_SOURCES: u32 = BACK | SCRIPT_BACK | (((1 << BACK_PADS) - 1) * PAD_BACK);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BackPads {
    pub held: u32,
    pub ids: [u64; BACK_PADS],
}

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);
/// Bound the wait for neutral input after closing (#1078, @oVolkra's #1118).
const SWALLOW_MAX: Duration = Duration::from_secs(2);

/// Listening for the controller button an action row is to be done with.
#[derive(Debug)]
struct PadRebind {
    /// The row: one of [`catalog::PAD_ACTIONS`].
    at: u8,
    /// Wait for the Enter/Cross press that started listening to be released first.
    wait_release: bool,
    /// Buttons already down then are not the player's next press.
    ignored: u16,
    /// With nothing pressed by then, listening ends ([`PAD_WAIT`]).
    deadline: Instant,
}

/// How long an action row listens for a button.
const PAD_WAIT: Duration = Duration::from_secs(5);
#[derive(Debug, Default)]
struct Rebind {
    control_idx: usize,
    /// Wait for the Enter/A press that started rebinding to be released first.
    wait_release: bool,
    /// A key already down when capture starts is not the player's next press.
    ignored: Vec<u8>,
    /// Bind a standalone Alt on release, once we know it wasn't Alt+Enter.
    pending_alt: Option<u8>,
}

struct CloseHold {
    /// Only closing buttons held continuously since close can outlast the deadline.
    sources: u32,
    deadline: Instant,
}

#[derive(Clone, Copy, Default)]
struct Position {
    // Row indices change when a dependent setting appears or disappears.
    item: Option<Item>,
    scroll: f32,
}

struct Pending {
    item: Item,
    // Always the underlying choice, even if its place in the list changes.
    index: usize,
    /// Saved by itself then. None waits for Enter ([`change::confirmed`]).
    due: Option<Instant>,
}

/// What the question on the page would put back to its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Restore {
    Options,
    /// The mouse and the keys (their tab).
    Keys,
    /// The controller's buttons (their tab).
    Buttons,
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    /// The rows' values are chosen in a list, as the module says. Without it (the tests of the steps) left and right change them at once.
    lists: bool,
    /// The value marked in the list of the selected row's.
    choosing: Option<usize>,
    question: Option<Restore>,
    page: usize,
    positions: [Position; Tab::ALL.len()],
    pending: Option<Pending>,
    rebind: Option<Rebind>,
    pad_rebind: Option<PadRebind>,
    /// The first-person choice that its key (F7) comes back to.
    first_person_view: Option<usize>,
    /// The pad's buttons held at this poll, before any remap: a bit each in the
    /// order remapping has.
    pad_buttons: u16,
    /// Whether controller buttons are drawn as a PlayStation pad's, as the
    /// button prompts show them.
    pad_look_ps: bool,
    armed: bool,
    held: u32,
    back_ids: [u64; BACK_PADS],
    repeat: Option<(u32, Instant)>,
    swallow: Option<CloseHold>,
    status: Option<Status>,
    hover: Option<Target>,
    drag: Option<mouse::Drag>,
    // The same rows as the picture under the pointer. Headings have no item.
    items: Vec<Option<Item>>,
    shown: Option<SettingsView>,
    reveal: bool,
    sampled: Option<Instant>,
    /// How each frame generator stands, sampled twice a second.
    frame_gen: rockstche_gpu::dlssfg::Live,
    /// Whether a PlayStation controller is connected (the DualSense tab).
    playstation: bool,
}

impl Menu {
    /// The player's: with the lists of values.
    pub(super) fn listed() -> Self {
        Self { lists: true, ..Self::default() }
    }

    fn selected(&self) -> Option<Item> {
        self.positions[self.page].item
    }

    fn shown_index(&self, item: Item) -> Option<usize> {
        self.pending.as_ref().filter(|p| p.item == item).map(|p| p.index)
    }

    /// The choice only shown so far: it is not saved before the player confirms it.
    fn unconfirmed(&self) -> Option<Item> {
        self.pending.as_ref().filter(|p| p.due.is_none()).map(|p| p.item)
    }

    /// Says how a change went, in the player's language. No words for one that
    /// went well show nothing.
    fn report(&mut self, result: Result<(), String>, success: &str) {
        let (text, problem) = match &result {
            Ok(()) => (success, false),
            Err(text) => (text.as_str(), true),
        };
        self.status = (!text.is_empty()).then(|| Status { text: rockstche_core::i18n::say(text).into(), problem });
    }

    fn leave(&mut self) {
        self.status = None;
        self.armed = false;
        self.drag = None;
        self.choosing = None;
        self.question = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Select(Item),
    Tab(usize),
    Step(i32),
    Press,
    Fraction(f32),
    Reset,
    Scroll(f32),
    Release,
    /// The list of the selected row's values, or what the row does if it has none.
    Open,
    Mark(usize),
    Use(usize),
    /// Out of the list without a change.
    Leave,
    /// Whether to put everything back to its default.
    Ask,
    Answer(bool),
    Close(u32),
}

fn act(s: &mut State, action: Action, now: Instant) -> bool {
    match action {
        Action::Close(sources) => {
            change::flush(s);
            input::close(s, sources, now);
        }
        Action::Tab(page) => {
            if s.menu.page == page {
                return false;
            }
            s.menu.leave();
            if !change::flush(s) {
                return true;
            }
            s.menu.page = page;
            s.menu.hover = None;
        }
        Action::Select(item) => {
            if s.menu.selected() == Some(item) {
                return false;
            }
            s.menu.leave();
            // A setting that only shows with the new choice must not be
            // edited when that choice was not saved.
            if !change::flush(s) {
                return true;
            }
            s.menu.positions[s.menu.page].item = Some(item);
        }
        Action::Scroll(to) => {
            let Some(view) = &s.menu.shown else { return false };
            let scroll = to.clamp(0.0, view.scroll_most());
            if scroll == view.scroll {
                return false;
            }
            s.menu.positions[s.menu.page].scroll = scroll;
            s.menu.hover = None;
        }
        Action::Open => {
            let Some(item) = s.menu.selected() else { return false };
            if !change::flush(s) {
                return true;
            }
            let Some(list) = change::list(s, item) else { return change::edit(s, item, Action::Press, now) };
            s.menu.leave();
            s.menu.choosing = Some(list.in_use.unwrap_or(0));
        }
        Action::Mark(at) => {
            if s.menu.choosing == Some(at) {
                return false;
            }
            s.menu.choosing = Some(at);
        }
        Action::Use(at) => {
            s.menu.leave();
            let Some(item) = s.menu.selected() else { return true };
            if let Some(list) = change::list(s, item) && at < list.picks.len() && list.in_use != Some(at) {
                change::commit(s, item, list.picks[at]);
            }
        }
        Action::Leave => s.menu.leave(),
        Action::Ask => {
            s.menu.leave();
            if !change::flush(s) {
                return true;
            }
            s.menu.question = Some(match Tab::ALL[s.menu.page] {
                Tab::Controls => Restore::Keys,
                Tab::Controller => Restore::Buttons,
                _ => Restore::Options,
            });
        }
        Action::Answer(yes) => {
            let asked = s.menu.question.take();
            if let Some(what) = asked.filter(|_| yes) {
                change::restore(s, what);
            }
        }
        Action::Release => {
            s.menu.drag = None;
            let waiting = s.menu.pending.is_some();
            change::flush(s);
            return waiting;
        }
        _ => {
            let Some(item) = s.menu.selected() else { return false };
            return change::edit(s, item, action, now);
        }
    }
    true
}

/// The shortcut always works for this session. An environment override
/// selects the starting size without changing the player's saved preference.
pub(crate) fn cycle_overlay() {
    use rockstche_gpu::overlay::perf::{self, Size};
    let mut guard = super::state();
    let flushed = guard.as_mut().is_some_and(change::flush);
    let next = Size::of(perf::size() as u32 + 1);
    perf::set_size(next);
    let Some(s) = guard.as_mut() else { return };
    if flushed && let Some(index) = s.opts.iter().position(|o| o.def.key == "perf_overlay" && o.env.is_none()) {
        // Off is the default. Saved as no choice, it leaves a profile that
        // versions without this setting can still select.
        change::change(s, index, (next != Size::Off).then_some(next as usize));
    }
    if s.menu.open {
        view::refresh(s, Instant::now(), true);
    }
}

fn output() -> (u32, u32) {
    super::RUN_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).size
}

fn option<'a>(s: &'a State, key: &str) -> Option<&'a Opt> {
    s.opts.iter().find(|o| o.def.key == key)
}

#[cfg(test)]
pub(super) fn go_to_row(key: &'static str) {
    let mut s = super::state();
    let s = s.as_mut().unwrap();
    // Left and right step the value, as with the lists of values turned off.
    s.menu.lists = false;
    tests::select(s, Item::Option(key));
}

/// The rows above the first key binding on the "Mouse and keyboard" tab, and
/// how many tabs it is from the first.
#[cfg(test)]
pub(crate) fn controls_tab() -> usize {
    Tab::ALL.iter().position(|&t| t == Tab::Controls).unwrap()
}

#[cfg(test)]
pub(crate) fn first_binding_row() -> usize {
    catalog::groups(Tab::Controls).iter().flat_map(|g| g.items)
        .position(|&item| item == Item::Control(Id::Bind(0))).unwrap()
}
