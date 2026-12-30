//! The simple F3 panel: the frame rate, large, and how busy the graphics card
//! and the processor are, a bar each, in the menu's colours.

use super::PerfView;
use super::rows::whole;
use crate::canvas::{Canvas, Picture};
use crate::geometry::{Point, Rect, Size};
use crate::text::{self, Face, TextStyle};
use crate::theme::Rgb;

/// Always the same, whatever the figures: the panel never moves.
pub(super) const SIZE: Size = Size { width: 248.0, height: 124.0 };
const CORNER: f32 = 12.0;
const SIDE: f32 = 18.0;
/// The brand's line along the top.
const LINE: f32 = 3.0;

const RATE: TextStyle = TextStyle::new(Face::MenuBold, 44.0);
const UNIT: TextStyle = TextStyle::new(Face::MenuBold, 16.0);
const LABEL: TextStyle = TextStyle::new(Face::MenuBold, 15.0);
const FIGURE: TextStyle = TextStyle::new(Face::MenuBold, 16.0);
/// The middle of the rate, and of the two bars' rows.
const RATE_AT: f32 = 35.0;
const ROWS_AT: [f32; 2] = [74.0, 101.0];
/// Where a bar starts, how long and how thick it is.
const BAR_AT: f32 = 62.0;
const BAR: Size = Size { width: 114.0, height: 8.0 };

const NIGHT: Rgb = Rgb::hex(0x170d1b);
const TRACK: Rgb = Rgb::hex(0x3d2a42);
const WHITE: Rgb = Rgb::hex(0xffffff);
const SOFT: Rgb = Rgb::hex(0xd9c3da);
const PINK: Rgb = Rgb::hex(0xff5a8c);
const ORANGE: Rgb = Rgb::hex(0xffbe6e);
const VIOLET: Rgb = Rgb::hex(0x8f6bff);
const BLUE: Rgb = Rgb::hex(0x53c7ff);
const RED: Rgb = Rgb::hex(0xff5a4a);
const GREEN: Rgb = Rgb::hex(0xa8ffc0);
const GREEN_BG: Rgb = Rgb::hex(0x24523a);

/// A processor this busy holds the frame rate back.
const CPU_FULL: f32 = 90.0;

/// A row under the rate: what it is of, how busy it is (percent), and its
/// bar's two colours.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Gauge {
    label: &'static str,
    percent: Option<f32>,
    colours: [Rgb; 2],
    problem: bool,
}

impl Gauge {
    fn figure(&self) -> String {
        self.percent.map_or("-".to_owned(), |p| format!("{}%", whole(p.min(100.0))))
    }

    /// How much of the bar is full, 0 to 1.
    fn part(&self) -> f32 {
        self.percent.filter(|p| p.is_finite()).map_or(0.0, |p| (p / 100.0).clamp(0.0, 1.0))
    }
}

fn gauges(view: &PerfView) -> [Gauge; 2] {
    let cpu = view.cpu.map(|cpu| cpu.pc);
    let full = cpu.is_some_and(|p| p >= CPU_FULL);
    let say = view.words.0;
    [
        Gauge { label: say("GPU"), percent: view.gpu_percent, colours: [PINK, ORANGE], problem: false },
        Gauge { label: say("CPU"), percent: cpu, colours: if full { [RED, ORANGE] } else { [VIOLET, BLUE] }, problem: full },
    ]
}

/// The title's own rate, and what the screen shows while frames are generated.
fn rates(view: &PerfView) -> (String, Option<String>) {
    let shown = view.frame_generation.as_ref().map(|fg| whole(fg.fps));
    (view.fps.map_or("-".to_owned(), whole), shown)
}

pub(super) fn draw(view: &PerfView, scale: f32, opacity: u32) -> Picture {
    let mut canvas = Canvas::panel(SIZE, scale, NIGHT, opacity);
    canvas.gradient(Rect::new(0.0, 0.0, SIZE.width, LINE), 0.0, PINK, ORANGE);
    let right = SIZE.width - SIDE;

    let (rate, shown) = rates(view);
    let base = text::baseline(RATE_AT, RATE);
    canvas.text(Point::new(SIDE - 2.0, base), &rate, RATE, WHITE);
    let after = SIDE - 2.0 + text::measure(&rate, RATE) + 7.0;
    canvas.text(Point::new(after, base), "FPS", UNIT, PINK);
    let after = after + text::measure("FPS", UNIT);
    // What reaches the screen, in a pill at the right, where there is room.
    if let Some(shown) = shown {
        let (figure, mark) = (text::measure(&shown, UNIT), text::measure("FG", LABEL));
        let pill = Rect::new(right - (figure + mark + 26.0), RATE_AT - 14.0, figure + mark + 26.0, 28.0);
        if pill.x >= after + 6.0 {
            canvas.rounded(pill, pill.height / 2.0, GREEN_BG);
            canvas.text(Point::new(pill.x + 10.0, text::baseline(RATE_AT, UNIT)), &shown, UNIT, WHITE);
            canvas.text(Point::new(pill.x + 16.0 + figure, text::baseline(RATE_AT, LABEL)), "FG", LABEL, GREEN);
        }
    }

    for (gauge, middle) in gauges(view).into_iter().zip(ROWS_AT) {
        let name = text::fit(gauge.label, LABEL, BAR_AT - SIDE - 4.0);
        canvas.text(Point::new(SIDE, text::baseline(middle, LABEL)), &name, LABEL, SOFT);
        let track = Rect::new(BAR_AT, middle - BAR.height / 2.0, BAR.width, BAR.height);
        canvas.rounded(track, BAR.height / 2.0, TRACK);
        if gauge.part() > 0.0 {
            // Never shorter than its round ends.
            let full = Rect { width: (track.width * gauge.part()).max(BAR.height), ..track };
            canvas.gradient(full, BAR.height / 2.0, gauge.colours[0], gauge.colours[1]);
        }
        let figure = gauge.figure();
        let at = Point::new(right - text::measure(&figure, FIGURE), text::baseline(middle, FIGURE));
        canvas.text(at, &figure, FIGURE, if gauge.problem { RED } else { WHITE });
    }
    canvas.finish(CORNER)
}

#[cfg(test)]
mod tests {
    use super::super::{Cpu, FrameGeneration};
    use super::*;

    fn view() -> PerfView {
        PerfView {
            fps: Some(41.2),
            gpu_percent: Some(97.6),
            cpu: Some(Cpu { own: 37.4, pc: 45.0, busiest_thread: Some(92.0) }),
            ..PerfView::default()
        }
    }

    #[test]
    fn it_says_the_rate_and_how_busy_the_card_and_the_processor_are() {
        let mut v = view();
        assert_eq!(rates(&v), ("41".to_owned(), None));
        let said = |v: &PerfView| gauges(v).map(|g| format!("{} {}", g.label, g.figure()));
        assert_eq!(said(&v), ["GPU 98%", "CPU 45%"]);
        v.frame_generation = Some(FrameGeneration { backend: "FSR".into(), ratio: 2.0, fps: 82.0 });
        assert_eq!(rates(&v), ("41".to_owned(), Some("82".to_owned())));
        // A full card is what one wants, a full processor is a problem.
        v.gpu_percent = Some(100.4);
        v.cpu = Some(Cpu { own: 90.0, pc: 96.0, busiest_thread: None });
        assert_eq!(gauges(&v).map(|g| g.problem), [false, true]);
        assert_eq!(gauges(&v).map(|g| g.part()), [1.0, 0.96]);
        // Nothing measured yet.
        assert_eq!(said(&PerfView::default()), ["GPU -", "CPU -"]);
        assert_eq!(rates(&PerfView::default()).0, "-");
    }

    #[test]
    fn it_keeps_its_size_and_its_round_corners_whatever_the_figures() {
        let mut wild = view();
        wild.fps = Some(f32::MAX);
        wild.gpu_percent = Some(f32::NAN);
        wild.cpu = Some(Cpu { own: f32::NAN, pc: 900.0, busiest_thread: None });
        wild.frame_generation = Some(FrameGeneration { backend: "x".into(), ratio: 4.0, fps: f32::INFINITY });
        for v in [view(), wild, PerfView::default()] {
            assert_eq!(v.size(), SIZE);
            for scale in [0.625, 0.75, 1.0, 1.5] {
                let p = v.draw(scale, 70);
                assert_eq!((p.width, p.height), ((SIZE.width * scale).round() as u32, (SIZE.height * scale).round() as u32));
                assert_eq!(p.alpha[0], 0, "the corner is cut");
                assert_eq!(p.corner, (CORNER * scale).round() as u32);
                assert!(p.alpha.contains(&255) && p.alpha.contains(&179));
            }
        }
    }
}
