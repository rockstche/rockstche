//! The settings menu as a page over the whole output, laid out like the
//! title's own settings screen: a title and tabs at the top, a list of
//! options under section headings on the left, the selected option's
//! description on the right, the buttons at the bottom right.
//!
//! Laid out on a 1920 x 1080 grid, scaled to fit the output and centred in
//! it; the background covers the whole output. Text is drawn by GDI in
//! Bahnschrift (`super::font::line`).

use std::sync::{Arc, Mutex};

use super::{Picture, font};

/// The page as it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// "CONFIGURAÇÕES", and the brand after it in the brand's colour.
    pub title: String,
    pub brand: String,
    /// The small line in the top right corner.
    pub corner: String,
    pub tabs: Vec<String>,
    pub tab: usize,
    /// The rows shown, top to bottom (the menu scrolls them).
    pub items: Vec<Item>,
    /// The selected option's heading and description; dim lines after it.
    pub about_title: String,
    pub about: Vec<String>,
    pub about_dim: Vec<String>,
    /// The selected option's values, between its heading and description.
    pub values: Option<Values>,
    /// A line in the brand's colour under the description (a done restore).
    pub note: Option<String>,
    /// "3 / 20", bottom left.
    pub count: String,
    /// Bottom right, left to right: a label and its button's letter.
    pub buttons: Vec<(String, String)>,
    /// The keyboard's keys, a dim line at the bottom left.
    pub keys: String,
    /// A question over the page.
    pub dialog: Option<Dialog>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dialog {
    pub title: String,
    pub text: String,
    pub buttons: Vec<(String, String)>,
}

/// The values of the selected option, all of them: the page shows as many
/// as fit, around the marked one (else the one in use).
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    pub names: Vec<String>,
    /// The one in use; `None` where it is none of them.
    pub in_use: Option<usize>,
    /// The one marked while the player chooses; nothing changes by it.
    pub marked: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Section(String),
    Line(Line),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub label: String,
    pub value: String,
    /// Which of how many values (1-based), shown beside arrows.
    pub step: Option<(usize, usize)>,
    pub control: Control,
    pub tag: Option<(String, Tag)>,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Arrows,
    Toggle(bool),
    /// How far along, 0 to 1.
    Slider(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Now,
    Later,
}

/// The list's room on the grid, and its rows' heights, for the menu's
/// scrolling.
pub const LIST_HEIGHT: u32 = 760;
pub const ROW_HEIGHT: u32 = 53;
pub const SECTION_HEIGHT: u32 = 44;
pub const SECTION_GAP: u32 = 30;

const LIST_TOP: f32 = 150.0;
const LEFT: f32 = 28.0;
const LIST_W: f32 = 960.0;
const RIGHT_X: f32 = 1230.0;
const RIGHT_W: f32 = 640.0;

const WHITE: [u8; 3] = [255, 255, 255];
const PINK: [u8; 3] = [0xff, 0x5a, 0x8c];
const ACCENT: [u8; 3] = [0xff, 0x6f, 0xa0];
const DARK: [u8; 3] = [0x3a, 0x1a, 0x3c];
const SOFT: [u8; 3] = [0xf3, 0xe6, 0xf3];
const TAB_TEXT: [u8; 3] = [0xea, 0xdc, 0xea];
const GREEN: [u8; 3] = [0xa8, 0xff, 0xc0];
const GREEN_BG: [u8; 3] = [120, 230, 150];
const ORANGE: [u8; 3] = [0xff, 0xd7, 0xa0];
const ORANGE_BG: [u8; 3] = [255, 190, 110];

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    std::array::from_fn(|n| (f32::from(a[n]) + (f32::from(b[n]) - f32::from(a[n])) * t).round() as u8)
}

/// The background for an output: a purple gradient from the top left to
/// the bottom right, darker towards the bottom right corner. Kept for the
/// last output size.
fn background(width: u32, height: u32, k: f32) -> Vec<[u8; 3]> {
    static LAST: Mutex<Option<(u32, u32, Arc<Vec<[u8; 3]>>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((w, h, pixels)) = last.as_ref()
        && (*w, *h) == (width, height)
    {
        return pixels.as_ref().clone();
    }
    const STOPS: [[u8; 3]; 3] = [[0x5a, 0x2a, 0x5e], [0x7a, 0x3a, 0x78], [0x8e, 0x4a, 0x86]];
    const SHADE: [u8; 3] = [0x2a, 0x0f, 0x2c];
    let (w, h) = (width as f32, height as f32);
    let (cx, cy) = (w - 246.0 * k, h);
    let (rx, ry) = (700.0 * k, 440.0 * k);
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let t = ((x as f32 / w) + (y as f32 / h)) / 2.0;
            let mut c = if t < 0.45 { mix(STOPS[0], STOPS[1], t / 0.45) } else { mix(STOPS[1], STOPS[2], (t - 0.45) / 0.55) };
            let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
            let d = (dx * dx + dy * dy).sqrt();
            if d < 1.0 {
                c = mix(c, SHADE, 0.35 * (1.0 - d));
            }
            pixels.push(c);
        }
    }
    let pixels = Arc::new(pixels);
    *last = Some((width, height, pixels.clone()));
    pixels.as_ref().clone()
}

struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 3]>,
    /// Output pixels for one of the grid's, and where the grid starts.
    k: f32,
    ox: f32,
    oy: f32,
}

impl Canvas {
    fn x(&self, v: f32) -> f32 {
        self.ox + v * self.k
    }

    fn y(&self, v: f32) -> f32 {
        self.oy + v * self.k
    }

    fn blend(&mut self, x: i64, y: i64, colour: [u8; 3], a: f32) {
        if a <= 0.0 || x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let at = (y as u32 * self.width + x as u32) as usize;
        self.pixels[at] = mix(self.pixels[at], colour, a.min(1.0));
    }

    /// A rectangle in output pixels, its edges' partly covered pixels
    /// blended by how much they are covered.
    fn rect_px(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, colour: [u8; 3], a: f32) {
        self.shade_px(x0, y0, x1, y1, |_| (colour, a));
    }

    /// As [`Canvas::rect_px`], the colour and opacity by how far across
    /// (0 to 1) a column stands.
    fn shade_px(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, f: impl Fn(f32) -> ([u8; 3], f32)) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for py in y0.floor() as i64..y1.ceil() as i64 {
            let cy = (y1.min(py as f32 + 1.0) - y0.max(py as f32)).clamp(0.0, 1.0);
            for px in x0.floor() as i64..x1.ceil() as i64 {
                let cx = (x1.min(px as f32 + 1.0) - x0.max(px as f32)).clamp(0.0, 1.0);
                let (colour, a) = f((px as f32 + 0.5 - x0) / (x1 - x0));
                self.blend(px, py, colour, a * cx * cy);
            }
        }
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, colour: [u8; 3], a: f32) {
        let (a0, b0, a1, b1) = (self.x(x0), self.y(y0), self.x(x1), self.y(y1));
        self.rect_px(a0, b0, a1, b1, colour, a);
    }

    /// A rounded rectangle on the grid, filled, or only its edge `stroke`
    /// wide.
    fn round(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, colour: [u8; 3], a: f32, stroke: Option<f32>) {
        let (x0, y0, x1, y1) = (self.x(x0), self.y(y0), self.x(x1), self.y(y1));
        let r = (r * self.k).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
        let stroke = stroke.map(|s| (s * self.k).max(1.0));
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
        for py in y0.floor() as i64..y1.ceil() as i64 {
            for px in x0.floor() as i64..x1.ceil() as i64 {
                let (qx, qy) = (((px as f32 + 0.5 - cx).abs() - hx).max(0.0), ((py as f32 + 0.5 - cy).abs() - hy).max(0.0));
                let inner = ((px as f32 + 0.5 - cx).abs() - hx).max((py as f32 + 0.5 - cy).abs() - hy).min(0.0);
                let d = (qx * qx + qy * qy).sqrt() + inner - r;
                let cover = match stroke {
                    None => (0.5 - d).clamp(0.0, 1.0),
                    Some(s) => (0.5 - d).clamp(0.0, 1.0) * (d + s + 0.5).clamp(0.0, 1.0),
                };
                self.blend(px, py, colour, a * cover);
            }
        }
    }

    /// A tab's slanted band: its left side leans `skew` to the right at the
    /// top, its right side as much to the left at the bottom.
    fn slant(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, skew: f32, colour: [u8; 3], a: f32) {
        let (x0, y0, x1, y1, s) = (self.x(x0), self.y(y0), self.x(x1), self.y(y1), skew * self.k);
        for py in y0.floor() as i64..y1.ceil() as i64 {
            let fy = ((py as f32 + 0.5 - y0) / (y1 - y0)).clamp(0.0, 1.0);
            let cy = (y1.min(py as f32 + 1.0) - y0.max(py as f32)).clamp(0.0, 1.0);
            let (l, r) = (x0 + s * (1.0 - fy), x1 - s * fy);
            for px in l.floor() as i64..r.ceil() as i64 {
                let c = (px as f32 + 1.0 - l).clamp(0.0, 1.0) * (r - px as f32).clamp(0.0, 1.0);
                self.blend(px, py, colour, a * c * cy);
            }
        }
    }

    /// A small triangle pointing left or right, its box on the grid.
    fn arrow(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, right: bool, colour: [u8; 3]) {
        let (x0, y0, x1, y1) = (self.x(x0), self.y(y0), self.x(x1), self.y(y1));
        let my = (y0 + y1) / 2.0;
        let inside = |x: f32, y: f32| {
            let along = if right { (x - x0) / (x1 - x0) } else { (x1 - x) / (x1 - x0) };
            (0.0..=1.0).contains(&along) && (y - my).abs() <= (y1 - y0) / 2.0 * (1.0 - along)
        };
        for py in y0.floor() as i64..y1.ceil() as i64 {
            for px in x0.floor() as i64..x1.ceil() as i64 {
                let mut n = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if inside(px as f32 + (sx as f32 + 0.5) / 4.0, py as f32 + (sy as f32 + 0.5) / 4.0) {
                            n += 1;
                        }
                    }
                }
                self.blend(px, py, colour, n as f32 / 16.0);
            }
        }
    }

    fn mask(&self, text: &str, size: f32, bold: bool) -> Option<Arc<font::Mask>> {
        font::line(text, (size * self.k).round().max(6.0) as u32, bold)
    }

    /// How wide `text` is on the grid.
    fn measure(&self, text: &str, size: f32, bold: bool) -> f32 {
        self.mask(text, size, bold).map_or(0.0, |m| m.advance as f32 / self.k)
    }

    /// Draws `text` with its top at (`x`, `y`) on the grid; how wide it is.
    fn text(&mut self, x: f32, y: f32, text: &str, size: f32, bold: bool, colour: [u8; 3], a: f32) -> f32 {
        let Some(m) = self.mask(text, size, bold) else { return 0.0 };
        let (px, py) = (self.x(x).round() as i64, self.y(y).round() as i64);
        for my in 0..m.height {
            for mx in 0..m.width {
                let v = m.alpha[(my * m.width + mx) as usize];
                if v > 0 {
                    self.blend(px + i64::from(mx), py + i64::from(my), colour, a * f32::from(v) / 255.0);
                }
            }
        }
        m.advance as f32 / self.k
    }

    /// The text's height on the grid (its line's).
    fn line_height(&self, size: f32, bold: bool) -> f32 {
        self.mask("Ág", size, bold).map_or(size * 1.2, |m| m.height as f32 / self.k)
    }

    /// `text` centred on the line `mid`, from `x`.
    fn text_mid(&mut self, x: f32, mid: f32, text: &str, size: f32, bold: bool, colour: [u8; 3], a: f32) -> f32 {
        let top = mid - self.line_height(size, bold) / 2.0;
        self.text(x, top, text, size, bold, colour, a)
    }

    /// `text` ending at `right`, centred on `mid`; how wide it is.
    fn text_right(&mut self, right: f32, mid: f32, text: &str, size: f32, bold: bool, colour: [u8; 3], a: f32) -> f32 {
        let w = self.measure(text, size, bold);
        self.text_mid(right - w, mid, text, size, bold, colour, a);
        w
    }

    /// `text` in lines no wider than `width` on the grid.
    fn wrap(&self, text: &str, size: f32, width: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let tried = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if !line.is_empty() && self.measure(&tried, size, false) > width {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = tried;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }

    /// A button's letter in a ring of `d` across, centred on (`cx`, `mid`).
    fn button(&mut self, cx: f32, mid: f32, d: f32, key: &str) {
        let w = if key.chars().count() > 1 { self.measure(key, 14.0, true) + 16.0 } else { d };
        self.round(cx - w / 2.0, mid - d / 2.0, cx + w / 2.0, mid + d / 2.0, d / 2.0, WHITE, 1.0, Some(2.0));
        let tw = self.measure(key, 14.0, true);
        self.text_mid(cx - tw / 2.0, mid, key, 14.0, true, WHITE, 1.0);
    }

    fn button_width(&self, d: f32, key: &str) -> f32 {
        if key.chars().count() > 1 { self.measure(key, 14.0, true) + 16.0 } else { d }
    }

    /// The buttons right-aligned to `right` on the line `mid`.
    fn buttons(&mut self, right: f32, mid: f32, buttons: &[(String, String)]) {
        let mut x = right;
        for (label, key) in buttons.iter().rev() {
            let bw = self.button_width(30.0, key);
            self.button(x - bw / 2.0, mid, 30.0, key);
            x -= bw + 10.0;
            let w = self.text_right(x, mid, label, 20.0, true, WHITE, 1.0);
            x -= w + 30.0;
        }
    }

    /// The width of [`Canvas::buttons`].
    fn buttons_width(&self, buttons: &[(String, String)]) -> f32 {
        buttons.iter().map(|(l, k)| self.button_width(30.0, k) + 10.0 + self.measure(l, 20.0, true) + 30.0).sum::<f32>() - 30.0
    }
}

fn row(c: &mut Canvas, y: f32, line: &Line) {
    let (x0, x1) = (LEFT, LEFT + LIST_W);
    let h = ROW_HEIGHT as f32;
    let mid = y + h / 2.0;
    let fg = if line.selected { DARK } else { WHITE };
    if line.selected {
        let (a0, b0, a1, b1) = (c.x(x0), c.y(y), c.x(x1), c.y(y + h));
        c.shade_px(a0, b0, a1, b1, |t| (WHITE, if t < 0.55 { 1.0 } else { 1.0 - 0.45 * (t - 0.55) / 0.45 }));
    } else {
        c.rect(x0, y + h - 1.0, x1, y + h, WHITE, 0.18);
    }
    c.text_mid(x0 + 18.0, mid, &line.label, 21.0, false, fg, 1.0);
    let mut xr = x1 - 18.0;
    match line.control {
        Control::Arrows => {
            c.arrow(xr - 9.0, mid - 8.0, xr, mid + 8.0, true, fg);
            c.arrow(xr - 40.0, mid - 8.0, xr - 31.0, mid + 8.0, false, fg);
            xr -= 40.0 + 16.0;
            if let Some((at, of)) = line.step {
                let w = c.text_right(xr, mid, &format!("{at} / {of}"), 21.0, false, fg, 0.9);
                xr -= w.max(62.0) + 16.0;
            }
            let w = c.text_right(xr, mid, &line.value, 21.0, false, fg, 1.0);
            xr -= w + 16.0;
        }
        Control::Toggle(on) => {
            let (t0, t1) = (xr - 62.0, xr);
            let bg = if on { (ACCENT, 1.0) } else if line.selected { (DARK, 0.25) } else { (WHITE, 0.25) };
            c.round(t0, mid - 12.0, t1, mid + 12.0, 12.0, bg.0, bg.1, None);
            let kx = if on { t1 - 4.0 - 18.0 } else { t0 + 4.0 };
            c.round(kx, mid - 9.0, kx + 18.0, mid + 9.0, 9.0, WHITE, 1.0, None);
            xr -= 62.0 + 16.0;
            let w = c.text_right(xr, mid, &line.value, 21.0, false, fg, 1.0);
            xr -= w + 16.0;
        }
        Control::Slider(f) => {
            let w = c.text_right(xr, mid, &line.value, 21.0, false, fg, 1.0);
            xr -= w.max(62.0) + 16.0;
            let (b0, b1) = (xr - 190.0, xr);
            let track = if line.selected { (DARK, 0.25) } else { (WHITE, 0.25) };
            c.rect(b0, mid - 4.0, b1, mid + 4.0, track.0, track.1);
            c.rect(b0, mid - 4.0, b0 + 190.0 * f.clamp(0.0, 1.0), mid + 4.0, ACCENT, 1.0);
            xr -= 190.0 + 16.0;
        }
    }
    if let Some((text, tag)) = &line.tag {
        let w = c.measure(text, 13.0, true) + 16.0;
        let (bg, bga, tc) = match (tag, line.selected) {
            (Tag::Now, false) => (GREEN_BG, 0.22, GREEN),
            (Tag::Later, false) => (ORANGE_BG, 0.22, ORANGE),
            (Tag::Now, true) => (DARK, 1.0, GREEN),
            (Tag::Later, true) => (DARK, 1.0, ORANGE),
        };
        c.round(xr - w, mid - 12.0, xr, mid + 12.0, 4.0, bg, bga, None);
        c.text_mid(xr - w + 8.0, mid, text, 13.0, true, tc, 1.0);
    }
}

/// A value's height in the list at the right.
const VALUE_HEIGHT: f32 = 42.0;
/// The values shown however long the description is.
const VALUES_LEAST: usize = 5;
/// Where the right side's text ends.
const ABOUT_BOTTOM: f32 = 900.0;

/// The first value shown and how many: as many of `n` as `room` holds (no
/// fewer than [`VALUES_LEAST`]), with `focus` among them.
fn values_shown(n: usize, focus: usize, room: f32) -> (usize, usize) {
    let fit = (room.max(0.0) / VALUE_HEIGHT) as usize;
    let shown = fit.max(VALUES_LEAST).min(n);
    (focus.saturating_sub(shown / 2).min(n - shown), shown)
}

/// The selected option's heading, values and description, from `x0`, `w`
/// wide.
fn about(c: &mut Canvas, s: &Screen, x0: f32, w: f32) {
    c.text(x0, LIST_TOP, &s.about_title, 26.0, true, WHITE, 1.0);
    let under = LIST_TOP + c.line_height(26.0, true) + 10.0;
    c.rect(x0, under, x0 + w, under + 2.0, ACCENT, 1.0);
    let mut y = under + 2.0 + 18.0;
    let paragraphs: Vec<(Vec<String>, [u8; 3], f32)> = (s.about.iter().map(|p| (p, SOFT, 1.0)))
        .chain(s.note.iter().map(|p| (p, ACCENT, 1.0)))
        .chain(s.about_dim.iter().map(|p| (p, SOFT, 0.6)))
        .map(|(p, colour, a)| (c.wrap(p, 20.0, w), colour, a))
        .collect();
    if let Some(v) = s.values.as_ref().filter(|v| !v.names.is_empty()) {
        y -= 6.0;
        let text: f32 = paragraphs.iter().map(|(lines, ..)| lines.len() as f32 * 31.0 + 18.0).sum();
        let focus = v.marked.or(v.in_use).unwrap_or(0).min(v.names.len() - 1);
        let (first, shown) = values_shown(v.names.len(), focus, ABOUT_BOTTOM - y - 18.0 - text);
        if shown < v.names.len() {
            let mid = LIST_TOP + c.line_height(26.0, true) / 2.0;
            c.text_right(x0 + w, mid, &format!("{} / {}", focus + 1, v.names.len()), 18.0, false, WHITE, 0.7);
        }
        for (n, name) in v.names.iter().enumerate().skip(first).take(shown) {
            let (marked, in_use) = (v.marked == Some(n), v.in_use == Some(n));
            let mid = y + VALUE_HEIGHT / 2.0;
            if marked {
                c.rect(x0, y, x0 + w, y + VALUE_HEIGHT, WHITE, 1.0);
            } else {
                if in_use {
                    c.rect(x0, y, x0 + w, y + VALUE_HEIGHT, WHITE, 0.12);
                }
                c.rect(x0, y + VALUE_HEIGHT - 1.0, x0 + w, y + VALUE_HEIGHT, WHITE, 0.18);
            }
            c.text_mid(x0 + 18.0, mid, name, 20.0, false, if marked { DARK } else { WHITE }, 1.0);
            if in_use {
                let colour = if marked { [0xb0, 0x20, 0x58] } else { ACCENT };
                c.text_right(x0 + w - 18.0, mid, "EM USO", 14.0, true, colour, 1.0);
            }
            y += VALUE_HEIGHT;
        }
        y += 18.0;
    }
    for (lines, colour, a) in paragraphs {
        for line in lines {
            if y > ABOUT_BOTTOM {
                return;
            }
            c.text(x0, y, &line, 20.0, false, colour, a);
            y += 31.0;
        }
        y += 18.0;
    }
}

/// Draws `s` at the output's size.
pub(super) fn raster(s: &Screen, width: u32, height: u32) -> Picture {
    if super::screen_window() {
        return raster_window(s, width, height);
    }
    let k = (width as f32 / 1920.0).min(height as f32 / 1080.0);
    let (ox, oy) = ((width as f32 - 1920.0 * k) / 2.0, (height as f32 - 1080.0 * k) / 2.0);
    let mut c = Canvas { width, height, pixels: background(width, height, k), k, ox, oy };

    // The corner's line and the title.
    c.text_right(1880.0, 38.0, &s.corner, 14.0, false, WHITE, 0.6);
    let x = LEFT + c.text(LEFT, 22.0, &format!("{} ", s.title), 30.0, true, WHITE, 1.0);
    c.text(x, 22.0, &s.brand, 30.0, true, PINK, 1.0);

    // The tabs between LB and RB.
    let (ty, th) = (78.0, 34.0);
    let mid = ty + th / 2.0;
    let pill = |c: &mut Canvas, x: f32, label: &str| {
        let w = c.measure(label, 12.0, true) + 14.0;
        c.round(x, mid - 10.0, x + w, mid + 10.0, 8.0, WHITE, 1.0, Some(2.0));
        c.text_mid(x + 7.0, mid, label, 12.0, true, WHITE, 1.0);
        x + w
    };
    let mut x = pill(&mut c, LEFT, "LB") + 14.0;
    // As large as lets every tab stand in the one row (19 at most).
    let room = 1880.0 - 46.0 - x;
    let mut size = 19.0f32;
    while size > 11.0 && s.tabs.iter().map(|t| c.measure(t, size, true) + size * 1.7 + 6.0).sum::<f32>() > room {
        size -= 0.5;
    }
    for (i, name) in s.tabs.iter().enumerate() {
        let w = c.measure(name, size, true) + size * 1.7;
        let on = i == s.tab;
        c.slant(x, ty, x + w, ty + th, 6.0, WHITE, if on { 1.0 } else { 0.08 });
        c.text_mid(x + size * 0.85, mid, name, size, true, if on { DARK } else { TAB_TEXT }, 1.0);
        x += w + 6.0;
    }
    pill(&mut c, x + 8.0, "RB");

    // The list.
    let mut y = LIST_TOP;
    let bottom = LIST_TOP + LIST_HEIGHT as f32;
    for (n, item) in s.items.iter().enumerate() {
        match item {
            Item::Section(name) => {
                if n > 0 {
                    y += SECTION_GAP as f32;
                }
                if y + SECTION_HEIGHT as f32 > bottom {
                    break;
                }
                c.text(LEFT, y, name, 26.0, true, WHITE, 1.0);
                y += SECTION_HEIGHT as f32;
            }
            Item::Line(line) => {
                if y + ROW_HEIGHT as f32 > bottom {
                    break;
                }
                row(&mut c, y, line);
                y += ROW_HEIGHT as f32;
            }
        }
    }
    c.text(LEFT, 930.0, &s.count, 21.0, false, WHITE, 0.8);

    // The values and the description.
    about(&mut c, s, RIGHT_X, RIGHT_W);

    // The keys and the buttons.
    c.text(LEFT, 1030.0, &s.keys, 15.0, false, WHITE, 0.6);
    c.buttons(1880.0, 1043.0, &s.buttons);

    if let Some(d) = &s.dialog {
        c.rect_px(0.0, 0.0, width as f32, height as f32, [0, 0, 0], 0.55);
        let (w, x0) = (820.0, 960.0 - 410.0);
        let lines = c.wrap(&d.text, 20.0, w - 80.0);
        let h = 70.0 + 50.0 + lines.len() as f32 * 31.0 + 30.0 + 60.0;
        let y0 = 540.0 - h / 2.0;
        c.round(x0, y0, x0 + w, y0 + h, 10.0, DARK, 0.97, None);
        c.round(x0, y0, x0 + w, y0 + h, 10.0, ACCENT, 1.0, Some(2.0));
        let tw = c.measure(&d.title, 26.0, true);
        c.text(960.0 - tw / 2.0, y0 + 36.0, &d.title, 26.0, true, WHITE, 1.0);
        let mut y = y0 + 36.0 + 50.0;
        for line in &lines {
            let lw = c.measure(line, 20.0, false);
            c.text(960.0 - lw / 2.0, y, line, 20.0, false, SOFT, 1.0);
            y += 31.0;
        }
        let bw = c.buttons_width(&d.buttons);
        c.buttons(960.0 + bw / 2.0, y0 + h - 44.0, &d.buttons);
    }

    Picture { width, height, pixels: c.pixels }
}


/// The menu in a window at the right side ([`super::screen_window`]): the
/// list with its title, tabs, keys and buttons, without the description, at
/// seven tenths of the full page's size, over a darker background with an
/// edge in the brand's colour.
fn raster_window(s: &Screen, width: u32, height: u32) -> Picture {
    const W: f32 = LEFT * 2.0 + LIST_W;
    const H: f32 = 1080.0;
    let k = (width as f32 / 1920.0).min(height as f32 / 1080.0) * 0.7;
    let (pw, ph) = (((W * k).ceil() as u32).min(width), ((H * k).ceil() as u32).min(height));
    let mut pixels = background(pw, ph, k);
    for p in &mut pixels {
        *p = mix(*p, [0x14, 0x06, 0x16], 0.45);
    }
    let mut c = Canvas { width: pw, height: ph, pixels, k, ox: 0.0, oy: 0.0 };
    let right = LEFT + LIST_W;

    c.text_right(right, 38.0, &s.corner, 14.0, false, WHITE, 0.6);
    let x = LEFT + c.text(LEFT, 22.0, &format!("{} ", s.title), 30.0, true, WHITE, 1.0);
    c.text(x, 22.0, &s.brand, 30.0, true, PINK, 1.0);

    // The tabs, smaller than the page's, in as many rows as they need.
    let widths: Vec<f32> = s.tabs.iter().map(|t| c.measure(t, 15.0, true) + 20.0).collect();
    let mut places = Vec::with_capacity(widths.len());
    let (mut x, mut at) = (LEFT, 0);
    for w in &widths {
        if x > LEFT && x + w > right {
            (x, at) = (LEFT, at + 1);
        }
        places.push((x, at));
        x += w + 4.0;
    }
    let (top, step, th) = if at == 0 { (78.0, 0.0, 34.0) } else { (66.0, 27.0, 24.0) };
    for (i, name) in s.tabs.iter().enumerate() {
        let (x, ty) = (places[i].0, top + step * places[i].1 as f32);
        let on = i == s.tab;
        c.slant(x, ty, x + widths[i], ty + th, 6.0, WHITE, if on { 1.0 } else { 0.08 });
        c.text_mid(x + 10.0, ty + th / 2.0, name, 15.0, true, if on { DARK } else { TAB_TEXT }, 1.0);
    }

    // While a value is chosen, the values take the rows' place.
    let choosing = s.values.as_ref().is_some_and(|v| v.marked.is_some());
    if choosing {
        about(&mut c, s, LEFT, LIST_W);
    } else {
        let mut y = LIST_TOP;
        let bottom = LIST_TOP + LIST_HEIGHT as f32;
        for (n, item) in s.items.iter().enumerate() {
            match item {
                Item::Section(name) => {
                    if n > 0 {
                        y += SECTION_GAP as f32;
                    }
                    if y + SECTION_HEIGHT as f32 > bottom {
                        break;
                    }
                    c.text(LEFT, y, name, 26.0, true, WHITE, 1.0);
                    y += SECTION_HEIGHT as f32;
                }
                Item::Line(line) => {
                    if y + ROW_HEIGHT as f32 > bottom {
                        break;
                    }
                    row(&mut c, y, line);
                    y += ROW_HEIGHT as f32;
                }
            }
        }
    }
    c.text(LEFT, 930.0, &s.count, 21.0, false, WHITE, 0.8);
    if let Some(note) = s.note.as_ref().filter(|_| !choosing) {
        c.text(LEFT, 970.0, note, 18.0, false, ACCENT, 1.0);
    }
    // Above the buttons, which take the width at the bottom.
    let mut size = 15.0f32;
    while size > 10.0 && c.measure(&s.keys, size, false) > LIST_W {
        size -= 0.5;
    }
    c.text(LEFT, 998.0, &s.keys, size, false, WHITE, 0.6);
    c.buttons(right, 1043.0, &s.buttons);

    if let Some(d) = &s.dialog {
        c.rect_px(0.0, 0.0, pw as f32, ph as f32, [0, 0, 0], 0.55);
        let cx = W / 2.0;
        let (w, x0) = (W - 80.0, 40.0);
        let lines = c.wrap(&d.text, 20.0, w - 80.0);
        let h = 70.0 + 50.0 + lines.len() as f32 * 31.0 + 30.0 + 60.0;
        let y0 = 540.0 - h / 2.0;
        c.round(x0, y0, x0 + w, y0 + h, 10.0, DARK, 0.97, None);
        c.round(x0, y0, x0 + w, y0 + h, 10.0, ACCENT, 1.0, Some(2.0));
        let tw = c.measure(&d.title, 26.0, true);
        c.text(cx - tw / 2.0, y0 + 36.0, &d.title, 26.0, true, WHITE, 1.0);
        let mut y = y0 + 36.0 + 50.0;
        for line in &lines {
            let lw = c.measure(line, 20.0, false);
            c.text(cx - lw / 2.0, y, line, 20.0, false, SOFT, 1.0);
            y += 31.0;
        }
        let bw = c.buttons_width(&d.buttons);
        c.buttons(cx + bw / 2.0, y0 + h - 44.0, &d.buttons);
    }

    // The window's edge.
    let (fw, fh) = (pw as f32, ph as f32);
    for (x0, y0, x1, y1) in [(0.0, 0.0, fw, 2.0), (0.0, fh - 2.0, fw, fh), (0.0, 0.0, 2.0, fh), (fw - 2.0, 0.0, fw, fh)] {
        c.rect_px(x0, y0, x1, y1, ACCENT, 0.9);
    }

    Picture { width: pw, height: ph, pixels: c.pixels }
}
#[cfg(test)]
mod preview {
    use super::*;

    #[test]
    fn the_marked_value_is_always_among_those_shown() {
        for n in 1..30 {
            for focus in 0..n {
                for room in [-50.0, 0.0, 100.0, 400.0, 2000.0] {
                    let (first, shown) = values_shown(n, focus, room);
                    assert!(shown >= 1 && first + shown <= n);
                    assert!((first..first + shown).contains(&focus), "{n} {focus} {room}");
                }
            }
        }
    }

    /// Writes the page as a picture (`ROCKSTCHE_SCREEN_PREVIEW`, a .bmp
    /// path; 1920 x 1080 unless `ROCKSTCHE_SCREEN_SIZE` is `WxH`), to look
    /// at the layout off the game.
    #[test]
    #[ignore]
    fn write_preview() {
        let Ok(path) = std::env::var("ROCKSTCHE_SCREEN_PREVIEW") else { return };
        let (w, h) = std::env::var("ROCKSTCHE_SCREEN_SIZE")
            .ok()
            .and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
            .unwrap_or((1920u32, 1080u32));
        let line = |label: &str, value: &str, step, control, tag: Option<(&str, Tag)>, selected| {
            Item::Line(Line {
                label: label.to_owned(),
                value: value.to_owned(),
                step,
                control,
                tag: tag.map(|(t, g)| (t.to_owned(), g)),
                selected,
            })
        };
        let dialog = std::env::var_os("ROCKSTCHE_SCREEN_DIALOG").is_some();
        let mut s = Screen {
            title: "CONFIGURAÇÕES".into(),
            brand: "ROCKSTCHE".into(),
            corner: "ROCKSTCHE · F10".into(),
            tabs: ["TELA", "UPSCALING E QUADROS", "DESEMPENHO", "IMAGEM", "MELHORIAS", "RAY TRACING", "TEXTURAS", "JOGO", "DUALSENSE", "MOUSE E TECLADO", "AVANÇADO"]
                .map(String::from)
                .to_vec(),
            tab: 0,
            items: vec![
                Item::Section("RESOLUÇÃO E UPSCALER".into()),
                line("Resolução", "3440x1440", Some((5, 10)), Control::Arrows, Some(("PRÓXIMA ABERTURA", Tag::Later)), true),
                line("Upscaler", "fsr", Some((4, 4)), Control::Arrows, None, false),
                line("Modo do upscaler", "qualidade", Some((2, 5)), Control::Arrows, None, false),
                line("Nitidez do upscaler", "0.4", None, Control::Slider(0.4), None, false),
                line("Escala de renderização", "jogo (1/1)", Some((1, 4)), Control::Arrows, None, false),
                Item::Section("QUALIDADE".into()),
                line("Detalhe de textura", "0", Some((2, 4)), Control::Arrows, None, false),
                line("TAA", "Sim", None, Control::Toggle(true), None, false),
                Item::Section("MOVIMENTO".into()),
                line("Desfoque de movimento", "Não", None, Control::Toggle(false), None, false),
            ],
            about_title: "RESOLUÇÃO".into(),
            about: vec!["Tamanho de saída do jogo: janela, back buffers e alvos dimensionados a partir dela.".into()],
            about_dim: vec![
                "Passa a valer na próxima inicialização.".into(),
                "Valor escolhido no launcher. Mudando aqui, a escolha vale também nas próximas aberturas.".into(),
            ],
            values: Some(Values {
                names: ["padrão (DLSS ou FSR)", "1280x720", "1600x900", "1920x1080", "2560x1440", "3440x1440", "3840x2160"]
                    .map(String::from)
                    .to_vec(),
                in_use: Some(5),
                marked: std::env::var_os("ROCKSTCHE_SCREEN_CHOOSING").map(|_| 3),
            }),
            note: None,
            count: "1 / 13".into(),
            buttons: vec![("RESTAURAR PADRÃO".into(), "X".into()), ("VOLTAR".into(), "B".into())],
            keys: "Teclado: cima e baixo escolhem  ·  Enter abre as opções  ·  Tab / PgDn / PgUp trocam a aba  ·  R restaura  ·  Esc ou F10 fecha".into(),
            dialog: dialog.then(|| Dialog {
                title: "RESTAURAR TUDO PARA O PADRÃO?".into(),
                text: "Todas as configurações deste menu voltam ao padrão. O que foi escolhido no launcher volta a valer na próxima abertura. Use se algo ficou ruim e você não sabe como voltar.".into(),
                buttons: vec![("CONFIRMAR".into(), "A".into()), ("CANCELAR".into(), "B".into())],
            }),
        };
        // The pad's tab, the longest of few.
        if std::env::var_os("ROCKSTCHE_SCREEN_PAD").is_some() {
            s.tab = 8;
            s.items = vec![
                Item::Section("GATILHOS".into()),
                line("Gatilhos do DualSense", "Sim", None, Control::Toggle(true), None, false),
                line("Força do gatilho esquerdo (L2)", "médio", Some((3, 4)), Control::Arrows, None, true),
                line("Força do gatilho direito (R2)", "padrão (forte)", None, Control::Arrows, None, false),
                line("Sensação dos gatilhos", "padrão (vibração)", None, Control::Arrows, None, false),
                Item::Section("VIBRAÇÃO E ANALÓGICOS (QUALQUER CONTROLE)".into()),
                line("Força da vibração", "padrão (100%)", None, Control::Arrows, None, false),
                line("Zona morta do analógico esquerdo", "10%", Some((4, 8)), Control::Arrows, None, false),
                line("Zona morta do analógico direito", "padrão (desativado)", None, Control::Arrows, None, false),
                Item::Section("LUZ, LEITURA E BOTÕES".into()),
                line("Luz do DualSense", "padrão (do controle)", None, Control::Arrows, None, false),
                line("Ler o controle de PlayStation direto", "padrão (automático)", None, Control::Arrows, None, false),
                line("Desenho dos botões", "PlayStation", Some((1, 3)), Control::Arrows, Some(("PRÓXIMA ABERTURA", Tag::Later)), false),
            ];
            s.about_title = "FORÇA DO GATILHO ESQUERDO (L2)".into();
            s.about = vec!["Quanto o L2 resiste ou treme no controle de PS5. Muda na hora.".into()];
            s.about_dim = vec![];
            s.values = Some(Values {
                names: ["padrão (forte)", "desativado", "fraco", "médio", "forte"].map(String::from).to_vec(),
                in_use: Some(3),
                marked: None,
            });
            s.count = "2 / 10".into();
        }
        let p = if std::env::var_os("ROCKSTCHE_SCREEN_WINDOW").is_some() {
            raster_window(&s, w, h)
        } else {
            raster(&s, w, h)
        };
        let row = (p.width * 3).next_multiple_of(4);
        let size = 54 + row * p.height;
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&(p.width as i32).to_le_bytes());
        out.extend_from_slice(&(-(p.height as i32)).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&[0; 24]);
        for y in 0..p.height {
            for x in 0..p.width {
                let [r, g, b] = p.pixels[(y * p.width + x) as usize];
                out.extend_from_slice(&[b, g, r]);
            }
            out.resize(out.len() + (row - p.width * 3) as usize, 0);
        }
        std::fs::write(path, out).unwrap();
    }
}
