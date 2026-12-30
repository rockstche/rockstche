//! Where the menu's parts are, alike for drawing and for the pointer. The
//! unit is a page 1080 high. Rows stay in the list's own coordinates until
//! `List::visible_rows` places them.

use super::{Control, Row, Setting, SettingsView, Target};
use crate::text::{fit, line, measure, wrap, Face, TextStyle};
use crate::{Point, Rect};

pub(super) const LEFT: f32 = 28.0;
const TOP: f32 = 150.0;
pub(super) const LIST: Rect = Rect::new(LEFT, TOP, 960.0, 760.0);
/// The values and the description, on a full page.
const SIDE: Rect = Rect::new(1230.0, TOP, 640.0, 750.0);
pub(super) const TRACK: Rect = Rect::new(LIST.x + LIST.width + 2.0, TOP, 14.0, LIST.height);
pub(super) const ROW: f32 = 53.0;
pub(super) const SECTION: f32 = 44.0;
const SECTION_GAP: f32 = 30.0;
pub(super) const NOTE_LINE: f32 = 23.0;
/// Where a row's text starts and where its control ends.
pub(super) const LABEL_X: f32 = LEFT + 18.0;
pub(super) const CONTROL_RIGHT: f32 = LEFT + 960.0 - 18.0;

pub(super) const fn plain(size: f32) -> TextStyle {
    TextStyle::new(Face::Menu, size)
}

pub(super) const fn bold(size: f32) -> TextStyle {
    TextStyle::new(Face::MenuBold, size)
}

pub(super) const LABEL: TextStyle = plain(21.0);
pub(super) const TAG: TextStyle = bold(13.0);
pub(super) const NOTE: TextStyle = plain(17.0);
pub(super) const TITLE: TextStyle = bold(26.0);
pub(super) const BODY: TextStyle = plain(20.0);
pub(super) const PILL: TextStyle = bold(12.0);
pub(super) const ACTION: TextStyle = bold(20.0);

/// Where the content ends at the right.
pub(super) fn right(view: &SettingsView) -> f32 {
    if view.window { LIST.right() } else { 1880.0 }
}

/// The values take the rows' place: a window has no room beside them.
pub(super) fn choosing(view: &SettingsView) -> bool {
    view.window && view.values.marked.is_some()
}

pub(super) fn close(view: &SettingsView) -> Rect {
    Rect::new(right(view) - 24.0, 26.0, 24.0, 24.0)
}

pub(super) struct Tabs {
    pub style: TextStyle,
    pub places: Vec<Rect>,
    /// From a tab's edge to its name.
    pub inset: f32,
    /// LB and RB, at the ends of the one row a page has.
    pub pills: Option<[Rect; 2]>,
}

pub(super) fn tabs(view: &SettingsView) -> Tabs {
    if view.window {
        // Smaller than the page's, in as many rows as they need.
        let style = bold(15.0);
        let end = right(view);
        let (mut x, mut at) = (LEFT, 0);
        let mut places = Vec::with_capacity(view.tabs.len());
        for name in &view.tabs {
            let width = measure(name, style) + 20.0;
            if x > LEFT && x + width > end {
                (x, at) = (LEFT, at + 1);
            }
            places.push((x, at, width));
            x += width + 4.0;
        }
        let (top, step, height) = if at == 0 { (78.0, 0.0, 34.0) } else { (66.0, 27.0, 24.0) };
        let places = places.into_iter().map(|(x, at, w)| Rect::new(x, top + step * at as f32, w, height)).collect();
        return Tabs { style, places, inset: 10.0, pills: None };
    }
    let pill = |x: f32, name: &str| Rect::new(x, 85.0, measure(name, PILL) + 14.0, 20.0);
    let first = pill(LEFT, "LB");
    let mut x = first.right() + 14.0;
    // As large as lets every tab stand in the one row, 19 at most.
    let room = right(view) - 46.0 - x;
    let mut size = 19.0;
    let width = |name: &str, size: f32| measure(name, bold(size)) + size * 1.7;
    while size > 11.0 && view.tabs.iter().map(|t| width(t, size) + 6.0).sum::<f32>() > room {
        size -= 0.5;
    }
    let places = view.tabs.iter().map(|name| {
        let rect = Rect::new(x, 78.0, width(name, size), 34.0);
        x = rect.right() + 6.0;
        rect
    }).collect();
    Tabs { style: bold(size), places, inset: size * 0.85, pills: Some([first, pill(x + 8.0, "RB")]) }
}

pub(super) struct List {
    rows: Vec<Line>,
    pub most: f32,
    pub scroll: f32,
}

pub(super) struct Line {
    rect: Rect,
    reveal_from: usize,
    pub notes: Vec<String>,
}

impl List {
    pub fn new(view: &SettingsView) -> Self {
        let mut top = 0.0;
        let mut rows = Vec::with_capacity(view.rows.len());
        let mut reveal_from = 0;
        for (index, row) in view.rows.iter().enumerate() {
            // A section heading and its first group can be consecutive.
            if index > 0 && matches!(view.rows[index - 1], Row::Setting(_)) {
                reveal_from = index;
            }
            let mut notes = Vec::new();
            let height = match row {
                Row::Setting(_) => ROW,
                Row::Heading { note, .. } => {
                    if index > 0 {
                        top += SECTION_GAP;
                    }
                    let mut height = SECTION;
                    if let Some(note) = note {
                        notes = wrap(note, NOTE, LIST.width - 36.0, 8);
                        height += notes.len() as f32 * NOTE_LINE + 8.0;
                    }
                    height
                }
            };
            let rect = Rect::new(LIST.x, top, LIST.width, height);
            rows.push(Line { rect, reveal_from, notes });
            top = rect.bottom();
        }
        let most = (top - LIST.height).max(0.0);
        Self { rows, most, scroll: view.scroll.clamp(0.0, most) }
    }

    pub fn visible_rows(&self) -> impl Iterator<Item = (usize, Rect, &Line)> {
        self.rows.iter().enumerate()
            .skip_while(|(_, line)| line.rect.bottom() <= self.scroll)
            .take_while(|(_, line)| line.rect.y < self.scroll + LIST.height)
            .map(|(i, line)| (i, Rect { y: LIST.y + line.rect.y - self.scroll, ..line.rect }, line))
    }

    pub fn scroll_to(&self, index: usize) -> f32 {
        let Some(line) = self.rows.get(index) else { return self.scroll };
        if line.reveal_from == 0 {
            return 0.0;
        }
        let top = self.rows[line.reveal_from].rect.y;
        let bottom = line.rect.bottom() - LIST.height;
        self.scroll.min(top).max(bottom).clamp(0.0, self.most)
    }

    pub fn thumb(&self) -> Option<Rect> {
        if self.most <= 0.0 {
            return None;
        }
        let height = (TRACK.height * LIST.height / (LIST.height + self.most)).max(40.0);
        let y = TRACK.y + self.scroll / self.most * (TRACK.height - height);
        Some(Rect::new(TRACK.center().x - 2.0, y, 4.0, height))
    }

    pub fn scroll_at(&self, at: Point) -> f32 {
        let Some(thumb) = self.thumb() else { return 0.0 };
        let first = TRACK.y + thumb.height / 2.0;
        let last = TRACK.bottom() - thumb.height / 2.0;
        let fraction = (at.y - first) / (last - first);
        fraction.clamp(0.0, 1.0) * self.most
    }
}

/// How high a controller button's picture is in a row, and the room between two.
pub(super) const PAD_ICON: f32 = 32.0;
pub(super) const PAD_GAP: f32 = 6.0;
pub(super) const SWITCH_WIDTH: f32 = 62.0;
pub(super) const TRACK_WIDTH: f32 = 190.0;
/// The least room a value has, so that what stands beside it stays put.
const VALUE_LEAST: f32 = 62.0;

/// The room of a slider's value: one of two sizes, so the track does not move
/// while its value changes.
fn slider_value(value: &str) -> f32 {
    let width = measure(value, LABEL);
    if width <= VALUE_LEAST { VALUE_LEAST } else { width.max(112.0) }
}

pub(super) fn step_width(index: usize, count: usize) -> f32 {
    measure(&format!("{} / {count}", index + 1), LABEL).max(VALUE_LEAST)
}

/// The control itself, around the row's `middle`: a switch, a slider's track,
/// the two arrows or what is pressed.
pub(super) fn control_rect(setting: &Setting, middle: f32) -> Rect {
    let place = |right: f32, width: f32, height: f32| Rect::new(right - width, middle - height / 2.0, width, height);
    match &setting.control {
        Control::Switch(_) => place(CONTROL_RIGHT, SWITCH_WIDTH, 24.0),
        Control::Slider { value, .. } => place(CONTROL_RIGHT - slider_value(value) - 16.0, TRACK_WIDTH, 24.0),
        Control::Stepper { .. } => place(CONTROL_RIGHT, 40.0, 24.0),
        Control::Pad { buttons, look, listening } if !listening && !buttons.is_empty() => {
            place(CONTROL_RIGHT, crate::pad::row_width(buttons, *look, PAD_ICON, PAD_GAP), PAD_ICON)
        }
        Control::Pad { .. } => place(CONTROL_RIGHT, measure(&setting.word, LABEL), 30.0),
        Control::Key { text, .. } | Control::Button(text) | Control::Fixed(text) => {
            place(CONTROL_RIGHT, measure(text, LABEL), 30.0)
        }
    }
}

/// The two arrows at a row's end, with room around them for the pointer.
pub(super) fn arrows(middle: f32) -> [Rect; 2] {
    [CONTROL_RIGHT - 31.0, CONTROL_RIGHT].map(|end| Rect::new(end - 9.0 - 10.0, middle - 22.0, 9.0 + 20.0, 44.0))
}

/// The left end of everything a row has at its right, without its tag.
fn control_left(setting: &Setting, middle: f32) -> f32 {
    let at = control_rect(setting, middle).x;
    match &setting.control {
        Control::Stepper { value, index, count } => {
            at - 16.0 - step_width(*index, *count) - 16.0 - measure(value, LABEL)
        }
        Control::Switch(_) => at - 16.0 - measure(&setting.word, LABEL),
        _ => at,
    }
}

pub(super) struct Label {
    pub text: String,
    pub tag: Option<Rect>,
}

pub(super) fn label(setting: &Setting, middle: f32) -> Label {
    let mut end = control_left(setting, middle) - 16.0;
    let tag = setting.tag.as_ref().map(|tag| {
        let width = measure(&tag.text, TAG) + 16.0;
        let rect = Rect::new(end - width, middle - 12.0, width, 24.0);
        end = rect.x - 16.0;
        rect
    });
    Label { text: fit(&setting.label, LABEL, end - LABEL_X), tag }
}

/// One of the buttons at the bottom: its words, then the ring with its letter.
pub(super) struct Action {
    pub ring: Rect,
    pub words: f32,
    pub all: Rect,
}

fn row_of_actions(names: &[&str], end: f32, middle: f32) -> Vec<Action> {
    let mut x = end;
    let mut places: Vec<_> = names.iter().rev().map(|name| {
        let ring = Rect::new(x - 30.0, middle - 15.0, 30.0, 30.0);
        let words = ring.x - 10.0 - measure(name, ACTION);
        x = words - 30.0;
        Action { ring, words, all: Rect::new(words - 8.0, ring.y - 6.0, ring.right() + 8.0 - words + 8.0, 42.0) }
    }).collect();
    places.reverse();
    places
}

pub(super) fn actions(view: &SettingsView) -> Vec<Action> {
    let names: Vec<&str> = view.buttons.iter().map(|b| b.action.as_str()).collect();
    row_of_actions(&names, right(view), 1043.0)
}

/// A question over the menu.
pub(super) struct Question {
    pub rect: Rect,
    pub lines: Vec<String>,
    pub actions: Vec<Action>,
}

impl Question {
    pub fn new(view: &SettingsView) -> Option<Self> {
        let dialog = view.dialog.as_ref()?;
        let page = super::size(view.window);
        let width = if view.window { page.width - 80.0 } else { 820.0 };
        let lines = wrap(&dialog.text, BODY, width - 80.0, 12);
        let height = 70.0 + 50.0 + lines.len() as f32 * BODY_LINE + 30.0 + 60.0;
        let rect = Rect::new((page.width - width) / 2.0, (page.height - height) / 2.0, width, height);
        let names: Vec<&str> = dialog.buttons.iter().map(|b| b.action.as_str()).collect();
        let wide = names.iter().map(|n| measure(n, ACTION) + 10.0 + 30.0 + 30.0).sum::<f32>() - 30.0;
        let actions = row_of_actions(&names, rect.center().x + wide / 2.0, rect.bottom() - 44.0);
        Some(Self { rect, lines, actions })
    }
}

/// A value's height in the list of values.
const VALUE: f32 = 42.0;
/// The values shown however long the description is.
const VALUES_LEAST: usize = 5;
pub(super) const BODY_LINE: f32 = 31.0;

/// The first value shown and how many: as many of `n` as `room` holds (no
/// fewer than [`VALUES_LEAST`]), with `focus` among them.
pub(super) fn values_shown(n: usize, focus: usize, room: f32) -> (usize, usize) {
    let fit = (room.max(0.0) / VALUE) as usize;
    let shown = fit.max(VALUES_LEAST).min(n);
    (focus.saturating_sub(shown / 2).min(n - shown), shown)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    /// What the setting is.
    Plain,
    /// What just happened, or what to do about a choice that does not work.
    Note,
    Problem,
    /// Where the value comes from and when it counts.
    Dim,
}

/// The selected setting's heading, values and description.
pub(super) struct About {
    pub rect: Rect,
    pub title: String,
    pub rule: f32,
    /// "3 / 11", when not every value is in sight.
    pub counter: Option<String>,
    pub values: Vec<(usize, Rect)>,
    pub lines: Vec<(String, f32, Tone)>,
}

impl About {
    pub fn new(view: &SettingsView) -> Self {
        let rect = if view.window { Rect { height: SIDE.height, ..LIST } } else { SIDE };
        let info = &view.info;
        let status = view.status.as_ref().map(|s| (s.text.as_str(), if s.problem { Tone::Problem } else { Tone::Note }));
        let facts: Vec<String> = info.facts.iter().map(|(name, value)| format!("{name}: {value}")).collect();
        let texts = [(info.about.as_str(), Tone::Plain)].into_iter()
            .chain(info.notice.as_deref().map(|text| (text, Tone::Note)))
            .chain(status)
            .filter(|(text, _)| !text.is_empty());
        let mut paragraphs: Vec<(Vec<String>, Tone)> =
            texts.map(|(text, tone)| (wrap(text, BODY, rect.width, 12), tone)).collect();
        // The facts stand together, a line each.
        if !facts.is_empty() {
            paragraphs.push((facts.iter().map(|fact| fit(fact, BODY, rect.width)).collect(), Tone::Dim));
        }
        let (_, heading) = line(TITLE);
        let rule = rect.y + heading + 10.0;
        let mut y = rule + 2.0 + 18.0;
        let mut counter = None;
        let mut values = Vec::new();
        let names = &view.values.names;
        if !names.is_empty() {
            y -= 6.0;
            let text: f32 = paragraphs.iter().map(|(lines, _)| lines.len() as f32 * BODY_LINE + 18.0).sum();
            let focus = view.values.marked.or(view.values.in_use).unwrap_or(0).min(names.len() - 1);
            let (first, shown) = values_shown(names.len(), focus, rect.bottom() - y - 18.0 - text);
            counter = (shown < names.len()).then(|| format!("{} / {}", focus + 1, names.len()));
            for n in first..first + shown {
                values.push((n, Rect::new(rect.x, y, rect.width, VALUE)));
                y += VALUE;
            }
            y += 18.0;
        }
        let mut lines = Vec::new();
        for (paragraph, tone) in paragraphs {
            for text in paragraph {
                if y <= rect.bottom() {
                    lines.push((text, y, tone));
                }
                y += BODY_LINE;
            }
            y += 18.0;
        }
        let title = fit(&info.title, TITLE, rect.width - if counter.is_some() { 90.0 } else { 0.0 });
        Self { rect, title, rule, counter, values, lines }
    }
}

pub(super) fn target(view: &SettingsView, at: Point) -> Option<Target> {
    let press = |places: &[Action]| places.iter().position(|a| a.all.contains(at)).map(Target::Button);
    // A question takes every click until it is answered.
    if let Some(question) = Question::new(view) {
        return press(&question.actions);
    }
    let close = close(view);
    if Rect::new(close.x - 8.0, close.y - 8.0, close.width + 16.0, close.height + 16.0).contains(at) {
        return Some(Target::Close);
    }
    if at.y < TOP {
        return tabs(view).places.iter().position(|rect| rect.contains(at)).map(Target::Tab);
    }
    if at.y > LIST.bottom() {
        return press(&actions(view));
    }
    if choosing(view) || (!view.window && SIDE.contains(at)) {
        let about = About::new(view);
        return about.values.iter().find(|(_, rect)| rect.contains(at)).map(|&(n, _)| Target::Value(n));
    }
    if !LIST.contains(at) && !TRACK.contains(at) {
        return None;
    }
    let list = List::new(view);
    if TRACK.contains(at) {
        return (list.most > 0.0).then(|| Target::Scrollbar(list.scroll_at(at)));
    }
    let (i, row, _) = list.visible_rows().find(|(_, rect, _)| rect.contains(at))?;
    let Row::Setting(setting) = &view.rows[i] else { return None };
    let middle = row.center().y;
    let rect = control_rect(setting, middle);
    let around = Rect::new(rect.x - 12.0, row.y, rect.width + 24.0, row.height);
    match &setting.control {
        Control::Stepper { index, count, .. } => {
            let [previous, next] = arrows(middle);
            if *index > 0 && previous.contains(at) {
                return Some(Target::Previous(i));
            }
            if *index + 1 < *count && next.contains(at) {
                return Some(Target::Next(i));
            }
        }
        Control::Switch(_) if around.contains(at) => return Some(Target::Switch(i)),
        Control::Slider { .. } if around.contains(at) => return Some(Target::Slider(i, fraction(rect, at.x))),
        Control::Key { .. } | Control::Pad { .. } | Control::Button(_) if around.contains(at) => {
            return Some(Target::Press(i));
        }
        _ => {}
    }
    Some(Target::Row(i))
}

/// How far along `track` the pointer is.
pub(super) fn fraction(track: Rect, x: f32) -> f32 {
    ((x - track.x) / track.width).clamp(0.0, 1.0)
}
