//! The gourd (cuia) of the shader preparation's card: mate foam, the silver
//! straw and rim, and the brand's letter burnt into its side.

use crate::canvas::Canvas;
use crate::geometry::{Point, Rect, Size};
use crate::text::{self, Face, TextStyle};
use crate::theme::Rgb;

/// Its size with `size` as the height: the drawing is 100 x 112.
pub(crate) const RATIO: f32 = 100.0 / 112.0;

const STEPS: usize = 6;
const MIDDLE: f32 = 44.0;
/// The right half of the outline: how far from the middle, at which height.
const SIDE: [(f32, f32); 10] = [
    (27.0, 39.0), (23.5, 46.0), (21.5, 54.0), (24.0, 63.0), (30.0, 73.0),
    (33.0, 83.0), (31.0, 93.0), (24.0, 101.0), (14.0, 106.0), (0.0, 107.5),
];
const LEAVES: [(f32, f32); 9] = [
    (17.0, 40.0), (18.0, 31.0), (24.0, 22.0), (33.0, 17.0), (42.0, 18.0),
    (50.0, 24.0), (58.0, 30.0), (68.0, 33.0), (71.0, 40.0),
];
const STRAW: [(f32, f32); 5] = [(50.0, 42.0), (60.0, 27.0), (70.0, 12.5), (76.0, 7.0), (86.0, 4.5)];

const BROWN: Rgb = Rgb::hex(0x8c4a22);
const DARK: Rgb = Rgb::hex(0x5e2d14);
const LIGHT: Rgb = Rgb::hex(0xc77f45);
const GREEN: Rgb = Rgb::hex(0x7fb23c);
const GREEN_LIGHT: Rgb = Rgb::hex(0xb5da63);
const GREEN_DARK: Rgb = Rgb::hex(0x54812a);
const SILVER: Rgb = Rgb::hex(0xc9ced8);
const SILVER_LIGHT: Rgb = Rgb::hex(0xffffff);
const SILVER_DARK: Rgb = Rgb::hex(0x858c9c);
const GOLD: Rgb = Rgb::hex(0xffbe6e);

/// A curve through all of `points`.
fn curve(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut path = Vec::with_capacity(points.len() * STEPS);
    for i in 0..points.len().saturating_sub(1) {
        let p = |k: usize| points[k.min(points.len() - 1)];
        let (a, b, c, d) = (p(i.saturating_sub(1)), p(i), p(i + 1), p(i + 2));
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32;
            let on = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            path.push((on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1)));
        }
    }
    path.extend(points.last());
    path
}

/// The gourd, its left top at `at`, `height` tall.
pub(crate) fn draw(canvas: &mut Canvas, at: Point, height: f32) {
    if !height.is_finite() || height <= 0.0 {
        return;
    }
    let unit = height / 112.0;
    let place = |(x, y): (f32, f32)| Point::new(at.x + x * unit, at.y + y * unit);
    let places = |points: &[(f32, f32)]| points.iter().map(|&p| place(p)).collect::<Vec<_>>();
    let bar = |x: f32, y: f32, width: f32, height: f32| Rect::new(at.x + x * unit, at.y + y * unit, width * unit, height * unit);

    // The mate, heaped at one side, and the straw in it.
    let leaves = curve(&LEAVES);
    canvas.polygon(&places(&leaves), GREEN);
    canvas.line(&places(&curve(&[(22.0, 31.0), (27.0, 24.0), (34.0, 20.5), (41.0, 21.5)])), 3.0 * unit, GREEN_LIGHT);
    for (x, y) in [(30.0, 30.0), (39.0, 27.0), (46.0, 32.0), (25.0, 35.0), (36.0, 35.0), (57.0, 35.0)] {
        canvas.circle(place((x, y)), 1.5 * unit, GREEN_DARK);
    }
    let straw = curve(&STRAW);
    canvas.line(&places(&straw), 6.0 * unit, SILVER_DARK);
    canvas.line(&places(&straw), 3.6 * unit, SILVER);
    canvas.line(&places(&[(80.0, 5.7), (87.0, 4.4)]), 6.4 * unit, GOLD);
    canvas.line(&places(&[(62.4, 23.6), (64.6, 20.4)]), 8.4 * unit, GOLD);

    // The gourd, lit from the left.
    let side = curve(&SIDE);
    let mut body = side.iter().map(|&(x, y)| (MIDDLE + x, y)).collect::<Vec<_>>();
    body.extend(side.iter().rev().map(|&(x, y)| (MIDDLE - x, y)));
    canvas.polygon(&places(&body), BROWN);
    let mut shade = side.iter().map(|&(x, y)| (MIDDLE + x, y)).collect::<Vec<_>>();
    shade.extend(side.iter().rev().map(|&(x, y)| (MIDDLE + x * 0.55, y)));
    canvas.polygon(&places(&shade), DARK);
    canvas.line(&places(&curve(&[(24.5, 55.0), (21.0, 65.0), (17.0, 74.0), (15.5, 83.0), (17.0, 90.0)])), 3.2 * unit, LIGHT);

    // The foot and the rim, of silver.
    canvas.rounded(bar(MIDDLE - 17.0, 104.0, 34.0, 6.0), 3.0 * unit, SILVER_DARK);
    canvas.rounded(bar(MIDDLE - 15.0, 104.0, 22.0, 3.0), 1.5 * unit, SILVER);
    canvas.rounded(bar(MIDDLE - 30.0, 37.0, 60.0, 8.0), 4.0 * unit, SILVER_DARK);
    canvas.rounded(bar(MIDDLE - 30.0, 37.0, 60.0, 5.4), 2.7 * unit, SILVER);
    canvas.rounded(bar(MIDDLE - 25.0, 38.4, 26.0, 1.8), 0.9 * unit, SILVER_LIGHT);

    let letter = TextStyle::new(Face::MenuBold, 27.0 * unit);
    let x = at.x + (MIDDLE - 2.0) * unit - text::measure("R", letter) / 2.0;
    canvas.text(Point::new(x, text::baseline(at.y + 81.0 * unit, letter)), "R", letter, GOLD);
}

/// How large it is, `height` tall.
pub(crate) fn size(height: f32) -> Size {
    Size::new(height * RATIO, height)
}
