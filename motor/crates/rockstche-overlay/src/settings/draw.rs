//! The menu's look: the brand's purple with white rows, slanted tabs and the
//! chosen row as a band that fades to the right. Always opaque.

use super::layout::*;
use super::{Control, PadLook, Row, Setting, SettingsView, Target};
use crate::text::{self, fit, measure, TextStyle};
use crate::{Canvas, Picture, Point, Rect, Rgb, Size};
use std::sync::{Arc, Mutex};

const WHITE: Rgb = Rgb::hex(0xffffff);
const PINK: Rgb = Rgb::hex(0xff5a8c);
const ACCENT: Rgb = Rgb::hex(0xff6fa0);
const DARK: Rgb = Rgb::hex(0x3a1a3c);
const SOFT: Rgb = Rgb::hex(0xf3e6f3);
const TAB_TEXT: Rgb = Rgb::hex(0xeadcea);
const GREEN: Rgb = Rgb::hex(0xa8ffc0);
const GREEN_BG: Rgb = Rgb::hex(0x78e696);
const ORANGE: Rgb = Rgb::hex(0xffd7a0);
const ORANGE_BG: Rgb = Rgb::hex(0xffbe6e);
/// The mark of the value in use, on the chosen white row.
const IN_USE: Rgb = Rgb::hex(0xb02058);

/// `area` is how much of the grid's unit the picture covers: a page's grid
/// stands in the middle of it.
pub(super) fn panel(view: &SettingsView, scale: f32, area: Size) -> Picture {
    let grid = super::size(view.window);
    let mut canvas = Canvas::new(area, scale, DARK);
    let (width, height) = canvas.pixel_size();
    canvas.paper(&background(width, height, canvas.scale(), view.window));
    let at = Point::new((area.width - grid.width) / 2.0, (area.height - grid.height) / 2.0);
    let mut ink = Ink { c: canvas, at };
    ink.menu(view);
    if view.window {
        let (w, h, edge) = (area.width, area.height, 2.0 / ink.c.scale());
        for r in [
            Rect::new(0.0, 0.0, w, edge), Rect::new(0.0, h - edge, w, edge),
            Rect::new(0.0, 0.0, edge, h), Rect::new(w - edge, 0.0, edge, h),
        ] {
            ink.rect(r, ACCENT, 0.9);
        }
    }
    ink.c.finish(0.0)
}

/// The brand's gradient, darker towards the bottom right. It is the same for
/// every picture of a size, and drawing it is most of the work.
fn background(width: u32, height: u32, k: f32, window: bool) -> Arc<Vec<[u8; 3]>> {
    type Last = (u32, u32, bool, Arc<Vec<[u8; 3]>>);
    static LAST: Mutex<Option<Last>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((w, h, was, pixels)) = last.as_ref() && (*w, *h, *was) == (width, height, window) {
        return pixels.clone();
    }
    const STOPS: [Rgb; 3] = [Rgb::hex(0x5a2a5e), Rgb::hex(0x7a3a78), Rgb::hex(0x8e4a86)];
    const SHADE: Rgb = Rgb::hex(0x2a0f2c);
    const NIGHT: Rgb = Rgb::hex(0x140616);
    let (w, h) = (width as f32, height as f32);
    let (cx, cy) = (w - 246.0 * k, h);
    let (rx, ry) = (700.0 * k, 440.0 * k);
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height {
        let (fy, dy) = (y as f32 / h, (y as f32 - cy) / ry);
        for x in 0..width {
            let t = (x as f32 / w + fy) / 2.0;
            let mut c = if t < 0.45 { STOPS[0].mix(STOPS[1], t / 0.45) } else { STOPS[1].mix(STOPS[2], (t - 0.45) / 0.55) };
            let dx = (x as f32 - cx) / rx;
            let d = dx * dx + dy * dy;
            if d < 1.0 {
                c = c.mix(SHADE, 0.35 * (1.0 - d.sqrt()));
            }
            pixels.push(if window { c.mix(NIGHT, 0.45).0 } else { c.0 });
        }
    }
    let pixels = Arc::new(pixels);
    *last = Some((width, height, window, pixels.clone()));
    pixels
}

/// The canvas with the grid's own coordinates and see-through ink.
struct Ink {
    c: Canvas,
    at: Point,
}

impl Ink {
    fn x(&self, v: f32) -> f32 {
        (v + self.at.x) * self.c.scale()
    }

    fn y(&self, v: f32) -> f32 {
        (v + self.at.y) * self.c.scale()
    }

    /// Lays `ink(x)`, 0 to 1 along the rectangle, on whole pixels.
    fn shade(&mut self, r: Rect, ink: impl Fn(f32) -> (Rgb, f32)) {
        let (x0, y0) = (self.x(r.x).round() as i32, self.y(r.y).round() as i32);
        // A line never rounds away.
        let x1 = (self.x(r.right()).round() as i32).max(x0 + 1);
        let y1 = (self.y(r.bottom()).round() as i32).max(y0 + 1);
        for x in x0..x1 {
            let (colour, a) = ink((x - x0) as f32 / (x1 - x0) as f32);
            for y in y0..y1 {
                self.c.blend(x, y, colour, a);
            }
        }
    }

    fn rect(&mut self, r: Rect, colour: Rgb, a: f32) {
        // In whole rows: the pictures are stored by row.
        let (x0, y0) = (self.x(r.x).round() as i32, self.y(r.y).round() as i32);
        let x1 = (self.x(r.right()).round() as i32).max(x0 + 1);
        let y1 = (self.y(r.bottom()).round() as i32).max(y0 + 1);
        for y in y0..y1 {
            for x in x0..x1 {
                self.c.blend(x, y, colour, a);
            }
        }
    }

    /// A rounded rectangle, or its edge `stroke` thick just inside it.
    fn round(&mut self, r: Rect, radius: f32, colour: Rgb, a: f32, stroke: Option<f32>) {
        let k = self.c.scale();
        let (x0, y0, x1, y1) = (self.x(r.x), self.y(r.y), self.x(r.right()), self.y(r.bottom()));
        let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let radius = (radius * k).min(hw).min(hh);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        for y in y0.floor() as i32..y1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let qx = (x as f32 + 0.5 - cx).abs() - hw + radius;
                let qy = (y as f32 + 0.5 - cy).abs() - hh + radius;
                let (ox, oy) = (qx.max(0.0), qy.max(0.0));
                let d = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius;
                let mut cover = (0.5 - d).clamp(0.0, 1.0);
                if let Some(stroke) = stroke {
                    cover *= (d + (stroke * k).max(1.0) + 0.5).clamp(0.0, 1.0);
                }
                if cover > 0.0 {
                    self.c.blend(x, y, colour, a * cover);
                }
            }
        }
    }

    /// A tab: its left side leans to the right at the top, its right side as
    /// much to the left at the bottom.
    fn slant(&mut self, r: Rect, colour: Rgb, a: f32) {
        let skew = 6.0 * self.c.scale();
        let (x0, y0, x1, y1) = (self.x(r.x), self.y(r.y), self.x(r.right()), self.y(r.bottom()));
        for y in y0.floor() as i32..y1.ceil() as i32 {
            let along = ((y as f32 + 0.5 - y0) / (y1 - y0)).clamp(0.0, 1.0);
            let down = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
            let (l, r) = (x0 + skew * (1.0 - along), x1 - skew * along);
            for x in l.floor() as i32..r.ceil() as i32 {
                let across = (x as f32 + 1.0 - l).clamp(0.0, 1.0) * (r - x as f32).clamp(0.0, 1.0);
                self.c.blend(x, y, colour, a * across * down);
            }
        }
    }

    /// `s` from `x`, its line's top at `y`; its width.
    fn text(&mut self, x: f32, y: f32, s: &str, style: TextStyle, colour: Rgb, a: f32) -> f32 {
        let (ascent, _) = text::line(style);
        let at = Point::new(x + self.at.x, y + ascent + self.at.y);
        text::draw_faded(&mut self.c, at, s, style, colour, a)
    }

    /// `s` from `x`, its line centred on `middle`; its width.
    fn mid(&mut self, x: f32, middle: f32, s: &str, style: TextStyle, colour: Rgb, a: f32) -> f32 {
        let (_, height) = text::line(style);
        self.text(x, middle - height / 2.0, s, style, colour, a)
    }

    fn mid_right(&mut self, right: f32, middle: f32, s: &str, style: TextStyle, colour: Rgb, a: f32) -> f32 {
        let width = measure(s, style);
        self.mid(right - width, middle, s, style, colour, a)
    }

    fn mid_centre(&mut self, centre: f32, middle: f32, s: &str, style: TextStyle, colour: Rgb) {
        self.mid(centre - measure(s, style) / 2.0, middle, s, style, colour, 1.0);
    }

    fn arrow(&mut self, end: f32, middle: f32, right: bool, colour: Rgb) {
        let (tip, base) = if right { (end, end - 9.0) } else { (end - 9.0, end) };
        let points = [(tip, middle), (base, middle - 8.0), (base, middle + 8.0)]
            .map(|(x, y)| Point::new(x + self.at.x, y + self.at.y));
        self.c.polygon(&points, colour);
    }

    fn clipped(&mut self, clip: Rect, draw: impl FnOnce(&mut Self)) {
        let before = self.c.clip(Rect::new(clip.x + self.at.x, clip.y + self.at.y, clip.width, clip.height));
        draw(self);
        self.c.unclip(before);
    }

    fn menu(&mut self, view: &SettingsView) {
        self.header(view);
        self.tabs(view);
        if choosing(view) {
            self.about(view);
        } else {
            self.list(view);
            if !view.window {
                self.about(view);
            } else if let Some(status) = &view.status {
                let style = plain(18.0);
                let colour = if status.problem { ORANGE } else { ACCENT };
                self.text(LEFT, 970.0, &fit(&status.text, style, LIST.width), style, colour, 1.0);
            }
        }
        self.text(LEFT, 930.0, &view.count, LABEL, WHITE, 0.8);
        // A window has the keys above the buttons, which take its width.
        let room = if view.window { LIST.width } else { actions(view).first().map_or(1880.0, |a| a.words) - LEFT - 30.0 };
        let mut style = plain(15.0);
        while style.size > 10.0 && measure(&view.keys, style) > room {
            style.size -= 0.5;
        }
        let y = if view.window { 998.0 } else { 1030.0 };
        self.text(LEFT, y, &fit(&view.keys, style, room), style, WHITE, 0.6);
        let actions = actions(view);
        self.actions(view, &actions, &view.buttons);
        self.question(view);
    }

    fn header(&mut self, view: &SettingsView) {
        let close = close(view);
        let hover = view.hover == Some(Target::Close);
        let a = if hover { 1.0 } else { 0.6 };
        self.round(close, 12.0, WHITE, a, Some(1.5));
        let c = close.center();
        for (from, to) in [((-4.0, -4.0), (4.0, 4.0)), ((-4.0, 4.0), (4.0, -4.0))] {
            let point = |(x, y): (f32, f32)| Point::new(c.x + x + self.at.x, c.y + y + self.at.y);
            let points = [point(from), point(to)];
            self.c.line(&points, 1.6, if hover { WHITE } else { TAB_TEXT });
        }
        self.mid_right(close.x - 12.0, close.center().y, &view.corner, plain(14.0), WHITE, 0.6);
        let style = bold(30.0);
        let x = LEFT + self.text(LEFT, 22.0, &format!("{} ", view.title), style, WHITE, 1.0);
        self.text(x, 22.0, &view.brand, style, PINK, 1.0);
    }

    fn tabs(&mut self, view: &SettingsView) {
        let tabs = tabs(view);
        for (rect, name) in tabs.pills.into_iter().flatten().zip(["LB", "RB"]) {
            self.round(rect, 8.0, WHITE, 1.0, Some(2.0));
            self.mid(rect.x + 7.0, rect.center().y, name, PILL, WHITE, 1.0);
        }
        for (i, (rect, name)) in tabs.places.iter().zip(&view.tabs).enumerate() {
            let on = i == view.tab;
            let hover = view.hover == Some(Target::Tab(i));
            self.slant(*rect, WHITE, if on { 1.0 } else if hover { 0.2 } else { 0.08 });
            let colour = if on { DARK } else if hover { WHITE } else { TAB_TEXT };
            self.mid(rect.x + tabs.inset, rect.center().y, name, tabs.style, colour, 1.0);
        }
    }

    fn list(&mut self, view: &SettingsView) {
        let list = List::new(view);
        // A little above it: the accents of a heading in capitals at its top.
        let clip = Rect::new(LIST.x, LIST.y - 8.0, LIST.width, LIST.height + 8.0);
        self.clipped(clip, |ink| {
            for (i, rect, line) in list.visible_rows() {
                match &view.rows[i] {
                    Row::Heading { title, .. } => {
                        ink.text(LEFT, rect.y, &fit(title, TITLE, LIST.width), TITLE, WHITE, 1.0);
                        let mut y = rect.y + SECTION - 4.0;
                        for note in &line.notes {
                            ink.text(LEFT, y, note, NOTE, SOFT, 0.75);
                            y += NOTE_LINE;
                        }
                    }
                    Row::Setting(setting) => ink.row(view, i, rect, setting),
                }
            }
        });
        if let Some(thumb) = list.thumb() {
            self.round(Rect::new(thumb.x, LIST.y, thumb.width, LIST.height), 2.0, WHITE, 0.1, None);
            let hover = matches!(view.hover, Some(Target::Scrollbar(_)));
            self.round(thumb, 2.0, WHITE, if hover { 0.8 } else { 0.45 }, None);
        }
    }

    fn row(&mut self, view: &SettingsView, i: usize, rect: Rect, setting: &Setting) {
        let selected = view.selected == i;
        let middle = rect.center().y;
        let fg = if selected { DARK } else { WHITE };
        let faint = if selected { (DARK, 0.25) } else { (WHITE, 0.25) };
        if selected {
            self.shade(rect, |t| (WHITE, if t < 0.55 { 1.0 } else { 1.0 - 0.45 * (t - 0.55) / 0.45 }));
        } else {
            if row_of(view.hover) == Some(i) {
                self.rect(rect, WHITE, 0.07);
            }
            self.rect(Rect::new(rect.x, rect.bottom() - 1.0, rect.width, 1.0), WHITE, 0.18);
        }
        let label = label(setting, middle);
        self.mid(LABEL_X, middle, &label.text, LABEL, fg, 1.0);
        if let (Some(tag), Some(r)) = (&setting.tag, label.tag) {
            let (bg, ink) = if tag.warn { (ORANGE_BG, ORANGE) } else { (GREEN_BG, GREEN) };
            let (bg, a) = if selected { (DARK, 1.0) } else { (bg, 0.22) };
            self.round(r, 4.0, bg, a, None);
            self.mid(r.x + 8.0, middle, &tag.text, TAG, ink, 1.0);
        }

        let control = control_rect(setting, middle);
        match &setting.control {
            Control::Stepper { value, index, count } => {
                for (at, right) in [(CONTROL_RIGHT - 31.0, false), (CONTROL_RIGHT, true)] {
                    self.arrow(at, middle, right, fg);
                }
                let mut x = control.x - 16.0;
                self.mid_right(x, middle, &format!("{} / {count}", index + 1), LABEL, fg, 0.9);
                x -= step_width(*index, *count) + 16.0;
                self.mid_right(x, middle, value, LABEL, fg, 1.0);
            }
            Control::Switch(on) => {
                let (bg, a) = if *on { (ACCENT, 1.0) } else { faint };
                self.round(control, 12.0, bg, a, None);
                let x = if *on { control.right() - 22.0 } else { control.x + 4.0 };
                self.round(Rect::new(x, middle - 9.0, 18.0, 18.0), 9.0, WHITE, 1.0, None);
                self.mid_right(control.x - 16.0, middle, &setting.word, LABEL, fg, 1.0);
            }
            Control::Slider { value, fraction } => {
                self.mid_right(CONTROL_RIGHT, middle, value, LABEL, fg, 1.0);
                let track = Rect::new(control.x, middle - 4.0, control.width, 8.0);
                self.rect(track, faint.0, faint.1);
                let fraction = fraction.clamp(0.0, 1.0);
                if fraction > 0.0 {
                    self.rect(Rect { width: track.width * fraction, ..track }, ACCENT, 1.0);
                }
            }
            Control::Pad { buttons, look, listening: false } if !buttons.is_empty() => {
                let at = Point::new(control.x + self.at.x, middle + self.at.y);
                crate::pad::draw_row(&mut self.c, at.x, at.y, PAD_ICON, PAD_GAP, buttons, *look);
            }
            Control::Key { listening, .. } | Control::Pad { listening, .. } => {
                let text = if let Control::Key { text, .. } = &setting.control { text } else { &setting.word };
                let colour = if !*listening { fg } else if selected { IN_USE } else { ACCENT };
                self.mid_right(CONTROL_RIGHT, middle, text, LABEL, colour, 1.0);
            }
            Control::Button(text) => {
                self.mid_right(CONTROL_RIGHT, middle, text, LABEL, fg, 1.0);
            }
            Control::Fixed(text) => {
                self.mid_right(CONTROL_RIGHT, middle, text, LABEL, fg, 0.7);
            }
        }
    }

    fn about(&mut self, view: &SettingsView) {
        let about = About::new(view);
        let r = about.rect;
        self.text(r.x, r.y, &about.title, TITLE, WHITE, 1.0);
        self.rect(Rect::new(r.x, about.rule, r.width, 2.0), ACCENT, 1.0);
        if let Some(counter) = &about.counter {
            let (_, height) = text::line(TITLE);
            self.mid_right(r.right(), r.y + height / 2.0, counter, plain(18.0), WHITE, 0.7);
        }
        for &(n, rect) in &about.values {
            let middle = rect.center().y;
            let marked = view.values.marked == Some(n);
            let in_use = view.values.in_use == Some(n);
            if marked {
                self.rect(rect, WHITE, 1.0);
            } else {
                let a = if in_use { 0.12 } else if view.hover == Some(Target::Value(n)) { 0.07 } else { 0.0 };
                if a > 0.0 {
                    self.rect(rect, WHITE, a);
                }
                self.rect(Rect::new(rect.x, rect.bottom() - 1.0, rect.width, 1.0), WHITE, 0.18);
            }
            let mut end = rect.right() - 18.0;
            if in_use {
                let colour = if marked { IN_USE } else { ACCENT };
                end -= self.mid_right(end, middle, &view.in_use, bold(14.0), colour, 1.0) + 16.0;
            }
            let name = fit(&view.values.names[n], BODY, end - rect.x - 18.0);
            self.mid(rect.x + 18.0, middle, &name, BODY, if marked { DARK } else { WHITE }, 1.0);
        }
        for (line, y, tone) in &about.lines {
            let (colour, a) = match tone {
                Tone::Plain => (SOFT, 1.0),
                Tone::Note => (ACCENT, 1.0),
                Tone::Problem => (ORANGE, 1.0),
                Tone::Dim => (SOFT, 0.6),
            };
            self.text(r.x, *y, line, BODY, colour, a);
        }
    }

    fn actions(&mut self, view: &SettingsView, places: &[Action], buttons: &[super::PadHint]) {
        for (i, (place, button)) in places.iter().zip(buttons).enumerate() {
            let middle = place.ring.center().y;
            if view.hover == Some(Target::Button(i)) {
                self.round(place.all, 8.0, WHITE, 0.1, None);
            }
            self.mid(place.words, middle, &button.action, ACTION, WHITE, 1.0);
            if view.pad == PadLook::PlayStation {
                let at = Point::new(place.ring.x + self.at.x, middle + self.at.y);
                crate::pad::draw_row(&mut self.c, at.x, at.y, place.ring.height, 0.0, &[button.button], view.pad);
            } else {
                self.round(place.ring, 15.0, WHITE, 1.0, Some(2.0));
                let letter = ["A", "B", "X", "Y"].get(usize::from(button.button)).copied().unwrap_or_default();
                self.mid_centre(place.ring.center().x, middle, letter, bold(14.0), WHITE);
            }
        }
    }

    fn question(&mut self, view: &SettingsView) {
        let (Some(dialog), Some(question)) = (&view.dialog, Question::new(view)) else { return };
        let page = super::size(view.window);
        let veil = Rect::new(-self.at.x, -self.at.y, page.width + 2.0 * self.at.x, page.height + 2.0 * self.at.y);
        self.rect(veil, Rgb::hex(0), 0.55);
        let r = question.rect;
        self.round(r, 10.0, DARK, 0.97, None);
        self.round(r, 10.0, ACCENT, 1.0, Some(2.0));
        let centre = r.center().x;
        let title = fit(&dialog.title, TITLE, r.width - 40.0);
        self.text(centre - measure(&title, TITLE) / 2.0, r.y + 36.0, &title, TITLE, WHITE, 1.0);
        let mut y = r.y + 36.0 + 50.0;
        for line in &question.lines {
            self.text(centre - measure(line, BODY) / 2.0, y, line, BODY, SOFT, 1.0);
            y += BODY_LINE;
        }
        self.actions(view, &question.actions, &dialog.buttons);
    }
}

/// The row a target is on.
fn row_of(target: Option<Target>) -> Option<usize> {
    match target? {
        Target::Row(i) | Target::Previous(i) | Target::Next(i) | Target::Switch(i) | Target::Slider(i, _)
        | Target::Press(i) => Some(i),
        _ => None,
    }
}
