//! How the F3 panel is drawn: rows of text on a grid of characters, bars and
//! meters, with the font of [`super::font`].

use super::font;
use crate::Picture;

/// The colour of a span of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Heading,
    Text,
    Dim,
    /// A figure as it stands.
    Value,
    /// A figure that is a problem.
    Bad,
    /// What runs now.
    Good,
    /// A colour of its own (the memory's pools).
    Rgb([u8; 3]),
}

/// What a row is, which sets its height.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Band {
    Plain,
    /// A bar graph across the row, oldest bar first, the newest against the
    /// right margin: each bar's height (255 the row's) and colour. Its spans
    /// are not drawn.
    Bars(Vec<(u8, Tone)>),
    /// A row of two lines' height whose first span is drawn at twice the size
    /// (each of its characters takes two columns); the others stand on its
    /// baseline.
    Head,
    /// A thin bar across the row, `thick` pixels high before scaling, a pixel
    /// below the row's top: a dim track, the parts laid on it from the left
    /// (each's length in 65,535ths of the track, and its colour), and a light
    /// mark across the row's height at `mark` (the same scale). The row is
    /// three pixels higher than the bar. Its spans are not drawn.
    Meter { parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8 },
}

/// Text at a column of the panel's grid.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Span {
    pub column: u16,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub band: Band,
    pub spans: Vec<Span>,
}

/// Rows of spans on a grid `columns` characters wide (what is past the edge
/// is cut).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
}

/// A cell of the grid before scaling: the smoothed glyph and a pixel of space
/// on either side of it.
const CELL: u32 = font::WIDE as u32 + 2;
/// An unmarked glyph's height, and how far down its baseline is.
const GLYPH: u32 = (font::TALL - font::ABOVE) as u32;
const BASELINE: u32 = 14;
const ROW: u32 = 22;
const MARGIN: u32 = 12;
/// A bar of the graph and the gap after it.
const BAR: u32 = 2;
const STEP: u32 = 3;
/// How many bars a panel `columns` wide has room for.
pub(super) const fn bars(columns: u16) -> usize {
    (columns as u32 * CELL / STEP) as usize
}

const BACKGROUND: [u8; 3] = [14, 12, 14];
const RULE: [u8; 3] = [72, 40, 40];
const MARK: [u8; 3] = [238, 241, 246];

fn colour(tone: Tone) -> [u8; 3] {
    match tone {
        Tone::Heading => [238, 241, 246],
        Tone::Text => [214, 220, 230],
        Tone::Dim => [128, 138, 152],
        Tone::Value => [255, 184, 108],
        Tone::Bad => [255, 96, 80],
        Tone::Good => [132, 204, 148],
        Tone::Rgb(colour) => colour,
    }
}

fn height(band: &Band) -> u32 {
    match band {
        Band::Bars(_) | Band::Head => 2 * ROW,
        Band::Meter { thick, .. } => u32::from(*thick) + 3,
        Band::Plain => ROW,
    }
}

/// The picture being drawn, in whole pixels.
struct Paper {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 3]>,
    alpha: Vec<u8>,
}

impl Paper {
    fn fill(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 3]) {
        let (x0, x1) = (x0.min(self.width) as usize, x1.min(self.width) as usize);
        if x0 >= x1 {
            return;
        }
        for y in y0..y1.min(self.height) {
            let row = y as usize * self.width as usize;
            self.pixels[row + x0..row + x1].fill(colour);
            self.alpha[row + x0..row + x1].fill(255);
        }
    }

    /// Lays `colour` over a pixel by `cover`, 0 to 1.
    fn lay(&mut self, x: u32, y: u32, colour: [u8; 3], cover: f32) {
        let at = y as usize * self.width as usize + x as usize;
        let mix = |under: u8, over: u8| (f32::from(under) + (f32::from(over) - f32::from(under)) * cover).round() as u8;
        let under = self.pixels[at];
        self.pixels[at] = std::array::from_fn(|n| mix(under[n], colour[n]));
        self.alpha[at] = mix(self.alpha[at], 255);
    }
}

impl Panel {
    /// The panel's size in pixels before scaling.
    pub fn size(&self) -> (u32, u32) {
        let rows: u32 = self.rows.iter().map(|r| height(&r.band)).sum();
        (2 * MARGIN + u32::from(self.columns) * CELL, 2 * MARGIN + rows)
    }

    /// Draws it `scale` times as large, the background see-through as
    /// `opacity` (percent) says. An edge is its place before scaling times the
    /// scale, rounded to a pixel. A glyph's pixels are laid over the picture
    /// by how much of each of the picture's they cover, so text keeps its
    /// shape at a scale that is not whole; at a whole scale every pixel is
    /// covered wholly or not at all.
    pub fn draw(&self, scale: f32, opacity: u32) -> Picture {
        let (w, h) = self.size();
        // Bound allocations even if a caller passes an invalid output size.
        let scale = if scale.is_finite() { scale.clamp(0.1, 16.0) } else { 1.0 };
        let px = |v: u32| (v as f32 * scale).round() as u32;
        let (width, height_px) = (px(w).max(1), px(h).max(1));
        let one = px(1).max(1);
        let alpha = ((opacity.clamp(40, 100) * 255 + 50) / 100) as u8;
        let under = BACKGROUND.map(|v| ((u16::from(v) * u16::from(alpha) + 127) / 255) as u8);
        let pixels = width as usize * height_px as usize;
        let mut paper = Paper { width, height: height_px, pixels: vec![under; pixels], alpha: vec![alpha; pixels] };
        let mut y = MARGIN;
        for row in &self.rows {
            let rh = height(&row.band);
            match &row.band {
                Band::Bars(bars) => {
                    // A baseline, and the bars standing on it.
                    let (left, right) = (MARGIN, w - MARGIN);
                    let base = y + rh - 1;
                    paper.fill(px(left), px(base), px(right), px(y + rh), RULE);
                    let shown = bars.len().min(((right - left) / STEP) as usize);
                    let mut x = right - shown as u32 * STEP;
                    for &(tall, tone) in &bars[bars.len() - shown..] {
                        let bar = (u32::from(tall) * (rh - 2) / 255).max(u32::from(tall > 0));
                        paper.fill(px(x), px(base - bar), px(x + BAR), px(base), colour(tone));
                        x += STEP;
                    }
                }
                Band::Meter { parts, mark, thick } => {
                    let (left, right) = (px(MARGIN), px(w - MARGIN));
                    let top = px(y + 1);
                    let bottom = px(y + 1 + u32::from(*thick)).max(top + 1);
                    paper.fill(left, top, right, bottom, RULE);
                    let along = |at: u64| left + (at * u64::from(right - left) / u64::from(u16::MAX)) as u32;
                    let mut at = 0u64;
                    for &(len, colour) in parts {
                        let next = (at + u64::from(len)).min(u64::from(u16::MAX));
                        paper.fill(along(at), top, along(next), bottom, colour);
                        at = next;
                    }
                    if let Some(mark) = mark {
                        let x = along(u64::from(*mark)).min(right - one);
                        paper.fill(x, px(y), x + one, px(y + rh), MARK);
                    }
                }
                Band::Plain | Band::Head => {
                    // Glyphs sit in the middle of their row.
                    let head = row.band == Band::Head;
                    let first = y + rh.saturating_sub(GLYPH * if head { 2 } else { 1 }) / 2;
                    for (n, span) in row.spans.iter().enumerate() {
                        let (big, top) = match (head, n) {
                            (true, 0) => (2, first),
                            (true, _) => (1, first + BASELINE),
                            (false, _) => (1, first),
                        };
                        self.text(&mut paper, scale, span, top, big);
                    }
                }
            }
            y += rh;
        }
        Picture { width, height: height_px, pixels: paper.pixels, alpha: paper.alpha, corner: 0 }
    }

    fn text(&self, paper: &mut Paper, scale: f32, span: &Span, top: u32, big: u32) {
        let ink = colour(span.tone);
        // The picture's pixels for one of the glyph's.
        let k = scale * big as f32;
        let px = |v: u32| (v as f32 * scale).round() as u32;
        let y0 = px(top.saturating_sub(font::ABOVE as u32 * big));
        let y1 = px(top + GLYPH * big).min(paper.height);
        let mut column = u32::from(span.column);
        for c in span.text.chars() {
            if column + big > u32::from(self.columns) {
                break;
            }
            let left = MARGIN + column * CELL + big;
            column += big;
            if c == ' ' {
                continue;
            }
            let glyph = font::glyph(c);
            let (x0, x1) = (px(left), px(left + font::WIDE as u32 * big).min(paper.width));
            for y in y0..y1 {
                let (v0, v1) = ((y - y0) as f32 / k, (y + 1 - y0) as f32 / k);
                for x in x0..x1 {
                    let (u0, u1) = ((x - x0) as f32 / k, (x + 1 - x0) as f32 / k);
                    let mut cover = 0.0f32;
                    for gy in (v0 as usize)..font::TALL.min(v1.ceil() as usize) {
                        let tall = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                        for gx in (u0 as usize)..font::WIDE.min(u1.ceil() as usize) {
                            if glyph[gy][gx] {
                                cover += tall * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                            }
                        }
                    }
                    let cover = (cover / ((u1 - u0) * (v1 - v0))).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        paper.lay(x, y, ink, cover);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(band: Band, text: &str) -> Row {
        Row { band, spans: vec![Span { column: 0, text: text.into(), tone: Tone::Text }] }
    }

    #[test]
    fn a_picture_has_the_panels_size_and_the_text_stays_inside() {
        let rows = vec![
            row(Band::Head, "144"),
            row(Band::Plain, "ação ÁÉÇ, um texto longo demais para a linha"),
            row(Band::Bars(vec![(255, Tone::Bad); 400]), ""),
            row(Band::Meter { parts: vec![(40_000, [1, 2, 3]); 3], mark: Some(u16::MAX), thick: 4 }, ""),
        ];
        let panel = Panel { columns: 12, rows };
        assert_eq!(panel.size(), (2 * MARGIN + 12 * CELL, 2 * MARGIN + 2 * ROW + ROW + 2 * ROW + 7));
        for scale in [0.5, 0.625, 1.0, 1.5, 2.0, 2.375] {
            let picture = panel.draw(scale, 100);
            let (w, h) = panel.size();
            assert_eq!((picture.width, picture.height), ((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32));
            assert_eq!(picture.pixels.len(), (picture.width * picture.height) as usize);
            // Nothing in the margins.
            let margin = (MARGIN as f32 * scale) as u32 - 1;
            for (i, pixel) in picture.pixels.iter().enumerate() {
                let (x, y) = (i as u32 % picture.width, i as u32 / picture.width);
                if x < margin || x >= picture.width - margin || y < margin || y >= picture.height - margin {
                    assert_eq!(*pixel, BACKGROUND, "{x} {y} at {scale}");
                }
            }
            assert!(picture.alpha.iter().all(|&a| a == 255));
        }
        // Text and bars stay solid over a background one sees through.
        let picture = panel.draw(1.0, 40);
        assert_eq!(picture.alpha[0], 102);
        assert!(picture.pixels.iter().zip(&picture.alpha).any(|(p, &a)| *p == colour(Tone::Bad) && a == 255));
    }

    #[test]
    fn a_whole_scale_draws_each_pixel_of_a_glyph_wholly() {
        let panel = Panel { columns: 3, rows: vec![row(Band::Plain, "é8~")] };
        for scale in [1.0, 2.0] {
            let text = colour(Tone::Text);
            assert!(panel.draw(scale, 100).pixels.iter().all(|p| [text, BACKGROUND].contains(p)));
        }
    }
}
