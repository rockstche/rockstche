//! What the full F3 panel says: the PC, the frames, the memory and what runs.
//! (The simple one is [`super::card`].)

use super::panel::{Band, Panel, Row, Span, Tone, bars};
use super::{FrameWarp, Full, Pipelines, PerfView, RayTracing, Share, Words};

/// The panel's width in characters.
const FULL: u16 = 36;

/// Render over output size, and what that is called.
const MODES: [(f64, &str); 6] = [
    (1.0, "native"),
    (1.0 / 1.3, "ultra quality"),
    (2.0 / 3.0, "quality"),
    (0.58, "balanced"),
    (0.5, "performance"),
    (1.0 / 3.0, "ultra performance"),
];
/// The title rounds its render size to whole tiles.
const MODE_NEAR_PIXELS: f64 = 8.5;

/// The heaps' free space, the pools too small for a row, and what the driver
/// and the system hold beside the layer's own.
const UNNAMED: [u8; 3] = [84, 92, 110];
const SMALLER: [u8; 3] = [136, 140, 150];
/// The least memory with a row of its own.
const ROW_LEAST: u64 = 64 << 20;
/// From here on the PC's shared memory is worth a row.
const SHARED_LEAST: u64 = 1 << 29;

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span { column, text: text.into(), tone }
}

fn width(text: &str) -> usize {
    text.chars().count()
}

pub(super) fn whole(value: f32) -> String {
    if value.is_finite() { format!("{:.0}", value.clamp(0.0, 9999.0)) } else { "-".into() }
}

fn time(ms: f32) -> String {
    match ms {
        ms if !ms.is_finite() => "-".into(),
        ms if ms < 99.95 => format!("{:.1}", ms.max(0.0)),
        ms => format!("{:.0}", ms.min(99_999.0)),
    }
}

/// A slow frame, as a rate and a time.
fn rate_and_time(ms: f32) -> String {
    let rate = whole(1000.0 / ms.max(0.001));
    format!("{rate:>3} fps {:>6} ms", time(ms))
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 30)
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
}

fn mode(render: u32, output: u32) -> Option<&'static str> {
    if output == 0 {
        return None;
    }
    let output = f64::from(output);
    let part = f64::from(render) / output;
    MODES.iter().find(|m| (m.0 - part).abs() <= MODE_NEAR_PIXELS / output).map(|m| m.1)
}

/// "FSR 4 (4.1.2)": what upscales, with the version it says it has.
fn versioned(name: &str, version: Option<&str>) -> String {
    let Some(version) = version.filter(|v| !v.is_empty()) else { return name.to_owned() };
    match version.split('.').next().filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit())) {
        Some(major) if name == "FSR" => format!("FSR {major} ({version})"),
        _ => format!("{name} ({version})"),
    }
}

/// The rows as they are put together.
struct Sheet {
    columns: u16,
    words: Words,
    rows: Vec<Row>,
}

impl Sheet {
    fn new(columns: u16, words: Words) -> Self {
        Self { columns, words, rows: Vec::with_capacity(48) }
    }

    fn say(&self, text: &'static str) -> &'static str {
        (self.words.0)(text)
    }

    /// A text with its places `{0}`, `{1}` filled in.
    fn fill(&self, text: &'static str, with: &[&str]) -> String {
        with.iter().enumerate().fold(self.say(text).to_owned(), |t, (i, v)| t.replace(&format!("{{{i}}}"), v))
    }

    fn right(&self, text: impl Into<String>, tone: Tone) -> Span {
        let text = text.into();
        span(self.columns.saturating_sub(width(&text) as u16), text, tone)
    }

    /// A name at the left, cut where the value at the right begins.
    fn pair(&mut self, name: &str, name_tone: Tone, value: impl Into<String>, tone: Tone) {
        let value = value.into();
        let room = usize::from(self.columns).saturating_sub(width(&value) + 1);
        let name = span(0, name.chars().take(room).collect::<String>(), name_tone);
        let value = self.right(value, tone);
        self.rows.push(Row { band: Band::Plain, spans: vec![name, value] });
    }

    fn line(&mut self, label: &'static str, value: impl Into<String>, tone: Tone) {
        self.pair(self.say(label), Tone::Dim, value, tone);
    }

    /// A part of the PC: without its maker where the whole name has no room.
    fn device(&mut self, name: &str, value: String) {
        let room = usize::from(self.columns).saturating_sub(width(&value) + 1);
        let name = match name.split_once(' ') {
            Some((maker, rest)) if width(name) > room && matches!(maker, "AMD" | "Intel" | "NVIDIA") => rest,
            _ => name,
        };
        self.pair(name, Tone::Text, value, Tone::Value);
    }

    fn meter(&mut self, parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8) {
        self.rows.push(Row { band: Band::Meter { parts, mark, thick }, spans: Vec::new() });
    }
}

impl PerfView {
    pub(super) fn panel(&self) -> Panel {
        let mut sheet = Sheet::new(FULL, self.words);
        if let Some(full) = self.full.as_deref() {
            self.complete(&mut sheet, full);
        }
        Panel { columns: FULL, rows: sheet.rows }
    }

    /// The title's own frames a second, large; beside them, in brackets, what
    /// the screen shows while frame generation runs.
    fn rate(&self, sheet: &mut Sheet) {
        let rate = self.fps.map_or("-".to_owned(), whole);
        let mut after = 2 * width(&rate) as u16 + 1;
        let mut spans = vec![span(0, rate, if self.fps.is_some() { Tone::Heading } else { Tone::Dim })];
        if let Some(shown) = &self.frame_generation {
            let shown = format!("({})", whole(shown.fps));
            let next = after + width(&shown) as u16 + 1;
            spans.push(span(after, shown, Tone::Good));
            after = next;
        }
        spans.push(span(after, "fps", Tone::Dim));
        if let Some(ms) = self.frame_ms {
            spans.push(sheet.right(format!("{} ms", time(ms)), Tone::Value));
        }
        sheet.rows.push(Row { band: Band::Head, spans });
    }

    fn complete(&self, sheet: &mut Sheet, full: &Full) {
        let machine = &full.machine;
        let vram = full.vram.as_ref();
        let ms = self.frame_ms.map_or("-".to_owned(), |ms| format!("{} ms", time(ms)));
        sheet.device(&machine.cpu, format!("{:.1} GB  {ms}", gb(full.ram)));
        if machine.ram > 0 {
            let used = format!("{}%  {:.1} GB", machine.ram_load, gb(machine.ram_used));
            sheet.pair(&format!("{:.0} GB RAM", gb(machine.ram)), Tone::Text, used, Tone::Value);
        }
        let busy = self.gpu_percent.map(|p| format!("{}%", whole(p)));
        let held = vram.map(|v| format!("{:.1} GB", gb(v.used)));
        sheet.device(&machine.gpu, busy.iter().chain(&held).cloned().collect::<Vec<_>>().join("  "));
        sheet.line("version", self.version.as_str(), Tone::Dim);
        if let Some(s) = full.session {
            sheet.line("session", format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60), Tone::Value);
        }

        self.rate(sheet);
        self.graph(sheet);
        match self.lows {
            Some(lows) => {
                sheet.line("1% low", rate_and_time(lows.one_percent_ms), Tone::Value);
                sheet.line("0.1% low", rate_and_time(lows.tenth_percent_ms), Tone::Value);
                sheet.line("longest", rate_and_time(lows.longest_ms), Tone::Dim);
            }
            // Too few frames yet: the rows keep their places.
            None => ["1% low", "0.1% low", "longest"].into_iter().for_each(|label| sheet.line(label, "-", Tone::Dim)),
        }

        if let Some(busy) = busy {
            let copied = full.copied_mb.map(|mb| format!("  {} MB/frame", whole(mb))).unwrap_or_default();
            sheet.line("GPU", busy + &copied, Tone::Value);
        }
        if let Some(cpu) = self.cpu {
            let value = sheet.fill("{0}%  game {1}%", &[&whole(cpu.pc), &whole(cpu.own)]);
            sheet.line("CPU", value, if cpu.pc >= 90.0 { Tone::Bad } else { Tone::Value });
            if let Some(thread) = cpu.busiest_thread {
                sheet.line("busiest core", format!("{}%", whole(thread)), if thread >= 90.0 { Tone::Bad } else { Tone::Value });
            }
        }
        sheet.line("RAM", format!("{:.1} GB", gb(full.ram)), Tone::Value);
        if let Some(vram) = vram {
            let over = |used, budget| if used > budget { Tone::Bad } else { Tone::Value };
            let target = vram.target.unwrap_or(vram.budget);
            let figures = format!("{:.1} / {:.1} / {:.1} GB", gb(vram.used), gb(target), gb(vram.budget));
            sheet.line("VRAM", figures, over(vram.used, vram.budget));
            memory(sheet, vram.budget, vram.used, &full.memory);
            if let Some((used, budget)) = full.shared.filter(|&(used, _)| used >= SHARED_LEAST) {
                sheet.line("shared", format!("{:.1} / {:.1} GB", gb(used), gb(budget)), over(used, budget));
            }
        }
        self.running(sheet, full);
    }

    /// The last frames' times as bars, the long ones red.
    fn graph(&self, sheet: &mut Sheet) {
        let from = self.frames_ms.len().saturating_sub(bars(sheet.columns));
        let times: Vec<f32> = self.frames_ms[from..].iter().map(|&ms| if ms.is_finite() { ms.max(0.0) } else { 0.0 }).collect();
        let mut sorted = times.clone();
        sorted.sort_by(f32::total_cmp);
        let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
        let top = sorted.last().copied().unwrap_or(0.0).max(1000.0 / 30.0);
        let bar = |ms: f32| ((ms / top * 255.0) as u8, if ms > 1.5 * median { Tone::Bad } else { Tone::Value });
        sheet.rows.push(Row { band: Band::Bars(times.into_iter().map(bar).collect()), spans: Vec::new() });
    }

    /// What of the options runs now.
    fn running(&self, sheet: &mut Sheet, full: &Full) {
        let (rt, tone) = match full.ray_tracing {
            RayTracing::Runs => ("on", Tone::Good),
            RayTracing::Idle => ("idle", Tone::Dim),
            RayTracing::Off => ("off", Tone::Dim),
        };
        let rt = sheet.say(rt);
        sheet.line("RT", rt, tone);
        match &full.upscaler {
            Some(name) => {
                let tone = if self.render.is_some() { Tone::Good } else { Tone::Dim };
                sheet.line("upscaler", versioned(name, full.upscaler_version.as_deref()), tone);
            }
            None => {
                let own = sheet.say("the title's own");
                sheet.line("upscaler", own, Tone::Value);
            }
        }
        if let Some(([rw, rh], [ow, oh])) = self.render.filter(|&([rw, _], _)| rw > 0) {
            let ratio = format!("{:.2}x", f64::from(ow) / f64::from(rw));
            let value = mode(rw, ow).map_or(ratio.clone(), |name| format!("{} {ratio}", sheet.say(name)));
            sheet.line("mode", value, Tone::Value);
            sheet.line("resolution", format!("{rw}x{rh} > {ow}x{oh}"), Tone::Value);
        }
        let off = sheet.say("off");
        match &full.generator {
            Some(generator) => sheet.line("frame generation", generator.as_str(), Tone::Good),
            None => sheet.line("frame generation", off, Tone::Dim),
        }
        if let Some((name, runs)) = full.latency {
            let on = sheet.say("on");
            sheet.pair(name, Tone::Dim, if runs { on } else { off }, if runs { Tone::Value } else { Tone::Dim });
        }
        match &full.frame_warp {
            Some(FrameWarp::Active { degrees, .. }) => sheet.pair("FRAME WARP", Tone::Dim, format!("{degrees:.1}°"), Tone::Value),
            Some(FrameWarp::Note { text, problem }) => {
                sheet.pair("FRAME WARP", Tone::Dim, text.as_str(), if *problem { Tone::Bad } else { Tone::Dim });
            }
            None => {}
        }
        let Pipelines { ready, making, queued } = full.pipelines;
        sheet.line("pipelines", ready.to_string(), Tone::Value);
        if making > 0 || queued > 0 {
            let value = sheet.fill("{0} now, {1} queued", &[&making.to_string(), &queued.to_string()]);
            sheet.line("compiling", value, Tone::Bad);
        }
        if let Some(limiter) = &self.limiter {
            sheet.line("limit", limiter.headline.as_str(), if limiter.urgent { Tone::Bad } else { Tone::Value });
        }
    }
}

/// The card's memory: one bar of it all, then each pool with its own.
fn memory(sheet: &mut Sheet, budget: u64, used: u64, shares: &[Share]) {
    let mut parts: Vec<(&str, u64, [u8; 3])> =
        shares.iter().filter(|s| s.bytes > 0).map(|s| (sheet.say(s.name), s.bytes, s.colour)).collect();
    parts.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
    let named = parts.iter().fold(0u64, |sum, p| sum.saturating_add(p.1));
    let unnamed = used.saturating_sub(named);
    let scale = budget.max(used).max(named).max(1);
    let share = |bytes: u64| (u128::from(bytes) * u128::from(u16::MAX) / u128::from(scale)) as u16;
    let stacked = parts.iter().map(|&(_, bytes, c)| (share(bytes), c)).chain([(share(unnamed), UNNAMED)]).collect();
    sheet.meter(stacked, Some(share(budget)), 4);
    if unnamed > 0 {
        let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
        parts.insert(at, (sheet.say("not named by any pool"), unnamed, UNNAMED));
    }
    let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
    parts.retain(|p| p.1 >= ROW_LEAST);
    if small > 0 {
        parts.push((sheet.say("the smaller ones"), small, SMALLER));
    }
    for (name, bytes, colour) in parts {
        let tone = if colour == UNNAMED { Tone::Dim } else { Tone::Rgb(colour) };
        sheet.pair(name, tone, size(bytes), Tone::Text);
        sheet.meter(vec![(share(bytes), colour)], None, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cpu, FrameGeneration, Lows, Machine};
    use super::*;
    use crate::Vram;

    fn texts(view: &PerfView) -> Vec<String> {
        let panel = view.panel();
        panel.rows.iter().filter(|r| !r.spans.is_empty()).map(|r| {
            let mut line = vec![' '; usize::from(panel.columns)];
            for (n, s) in r.spans.iter().enumerate() {
                let step = if r.band == Band::Head && n == 0 { 2 } else { 1 };
                for (i, c) in s.text.chars().enumerate() {
                    let at = usize::from(s.column) + i * step;
                    // Nothing past the edge, and nothing over another text.
                    assert_eq!(line[at], ' ', "{:?}", r.spans);
                    line[at] = c;
                }
            }
            line.into_iter().collect::<String>().trim_end().to_owned()
        }).collect()
    }

    fn view() -> PerfView {
        PerfView {
            version: "1.37.0".into(),
            fps: Some(34.2),
            frame_ms: Some(29.2),
            frames_ms: vec![29.2; 400],
            render: Some(([1920, 1080], [3840, 2160])),
            lows: Some(Lows { one_percent_ms: 41.7, tenth_percent_ms: 80.0, longest_ms: 120.4 }),
            cpu: Some(Cpu { own: 37.4, pc: 45.0, busiest_thread: Some(92.0) }),
            gpu_percent: Some(98.0),
            ..PerfView::default()
        }
    }

    fn full() -> Box<Full> {
        Box::new(Full {
            machine: Machine {
                cpu: "AMD Ryzen 7 9800X3D".into(), gpu: "Radeon RX 7800 XT".into(),
                ram: 32 << 30, ram_used: 24 << 30, ram_load: 76,
            },
            session: Some(3725),
            copied_mb: Some(12.0),
            ram: 9 << 30,
            vram: Some(Vram { used: 9 << 30, target: Some(14 << 30), budget: 15 << 30, ..Vram::default() }),
            memory: vec![
                Share { name: "streamed textures", bytes: 1 << 30, colour: [86, 156, 255] },
                Share { name: "texture objects", bytes: 2 << 30, colour: [255, 146, 72] },
                Share { name: "read-backs", bytes: 1 << 20, colour: [204, 164, 126] },
            ],
            shared: Some((1 << 30, 14 << 30)),
            ray_tracing: RayTracing::Runs,
            upscaler: Some("FSR".into()),
            upscaler_version: Some("4.1.2".into()),
            latency: Some(("ANTI-LAG 2", false)),
            pipelines: Pipelines { ready: 6235, ..Pipelines::default() },
            ..Full::default()
        })
    }

    #[test]
    fn the_rate_says_what_the_screen_shows_beside_the_title_s_own() {
        let mut v = view();
        v.full = Some(full());
        v.frame_generation = Some(FrameGeneration { backend: "FSR".into(), ratio: 2.0, fps: 68.0 });
        assert_eq!(texts(&v)[5], format!("3 4  (68) fps{:>23}", "29.2 ms"));
        // The largest rates still fit.
        v.fps = Some(9999.0);
        v.frame_generation.as_mut().unwrap().fps = 9999.0;
        texts(&v);
    }

    #[test]
    fn full_says_what_the_pc_does() {
        let mut v = view();
        v.full = Some(full());
        let line = |(label, value): (&str, &str)| format!("{label}{value:>width$}", width = 36 - label.chars().count());
        assert_eq!(texts(&v), [
            ("AMD Ryzen 7 9800X3D", "9.0 GB  29.2 ms"),
            ("32 GB RAM", "76%  24.0 GB"),
            ("Radeon RX 7800 XT", "98%  9.0 GB"),
            ("version", "1.37.0"),
            ("session", "1:02:05"),
            ("3 4  fps", "29.2 ms"),
            ("1% low", " 24 fps   41.7 ms"),
            ("0.1% low", " 12 fps   80.0 ms"),
            ("longest", "  8 fps    120 ms"),
            ("GPU", "98%  12 MB/frame"),
            ("CPU", "45%  game 37%"),
            ("busiest core", "92%"),
            ("RAM", "9.0 GB"),
            ("VRAM", "9.0 / 14.0 / 15.0 GB"),
            ("not named by any pool", "6.0 GB"),
            ("texture objects", "2.0 GB"),
            ("streamed textures", "1.0 GB"),
            ("the smaller ones", "1 MB"),
            ("shared", "1.0 / 14.0 GB"),
            ("RT", "on"),
            ("upscaler", "FSR 4 (4.1.2)"),
            ("mode", "performance 2.00x"),
            ("resolution", "1920x1080 > 3840x2160"),
            ("frame generation", "off"),
            ("ANTI-LAG 2", "off"),
            ("pipelines", "6235"),
        ].map(line));
    }

    #[test]
    fn modes_are_named_and_long_names_give_way_to_figures() {
        for (render, output, name) in [
            (3840, 3840, Some("native")), (2560, 3840, Some("quality")), (2227, 3840, Some("balanced")),
            (1920, 3840, Some("performance")), (1280, 3840, Some("ultra performance")),
            (2954, 3840, Some("ultra quality")), (3000, 3840, None), (0, 0, None),
        ] {
            assert_eq!(mode(render, output), name, "{render} {output}");
        }
        assert_eq!(versioned("FSR", Some("3.1.4")), "FSR 3 (3.1.4)");
        assert_eq!(versioned("FSR", None), "FSR");
        assert_eq!(versioned("XeSS", Some("3.0.2")), "XeSS (3.0.2)");
        let mut sheet = Sheet::new(FULL, Words::default());
        sheet.device("NVIDIA GeForce RTX 4070 Ti SUPER", "100%  11.9 GB".into());
        assert_eq!(sheet.rows[0].spans[0].text, "GeForce RTX 4070 Ti SU");
    }

    /// Writes the panel as pictures into the folder `ROCKSTCHE_MENU_PREVIEW`, to
    /// look at it off the game.
    #[test]
    #[ignore]
    fn write_preview() {
        let Some(folder) = std::env::var_os("ROCKSTCHE_MENU_PREVIEW").map(std::path::PathBuf::from) else { return };
        let small = view();
        let mut large = view();
        large.frame_generation = Some(FrameGeneration { backend: "FSR".into(), ratio: 2.0, fps: 68.0 });
        let mut whole = view();
        whole.full = Some(full());
        for (name, view) in [("f3-simples", &small), ("f3-simples-2x", &large), ("f3-completo", &whole)] {
            let p = view.draw(1.5, 100);
            let mut out = format!("P6\n{} {}\n255\n", p.width, p.height).into_bytes();
            out.extend(p.pixels.iter().flatten());
            std::fs::write(folder.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn extremes_stay_in_the_grid() {
        let long = "A very long name ".repeat(9);
        let mut v = PerfView {
            version: long.clone(),
            fps: Some(f32::MAX),
            frame_ms: Some(f32::INFINITY),
            frames_ms: vec![5.0, f32::MAX, f32::NAN, -1.0, f32::INFINITY],
            lows: Some(Lows { one_percent_ms: 0.0, tenth_percent_ms: f32::NAN, longest_ms: f32::MAX }),
            cpu: Some(Cpu { own: f32::NAN, pc: 900.0, busiest_thread: None }),
            ..PerfView::default()
        };
        v.panel().draw(1.0, 100);
        v.gpu_percent = Some(f32::NAN);
        v.full = Some(Box::new(Full {
            ram: u64::MAX,
            vram: Some(Vram { used: u64::MAX, target: Some(1), budget: 0, ..Vram::default() }),
            memory: vec![Share { name: "ray tracing", bytes: u64::MAX, colour: [1, 2, 3] }; 3],
            frame_warp: Some(FrameWarp::Note { text: long, problem: true }),
            pipelines: Pipelines { ready: u64::MAX, making: u64::MAX, queued: u64::MAX },
            ..Full::default()
        }));
        v.panel().draw(1.0, 100);
    }

    #[test]
    fn labels_are_in_the_players_language() {
        let mut v = view();
        v.full = Some(full());
        v.words = Words(|text| match text {
            "session" => "sessão",
            "texture objects" => "objetos de textura",
            "{0}%  game {1}%" => "{0}%  jogo {1}%",
            text => text,
        });
        let texts = texts(&v).join("\n");
        for part in ["sessão ", "objetos de textura ", "45%  jogo 37%"] {
            assert!(texts.contains(part), "{part}\n{texts}");
        }
    }
}
