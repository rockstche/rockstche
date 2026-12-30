//! The F10 settings: what they show, how they are drawn, and what lies
//! under the pointer. What a setting means and does is the owner's.

use crate::canvas::Picture;
use crate::geometry::{Point, Size};

pub use crate::pad::PadLook;

mod draw;
mod layout;
#[cfg(test)]
mod tests;

/// The grid the menu is laid out on. A window is as large as its grid; a full
/// page covers the picture and has its grid in the middle.
pub const fn size(window: bool) -> Size {
    if window { Size::new(1016.0, 1080.0) } else { Size::new(1920.0, 1080.0) }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsView {
    /// A window over the game instead of a full page: without the description
    /// beside the rows, and the values take the rows' place while one is chosen.
    pub window: bool,
    /// The menu's name, then the brand's in its colour.
    pub title: String,
    pub brand: String,
    /// The small line in the corner: the version and the menu's key.
    pub corner: String,
    pub tabs: Vec<String>,
    pub tab: usize,
    pub rows: Vec<Row>,
    /// The index in `rows` of the selected setting.
    pub selected: usize,
    /// How far the list is scrolled, in the grid's units.
    pub scroll: f32,
    /// "3 / 14": the selected setting among the tab's.
    pub count: String,
    pub info: Info,
    /// What the selected setting can be.
    pub values: Values,
    /// The mark of the value in use: "IN USE".
    pub in_use: String,
    /// What just happened: "Upscaling mode: Balanced".
    pub status: Option<Status>,
    /// What the keyboard does here, in one line.
    pub keys: String,
    /// What the controller does here, also for the pointer to press.
    pub buttons: Vec<PadHint>,
    /// Whose controller the buttons are drawn as.
    pub pad: PadLook,
    /// A question that has to be answered first.
    pub dialog: Option<Dialog>,
    /// What the pointer is on, to light it.
    pub hover: Option<Target>,
}

/// The values the selected setting can have, beside the rows on a page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Values {
    pub names: Vec<String>,
    /// The one that counts now.
    pub in_use: Option<usize>,
    /// The one Enter would use, while one is chosen.
    pub marked: Option<usize>,
}

/// A controller button (numbered as [`crate::pad`] has them) and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PadHint {
    pub button: u8,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dialog {
    pub title: String,
    pub text: String,
    pub buttons: Vec<PadHint>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// `major` starts a part of the page, with a line above.
    Heading { title: String, note: Option<String>, major: bool },
    Setting(Setting),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Setting {
    pub label: String,
    pub control: Control,
    /// The words beside a switch ("Yes"), or in the place of a controller's
    /// buttons while it has none or listens.
    pub word: String,
    /// Differs from its default.
    pub changed: bool,
    /// "Next start", "Environment".
    pub tag: Option<Tag>,
}

/// A short note beside a setting's label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub text: String,
    /// It does not count yet, or not as it says: in the warning colour.
    pub warn: bool,
}

impl From<&str> for Tag {
    fn from(text: &str) -> Self {
        Tag { text: text.into(), warn: false }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Stepper { value: String, index: usize, count: usize },
    Switch(bool),
    Slider { value: String, fraction: f32 },
    Key { text: String, listening: bool },
    /// The controller buttons an action is on, as pictures (numbered as
    /// [`crate::pad`] has them), pressed to bind another: like [`Control::Key`].
    Pad { buttons: Vec<u8>, look: PadLook, listening: bool },
    Button(String),
    /// Shown, not changeable here.
    Fixed(String),
}

impl Default for Control {
    fn default() -> Self {
        Self::Fixed(String::new())
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Info {
    pub title: String,
    /// What to do about a choice that does not work, above the description.
    pub notice: Option<String>,
    pub about: String,
    /// "Applies" "Now", "Default" "On".
    pub facts: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    /// Something went wrong.
    pub problem: bool,
}

/// What the pointer is on. Rows are indices in [`SettingsView::rows`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Tab(usize),
    Close,
    /// A setting's row, beside its control.
    Row(usize),
    Previous(usize),
    Next(usize),
    Switch(usize),
    /// A slider, and the fraction the pointer means.
    Slider(usize, f32),
    /// A key binding or a button.
    Press(usize),
    /// One of [`SettingsView::values`].
    Value(usize),
    /// One of the buttons at the bottom, or of the question.
    Button(usize),
    /// The scroll bar, and the scroll the pointer means.
    Scrollbar(f32),
}

impl SettingsView {
    /// Draws it over `area`, `scale` pixels to the grid's unit. A window's
    /// area is its own size; a page's is the whole picture's.
    pub fn draw(&self, scale: f32, area: Size) -> Picture {
        draw::panel(self, scale, area)
    }

    /// What is at `at`, in the grid's units.
    pub fn target(&self, at: Point) -> Option<Target> {
        layout::target(self, at)
    }

    /// The fraction a pointer at `at` means on the slider of `row`, also
    /// when it has left the row during a drag.
    pub fn slider_fraction(&self, row: usize, at: Point) -> f32 {
        match self.rows.get(row) {
            Some(Row::Setting(setting)) if matches!(setting.control, Control::Slider { .. }) => {
                layout::fraction(layout::control_rect(setting, at.y), at.x)
            }
            _ => 0.0,
        }
    }

    /// The scroll a pointer at `at` means while the scroll bar is dragged.
    pub fn scroll_at(&self, at: Point) -> f32 {
        layout::List::new(self).scroll_at(at)
    }

    /// The furthest the list scrolls.
    pub fn scroll_most(&self) -> f32 {
        layout::List::new(self).most
    }

    /// The scroll nearest to the present one that shows `row` whole, with
    /// its heading when it is the first under one.
    pub fn scroll_to(&self, row: usize) -> f32 {
        layout::List::new(self).scroll_to(row)
    }
}
