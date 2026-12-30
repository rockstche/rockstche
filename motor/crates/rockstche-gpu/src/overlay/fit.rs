//! Positions are in output pixels. Scale and the notice's wrapping width
//! go to the same layout that measured the picture.

use super::PanelPosition;
use rockstche_overlay::{Notice, Point, Size, settings};

/// The F3 panel's scale for each 720 rows of the output: its letters are 18
/// pixels high at 1440 rows. They stay legible down to the least.
const PERF_SCALE: f32 = 0.5;
const PERF_LEAST: f32 = 0.625;

// Keep the notices' smallest text at 11 pixels when possible.
const HUD_SCALE: f32 = 0.64;
const MIN_TEXT_SCALE: f32 = 11.0 / 13.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub x: u32,
    pub y: u32,
    pub scale: f32,
    pub most: f32,
    /// Where the view's own coordinates start. Only a full page's start apart
    /// from its picture, which covers the output whatever its shape.
    pub grid: [f32; 2],
}

impl Fit {
    pub fn point(self, (width, height): (u32, u32), [x, y]: [f32; 2]) -> Point {
        Point::new(
            (x * width as f32 - self.grid[0]) / self.scale,
            (y * height as f32 - self.grid[1]) / self.scale,
        )
    }
}

/// The settings menu: over the whole output, or in a window at its right side,
/// seven tenths of a page's size at 100 percent. The same transform drives
/// glyph rasterization and inverse pointer mapping.
pub(super) fn settings((width, height): (u32, u32), percent: u32, window: bool) -> Option<Fit> {
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = (width as f32, height as f32);
    let page = settings::size(false);
    let whole = (w / page.width).min(h / page.height);
    if !window {
        let grid = [(w - page.width * whole) / 2.0, (h - page.height * whole) / 2.0];
        return Some(Fit { x: 0, y: 0, scale: whole, most: w / whole, grid });
    }
    let size = settings::size(true);
    let scale = (whole * 0.7 * percent.clamp(75, 140) as f32 / 100.0).min(w / size.width).min(h / size.height);
    let room = |all: u32, part: f32| all.saturating_sub((part * scale).round().max(1.0) as u32);
    let (right, below) = (room(width, size.width), room(height, size.height));
    let (x, y) = (right - right.min(width / 64), below / 2);
    Some(Fit { x, y, scale, most: size.width, grid: [x as f32, y as f32] })
}

/// How much of the menu's own unit its picture covers.
pub(super) fn settings_area((width, height): (u32, u32), fit: Fit, window: bool) -> Size {
    if window { settings::size(true) } else { Size::new(width as f32 / fit.scale, height as f32 / fit.scale) }
}

pub(super) fn corner((width, height): (u32, u32), size: Size, percent: u32, position: PanelPosition) -> Option<Fit> {
    if width == 0 || height == 0 || size.width <= 0.0 || size.height <= 0.0 {
        return None;
    }
    let unit = height as f32 / 720.0;
    let inset = (11.0 * unit).round() as u32;
    let requested = (PERF_SCALE * unit * percent as f32 / 100.0).max(PERF_LEAST);
    let scale = requested
        .min(width.checked_sub(2 * inset)? as f32 / size.width)
        .min(height.checked_sub(2 * inset)? as f32 / size.height);
    if scale < 0.5 {
        return None;
    }
    let w = (size.width * scale).round() as u32;
    let h = (size.height * scale).round() as u32;
    let x = match position {
        PanelPosition::TopLeft | PanelPosition::BottomLeft => inset,
        PanelPosition::TopCenter | PanelPosition::BottomCenter => width.saturating_sub(w) / 2,
        PanelPosition::TopRight | PanelPosition::BottomRight => width - inset - w,
    };
    let y = match position {
        PanelPosition::TopLeft | PanelPosition::TopRight | PanelPosition::TopCenter => inset,
        PanelPosition::BottomLeft | PanelPosition::BottomRight | PanelPosition::BottomCenter => {
            height - inset - h
        }
    };
    Some(Fit { x, y, scale, most: size.width, grid: [x as f32, y as f32] })
}

/// Edges of the panels already recorded in this present.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Room {
    pub corner_right: u32,
    pub corner_left: Option<u32>,
    pub corner_bottom: u32,
    pub top_bottom: u32,
}

impl Room {
    pub fn reserve(&mut self, position: PanelPosition, fit: Fit, width: u32, height: u32) {
        match position {
            PanelPosition::TopLeft => self.corner_right = fit.x + width,
            PanelPosition::TopRight => self.corner_left = Some(fit.x),
            PanelPosition::TopCenter => {
                self.top_bottom = self.top_bottom.max(fit.y + height);
                return;
            }
            PanelPosition::BottomLeft | PanelPosition::BottomRight | PanelPosition::BottomCenter => {
                return;
            }
        }
        self.corner_bottom = fit.y + height;
    }
}

pub(super) fn notice((width, height): (u32, u32), room: Room, view: &Notice) -> Option<Fit> {
    let unit = height as f32 / 720.0;
    let pad = (13.0 * unit).round().max(1.0) as u32;
    let top = pad.max(room.top_bottom.saturating_add(pad / 2));
    let right = width.checked_sub(pad)?;
    let bottom = height.checked_sub(pad / 2)?;
    let (left, end) = if top < room.corner_bottom {
        (room.corner_right.saturating_add(pad), room.corner_left.unwrap_or(width).saturating_sub(pad))
    } else {
        (pad, right)
    };
    let under = top.max(room.corner_bottom.saturating_add(pad / 2));

    // Try wrapping beside the F3 panel before going under it. A very narrow sliver
    // cannot hold the warning icon, text and key hints together.
    for (left, right, y) in [(left, end, top), (pad, right, under)] {
        if left >= right || y >= bottom {
            continue;
        }
        let available = (right - left) as f32;
        let mut scale = (HUD_SCALE * unit).max(MIN_TEXT_SCALE).min(available / 320.0);
        while scale >= 0.5 {
            let most = available / scale;
            let size = view.size(most);
            let w = (size.width * scale).round() as u32;
            let h = (size.height * scale).round() as u32;
            if w <= right - left && h <= bottom - y {
                let x = ((width - w) / 2).clamp(left, right - w);
                return Some(Fit { x, y, scale, most, grid: [x as f32, y as f32] });
            }
            if scale == 0.5 {
                break;
            }
            let limit = (available / size.width).min((bottom - y) as f32 / size.height);
            scale = limit.min(scale - 0.001).max(0.5);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sizes_at_common_outputs() {
        let progress = Notice::Progress {
            headline: "Preparing shaders".into(), detail: None, done: Some((1, 2)), warning: None,
        };
        let mut view = rockstche_overlay::PerfView {
            fps: Some(60.0), render: Some(([1280, 720], [1920, 1080])), ..Default::default()
        };
        let simple = view.size();
        view.full = Some(Box::default());
        let full = view.size();
        for (output, menu, hud, wide, banner) in [
            ((1920, 1080), (711, 756), (186, 93), 342, (451, 123)),
            ((2560, 1440), (948, 1008), (248, 124), 456, (602, 164)),
            ((3840, 2160), (1422, 1512), (372, 186), 684, (902, 246)),
        ] {
            let pixels = |size: Size, fit: Fit| {
                ((size.width * fit.scale).round() as u32, (size.height * fit.scale).round() as u32)
            };
            let window = settings(output, 100, true).unwrap();
            assert_eq!(pixels(settings::size(true), window), menu);
            // At the right, a small margin from the edge.
            assert_eq!(output.0 - window.x - menu.0, output.0 / 64);
            let page = settings(output, 100, false).unwrap();
            assert_eq!(pixels(settings_area(output, page, false), page), output);
            assert_eq!(pixels(simple, corner(output, simple, 100, PanelPosition::TopLeft).unwrap()), hud);
            assert_eq!(pixels(full, corner(output, full, 100, PanelPosition::TopLeft).unwrap()).0, wide);
            let fit = notice(output, Room::default(), &progress).unwrap();
            assert_eq!(pixels(progress.size(fit.most), fit), banner);
        }
    }

    #[test]
    fn empty_and_extreme_outputs_stay_bounded() {
        let size = Size::new(316.0, 660.0);
        let view = Notice::Progress {
            headline: "Checking shaders".into(), detail: None, done: None, warning: None,
        };
        for output in [(0, 0), (0, 720), (1280, 0), (1, 16384), (16384, 1)] {
            assert!(corner(output, size, 100, PanelPosition::TopLeft).is_none());
            assert!(notice(output, Room::default(), &view).is_none());
            for percent in [0, 75, 100, 115, u32::MAX] {
                for window in [false, true] {
                    let Some(fit) = settings(output, percent, window) else {
                        assert!(output.0 == 0 || output.1 == 0);
                        continue;
                    };
                    let area = settings_area(output, fit, window);
                    assert!(fit.scale.is_finite() && fit.scale > 0.0);
                    assert!(fit.x + (area.width * fit.scale).round().max(1.0) as u32 <= output.0);
                    assert!(fit.y + (area.height * fit.scale).round().max(1.0) as u32 <= output.1);
                }
            }
        }
        assert!(corner((1920, 1080), Size::default(), 100, PanelPosition::TopLeft).is_none());
        let full = Room { corner_left: None, corner_right: u32::MAX, corner_bottom: u32::MAX, top_bottom: 0 };
        assert!(notice((1920, 1080), full, &view).is_none());
    }

    #[test]
    fn settings_point_inverts_the_rounded_origin_after_client_stretch() {
        for (output, client) in [
            ((1280, 720), (853, 480)), ((1901, 1067), (1920, 1200)),
            ((3440, 1440), (1700, 700)), ((900, 1500), (900, 1500)),
        ] {
            for (percent, window) in [(75, true), (100, true), (140, true), (100, false)] {
                let panel = settings(output, percent, window).unwrap();
                let base = (output.0 as f32 / 1920.0).min(output.1 as f32 / 1080.0);
                let expected = if window { base * 0.7 * (percent as f32 / 100.0) } else { base };
                assert!((panel.scale - expected).abs() < 0.001 || panel.scale < expected, "{panel:?} {expected}");
                let size = settings::size(window);
                // The grid stands inside the output, a page's in its middle.
                let right = panel.grid[0] + size.width * panel.scale;
                let bottom = panel.grid[1] + size.height * panel.scale;
                assert!(panel.grid[0] >= -0.01 && right <= output.0 as f32 + 0.6);
                assert!(panel.grid[1] >= -0.01 && bottom <= output.1 as f32 + 0.6);
                if !window {
                    assert!((panel.grid[0] - (output.0 as f32 - right)).abs() < 0.1);
                }
                for (x, y) in [(0.0, 0.0), (593.75, 333.5), (size.width - 1.0, size.height - 1.0), (-12.5, size.height + 10.0)] {
                    let cx = (panel.grid[0] + x * panel.scale) * client.0 as f32 / output.0 as f32;
                    let cy = (panel.grid[1] + y * panel.scale) * client.1 as f32 / output.1 as f32;
                    let at = panel.point(output, [cx / client.0 as f32, cy / client.1 as f32]);
                    assert!((at.x - x).abs() < 0.002 && (at.y - y).abs() < 0.002, "{at:?}");
                }
            }
        }
    }

    #[test]
    fn f3_respects_fractional_scale_and_shrinks_on_both_axes() {
        let compact = Size::new(280.0, 119.0);
        let output = (1920, 1080);
        for percent in [75, 100, 125, 150, 200] {
            let fit = corner(output, compact, percent, PanelPosition::TopLeft).unwrap();
            assert_eq!((fit.x, fit.y), (17, 17));
            let expected = (0.75 * percent as f32 / 100.0).max(0.625);
            assert!((fit.scale - expected).abs() < 0.001);
        }
        assert_eq!(corner((1280, 720), compact, 75, PanelPosition::TopLeft).unwrap().scale, 0.625);
        let full = Size::new(316.0, 660.0);
        for output in [(1280, 720), (320, 720), (1920, 1080), (3840, 2160)] {
            let fit = corner(output, full, 200, PanelPosition::TopLeft).unwrap();
            assert!((full.width * fit.scale).round() as u32 + 2 * fit.x <= output.0);
            assert!((full.height * fit.scale).round() as u32 + 2 * fit.y <= output.1);
        }
        assert!(corner((320, 200), full, 100, PanelPosition::TopLeft).is_none());
    }

    #[test]
    fn notices_avoid_f3_and_each_other_beside_then_under() {
        let alert = Notice::Warning {
            headline: "VRAM nearly full".into(),
            detail: "Lower texture quality to leave more room for the game.".into(),
            keys: vec![],
        };
        let progress = Notice::Progress {
            headline: "Preparing shaders".into(), detail: None, done: Some((1, 2)), warning: None,
        };
        for output in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
            for percent in [75, 100, 125, 150, 200] {
                let size = Size::new(316.0, 630.0);
                let f3 = corner(output, size, percent, PanelPosition::TopLeft).unwrap();
                let mut room = Room {
                    corner_left: None,
                    corner_right: f3.x + (size.width * f3.scale).round() as u32,
                    corner_bottom: f3.y + (size.height * f3.scale).round() as u32,
                    top_bottom: 0,
                };
                for view in [&progress, &alert] {
                    let fit = notice(output, room, view).unwrap();
                    let size = view.size(fit.most);
                    let right = fit.x + (size.width * fit.scale).round() as u32;
                    let bottom = fit.y + (size.height * fit.scale).round() as u32;
                    assert!(right <= output.0 && bottom <= output.1);
                    assert!(fit.x >= room.corner_right && fit.y >= room.top_bottom);
                    room.top_bottom = bottom;
                }
            }
        }
        let room = Room { corner_left: None, corner_right: 1170, corner_bottom: 320, top_bottom: 130 };
        assert!(notice((1280, 720), room, &alert).unwrap().y > room.corner_bottom);
        assert!(notice((1280, 720), Room { corner_bottom: 710, ..room }, &alert).is_none());
    }

    #[test]
    fn all_corners_inset_and_only_top_corners_reserve_notice_space() {
        use PanelPosition::*;
        let view = Notice::Warning {
            headline: "Low memory".into(), detail: "Lower texture quality.".repeat(8), keys: vec![],
        };
        for output in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160), (3440, 1440), (740, 900)] {
            let (width, height) = output;
            let inset = (11.0 * (height as f32 / 720.0)).round() as u32;
            for position in [TopLeft, TopRight, BottomLeft, BottomRight] {
                for percent in [75, 100, 200] {
                    let size = Size::new(316.0, 300.0);
                    let f = corner(output, size, percent, position).unwrap();
                    let w = (size.width * f.scale).round() as u32;
                    let h = (size.height * f.scale).round() as u32;
                    let right = matches!(position, TopRight | BottomRight);
                    assert_eq!(if right { width - f.x - w } else { f.x }, inset);
                    let bottom = matches!(position, BottomLeft | BottomRight);
                    assert_eq!(if bottom { height - f.y - h } else { f.y }, inset);
                    let mut room = Room::default();
                    room.reserve(position, f, w, h);
                    let n = notice(output, room, &view).unwrap();
                    if bottom {
                        assert_eq!(n, notice(output, Room::default(), &view).unwrap());
                    } else if n.y < f.y + h {
                        let nw = (view.size(n.most).width * n.scale).round() as u32;
                        assert!(if right { n.x + nw < f.x } else { n.x > f.x + w });
                    }
                }
            }
        }
    }

    #[test]
    fn center_positions_center_horizontally_and_push_top_notices_below() {
        use PanelPosition::*;
        let view = Notice::Warning {
            headline: "Low memory".into(),
            detail: "Lower texture quality.".repeat(8),
            keys: vec![],
        };
        for output in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160), (3440, 1440), (740, 900)] {
            let (width, height) = output;
            let inset = (11.0 * (height as f32 / 720.0)).round() as u32;
            for percent in [75, 100, 200] {
                let size = Size::new(280.0, 119.0);
                let top = corner(output, size, percent, TopCenter).unwrap();
                let w = (size.width * top.scale).round() as u32;
                let h = (size.height * top.scale).round() as u32;
                assert_eq!(top.x, width.saturating_sub(w) / 2);
                assert_eq!(top.y, inset);
                let mut room = Room::default();
                room.reserve(TopCenter, top, w, h);
                assert_eq!(room.top_bottom, top.y + h);
                assert_eq!(room.corner_bottom, 0);
                if let Some(n) = notice(output, room, &view) {
                    assert!(n.y >= top.y + h, "{output:?} {percent}: {n:?} overlaps {top:?} h={h}");
                }

                let bottom = corner(output, size, percent, BottomCenter).unwrap();
                assert_eq!(bottom.x, width.saturating_sub(w) / 2);
                assert_eq!(height - bottom.y - h, inset);
                let mut room = Room::default();
                room.reserve(BottomCenter, bottom, w, h);
                assert_eq!(notice(output, room, &view), notice(output, Room::default(), &view));
            }
        }
    }
}
