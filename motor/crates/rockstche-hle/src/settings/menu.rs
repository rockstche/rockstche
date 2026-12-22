//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A, B, X and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, R, Tab and the page keys
//! (`crate::modules::gameinput` gives the buttons held at each of its
//! polls). While it is open, and until everything is let go after it
//! closes, the title is given no pad or keyboard input. Drawn by
//! `rockstche_gpu::overlay` as a page over the whole output, laid out like
//! the title's own settings screen: tabs, a list of options under section
//! headings, the selected option's values and description. A, left or right
//! go to the values: up and down mark one, A uses it, B leaves without a
//! change, so that the title only ever gets the value chosen. X (R) puts
//! every option back to its default.

use std::time::{Duration, Instant};

use rockstche_game::settings::{Page, Target, When};
use rockstche_gpu::overlay::{self, Control, Dialog, Item, Line, Screen, Tag, Values};

use super::{Opt, Pick, QUEUED, State, file, save, state};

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
/// Not the menu's: F7 switches the `first_person` option, menu open or not.
pub const FIRST_PERSON: u32 = 0x200;
/// Every option back to its default (asked first).
pub const RESTORE: u32 = 0x400;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(120);

/// The tabs: a name, and its sections (a heading and the options' keys).
/// An option of the picture page no tab names goes to the last tab's
/// "others", the untested page's options to the last tab.
struct Tab {
    name: &'static str,
    sections: &'static [(&'static str, &'static [&'static str])],
}

const TABS: [Tab; 11] = [
    Tab {
        name: "TELA",
        sections: &[
            ("MENU", &["menu_window", "language", "perf_overlay"]),
            ("JANELA E RESOLUÇÃO", &["resolution", "borderless", "scaling_mode", "vsync", "sync_interval"]),
            ("BRILHO E HDR", &["exposure", "gamma", "hdr", "hdr_paper_white"]),
        ],
    },
    Tab {
        name: "UPSCALING E QUADROS",
        sections: &[
            ("UPSCALER", &["upscaler", "upscaler_mode", "upscaler_sharpening", "fsr_version", "dlss_preset", "taa"]),
            ("QUADROS", &["frame_rate", "frame_pacing", "frame_generation", "frame_generator"]),
        ],
    },
    Tab {
        name: "DESEMPENHO",
        sections: &[
            ("RESPOSTA DOS CONTROLES", &["reflex", "antilag2"]),
            ("DISTÂNCIA E QUANTIDADE", &["draw_scale", "crowd_density", "traffic_density", "lod_scale", "grass_lod", "small_cull_threshold", "vehicle_lod_bias", "vehicle_hd_count"]),
            ("PLACA DE VÍDEO (O EFEITO PODE VARIAR)", &["async_compute_enabled", "transfer_queues_enabled", "vrs_enabled"]),
        ],
    },
    Tab {
        name: "IMAGEM",
        sections: &[
            ("EFEITOS DA CÂMERA", &["motion_blur", "motion_blur_limit", "motion_blur_scale", "depth_of_field", "vignette", "dark_edges", "heat_haze"]),
            ("SOMBRAS (O EFEITO PODE VARIAR)", &["directional_shadow_quality", "local_shadow_quality", "shadow_soft_shadows", "directional_screen_space_shadow_quality", "shadow_grass_shadows", "shadow_long_shadows", "shadow_particle_shadows", "shadow_alpha_shadow_quality", "shadow_alpha_tinted_shadows", "world_height_shadow_quality"]),
            ("LUZ E REFLEXOS (O EFEITO PODE VARIAR)", &["lighting_quality", "global_illumination_quality", "reflection_quality", "full_reflections", "mirror_quality", "ssro_sample_count", "volumetrics_quality", "volumetrics_lighting_quality", "subsurface_scatter_quality"]),
            ("MUNDO (O EFEITO PODE VARIAR)", &["water_quality", "water_lighting_quality", "tree_quality", "particle_quality", "decal_quality", "tessellation"]),
        ],
    },
    Tab {
        name: "MELHORIAS",
        sections: &[(
            "FILTROS DA IMAGEM (LEVES, MENOS DE 1 MS)",
            &["filter_visual_lab", "filter_visual_lab_profile", "filter_clarity", "filter_vibrance", "filter_contrast", "filter_deband"],
        )],
    },
    Tab {
        name: "RAY TRACING",
        sections: &[
            ("GERAL", &["ray_tracing_off"]),
            ("SOMBRAS (O EFEITO PODE VARIAR)", &["rt_directional_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows"]),
            ("ESTRUTURAS (O EFEITO PODE VARIAR)", &["bvh_quality"]),
        ],
    },
    Tab {
        name: "TEXTURAS",
        sections: &[
            ("MEMÓRIA E NITIDEZ", &["texture_detail", "stream_budget", "anisotropy", "texture_sharpness"]),
            ("CARREGAMENTO (O EFEITO PODE VARIAR)", &["texture_quality", "texture_streaming_quality", "max_tex_upgrades_per_frame", "manual_mip_bias", "pom_quality"]),
            ("LIMITES (O EFEITO PODE VARIAR)", &["ped_max_texture_quality", "ped_prop_max_texture_quality", "vehicle_max_texture_quality", "weapon_max_texture_quality"]),
            ("DISTÂNCIA (O EFEITO PODE VARIAR)", &["tex_lod_scale_global", "tex_lod_scale_mat_high", "tex_lod_scale_mat_med", "tex_lod_scale_mat_low", "tex_lod_scale_buildings", "tex_lod_scale_objects", "tex_lod_scale_hd", "tex_lod_scale_orphan_hd", "tex_lod_scale_lod", "tex_lod_scale_slod1", "tex_lod_scale_slod2", "tex_lod_scale_slod3", "tex_lod_scale_slod4"]),
        ],
    },
    Tab {
        name: "JOGO",
        sections: &[
            ("CÂMERA", &["first_person"]),
            ("MUNDO (O EFEITO PODE VARIAR)", &["damage_models_enabled", "hair_simulation_quality", "fur_display_quality", "deepsurface_quality", "map_msaa"]),
        ],
    },
    Tab {
        name: "DUALSENSE",
        sections: &[
            ("GATILHOS", &["ds_triggers", "ds_strength_left", "ds_strength_right", "ds_trigger_feel"]),
            ("VIBRAÇÃO E ANALÓGICOS (QUALQUER CONTROLE)", &["pad_vibration", "pad_dead_left", "pad_dead_right"]),
            ("LUZ, LEITURA E BOTÕES", &["ds_lightbar", "ds_reading", "button_pictures"]),
            ("OUTROS CONTROLES (VALE AO ABRIR O JOGO)", &["sdl_pads"]),
        ],
    },
    Tab {
        name: "MOUSE E TECLADO",
        sections: &[
            ("MOUSE", &["mnk_mouse", "mouse_sensitivity", "mouse_vertical", "mouse_aim", "mouse_wheel", "mouse_invert_y"]),
        ],
    },
    Tab { name: "AVANÇADO", sections: &[] },
];

/// The tab of the mouse and the keys (`crate::modules::gameinput::mnk::CONTROLS`):
/// the mouse's options, then a row per pad control, where Enter waits for the
/// key that drives it.
const CONTROLS_TAB: usize = 9;
/// Its headings: the first row of each.
const CONTROL_SECTIONS: [(&str, usize); 4] =
    [("ANDAR", 0), ("BOTÕES DO CONTROLE", 4), ("D-PAD", 16), ("OLHAR PELO TECLADO (SEM MOUSE)", 20)];

use crate::modules::gameinput::mnk;

const UNTESTED: &str = "NÃO TESTADAS (O EFEITO PODE VARIAR)";
const OTHERS: &str = "OUTRAS";

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    tab: usize,
    /// Per tab: the option the cursor is on (among the tab's options) and
    /// the first row shown (among its rows).
    cursor: [usize; TABS.len()],
    top: [usize; TABS.len()],
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next page (a done restore).
    note: Option<String>,
    /// The restore's question is shown.
    confirm: bool,
    /// The MOUSE E TECLADO tab waits for a key for this row: to drive it alone,
    /// or as one more (`true`).
    waiting: Option<(usize, bool)>,
    /// The option whose value is being chosen, and the value marked.
    choosing: Option<(usize, usize)>,
}

/// What the player's action does to the value marked.
#[derive(Debug, PartialEq, Eq)]
enum Choice {
    Mark(usize),
    Use(usize),
    Leave,
}

/// The action `act` while value `at` of `n` is marked.
fn choose(act: u32, at: usize, n: usize) -> Choice {
    if act & (BACK | LEFT) != 0 {
        Choice::Leave
    } else if act & CONFIRM != 0 {
        Choice::Use(at)
    } else if act & UP != 0 {
        Choice::Mark((at + n - 1) % n)
    } else if act & DOWN != 0 {
        Choice::Mark((at + 1) % n)
    } else {
        Choice::Mark(at)
    }
}

/// A row of a tab: a heading, or an option by index into the state's.
#[derive(Clone, Copy)]
enum Entry {
    Section(&'static str),
    Opt(usize),
    /// A row of the MOUSE E TECLADO tab (`mnk::CONTROLS`).
    Bind(usize),
}

fn find(s: &State, key: &str) -> Option<usize> {
    s.opts.iter().position(|o| o.def.key == key)
}

/// The rows of tab `tab`.
fn entries(s: &State, tab: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    for (heading, keys) in TABS[tab].sections {
        let opts: Vec<usize> = keys.iter().filter_map(|k| find(s, k)).collect();
        if !opts.is_empty() {
            out.push(Entry::Section(heading));
            out.extend(opts.into_iter().map(Entry::Opt));
        }
    }
    if tab == CONTROLS_TAB {
        for i in 0..mnk::CONTROLS.len() {
            if let Some((heading, _)) = CONTROL_SECTIONS.iter().find(|(_, at)| *at == i) {
                out.push(Entry::Section(heading));
            }
            out.push(Entry::Bind(i));
        }
        return out;
    }
    if tab == TABS.len() - 1 {
        let named = |key: &str| TABS.iter().any(|t| t.sections.iter().any(|(_, keys)| keys.contains(&key)));
        let others: Vec<usize> =
            (0..s.opts.len()).filter(|&i| s.opts[i].def.page == Page::Picture && !named(s.opts[i].def.key)).collect();
        if !others.is_empty() {
            out.push(Entry::Section(OTHERS));
            out.extend(others.into_iter().map(Entry::Opt));
        }
        let untested: Vec<usize> =
            (0..s.opts.len()).filter(|&i| s.opts[i].def.page == Page::Untested && !named(s.opts[i].def.key)).collect();
        if !untested.is_empty() {
            out.push(Entry::Section(UNTESTED));
            out.extend(untested.into_iter().map(Entry::Opt));
        }
    }
    out
}

/// The options of a tab's rows, and where each stands among the rows.
fn options(rows: &[Entry]) -> Vec<(usize, Entry)> {
    rows.iter().copied().enumerate().filter(|(_, e)| !matches!(e, Entry::Section(_))).collect()
}

/// Whether the cursor is on a key's row.
fn on_a_key(s: &State) -> bool {
    let opts = options(&entries(s, s.menu.tab));
    opts.get(s.menu.cursor[s.menu.tab].min(opts.len().saturating_sub(1))).is_some_and(|(_, e)| matches!(e, Entry::Bind(_)))
}

/// Whether rows `from..=to` fit the list.
fn fits(rows: &[Entry], from: usize, to: usize) -> bool {
    let mut h = 0;
    for (n, e) in rows[from..=to].iter().enumerate() {
        h += match e {
            Entry::Section(_) if n > 0 => overlay::SECTION_GAP + overlay::SECTION_HEIGHT,
            Entry::Section(_) => overlay::SECTION_HEIGHT,
            Entry::Opt(_) | Entry::Bind(_) => overlay::ROW_HEIGHT,
        };
    }
    h <= overlay::LIST_HEIGHT
}

/// Where `pick` stands in an option's values: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// The value an option stands at, as an index into its values (the
/// default first); `None` for a launcher's value that is none of them.
fn current(opt: &Opt) -> Option<usize> {
    match &opt.env {
        Some((_, v)) => opt.def.choices.iter().position(|c| (c.value - *v).abs() < 1e-4).map(|i| i + 1),
        None => Some(index(opt.wanted)),
    }
}

/// The value the list at the right says is in use: none while a generator
/// runs that the launcher chose and the list does not have.
fn in_use(opt: &Opt) -> Option<usize> {
    if other_generator(opt) { None } else { current(opt) }
}

/// Whether the launcher's own frame generator (Intel's) runs for this option.
fn other_generator(opt: &Opt) -> bool {
    opt.def.target == Target::FrameGenerator && rockstche_gpu::dlssfg::xess_label().is_some()
}

/// The names of an option's values, the default first.
fn value_names(opt: &Opt) -> Vec<String> {
    let default = if other_generator(opt) {
        rockstche_core::i18n::text("menu.value.default").to_owned()
    } else {
        opt.display_text(None)
    };
    std::iter::once(default)
        .chain(opt.def.choices.iter().map(|c| super::display_choice(opt.def.target, c.text)))
        .map(|name| short(name, 52))
        .collect()
}

/// An option of two values, off and on.
fn is_switch(opt: &Opt) -> bool {
    let c = opt.def.choices;
    c.len() == 2 && c[0].text == "off" && c[1].text == "on"
}

/// Whether a switch is on as things stand.
fn switch_on(opt: &Opt) -> bool {
    match (&opt.env, opt.wanted.or(opt.profile)) {
        (Some((_, v)), _) => *v >= 0.5,
        (None, Some(i)) => opt.def.choices[i].value >= 0.5,
        (None, None) => opt.title.map(|v| v >= 0.5).unwrap_or_else(|| opt.def.target.layer_default() == Some("on")),
    }
}

/// An option of five numbers or more: drawn as a bar.
fn is_scale(opt: &Opt) -> bool {
    opt.def.choices.len() >= 5 && opt.def.choices.iter().all(|c| c.text.parse::<f64>().is_ok())
}

/// How far along a scale's bar stands, 0 to 1.
fn scale_at(opt: &Opt) -> f32 {
    let n = opt.def.choices.len();
    let at = match current(opt).and_then(pick) {
        Some(i) => Some(i),
        None => {
            let v = opt.title.or_else(|| opt.def.target.layer_default().and_then(|t| t.parse().ok()));
            v.map(|v| {
                (0..n)
                    .min_by(|&a, &b| {
                        (opt.def.choices[a].value - v).abs().total_cmp(&(opt.def.choices[b].value - v).abs())
                    })
                    .unwrap_or(0)
            })
        }
    };
    at.map_or(0.0, |i| i as f32 / (n - 1).max(1) as f32)
}

/// Whether the menu is shown (the map's mouse stays out of the way while it is).
pub fn is_open() -> bool {
    state().as_ref().is_some_and(|s| s.menu.open)
}

/// The menu's share of a poll of the input: `held`, the actions held now,
/// and whether anything at all is pressed. True if the title is to get no
/// input from this poll.
pub fn input(held: u32, anything: bool) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson)
    {
        // Its choices are off, on.
        change(s, o, Some(usize::from(!crate::firstperson::on())));
        if s.menu.open {
            show(s);
        }
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            s.menu.swallow = false;
            s.menu.confirm = false;
            s.menu.waiting = None;
            s.menu.choosing = None;
            s.menu.note = None;
            show(s);
        }
        return true;
    }
    if s.menu.open && s.menu.waiting.is_some() {
        // The keys go to `key_for_binding`; F10 still closes.
        if pressed & TOGGLE != 0 {
            s.menu.waiting = None;
            close(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
        if s.menu.open {
            show(s);
        }
    }
    true
}

/// Whether the MOUSE E TECLADO tab waits for a key (`crate::modules::gameinput`
/// then gives it the keys pressed, [`key_for_binding`]).
pub fn waiting_key() -> bool {
    state().as_ref().is_some_and(|s| s.menu.open && s.menu.waiting.is_some())
}

/// The key pressed while the MOUSE E TECLADO tab waits: Esc gives up, any other
/// key (or mouse button) drives the row's control, at once and in
/// `bindings.ini`.
pub fn key_for_binding(vk: u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return;
    };
    let Some((row, add)) = s.menu.waiting.take() else {
        return;
    };
    let (name, label) = mnk::CONTROLS[row];
    s.menu.note = Some(if vk == 0x1B {
        "Troca cancelada.".to_owned()
    } else {
        match mnk::rebind(name, vk, add) {
            Ok(()) => format!("{label}: {}.", mnk::key_name(vk)),
            Err(e) => format!("{label}: {} só nesta partida ({e}).", mnk::key_name(vk)),
        }
    });
    println!("settings       menu: key {} -> {name} ({})", mnk::key_name(vk), if add { "added" } else { "alone" });
    show(s);
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.waiting = None;
    s.menu.choosing = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.confirm = false;
    s.menu.swallow = true;
    overlay::hide();
}

fn act_on(s: &mut State, act: u32) {
    if s.menu.confirm {
        if act & CONFIRM != 0 {
            s.menu.confirm = false;
            if on_a_key(s) {
                s.menu.note = Some(match mnk::reset_bindings() {
                    Ok(()) => "Pronto: as teclas voltaram ao padrão.".to_owned(),
                    Err(e) => format!("As teclas voltaram ao padrão só nesta partida ({e})."),
                });
            } else {
                restore_all(s);
            }
        } else if act & (BACK | RESTORE) != 0 {
            s.menu.confirm = false;
        }
        return;
    }
    if let Some((o, at)) = s.menu.choosing
        && act & (PREV_PAGE | NEXT_PAGE) == 0
    {
        match choose(act, at, s.opts[o].def.choices.len() + 1) {
            Choice::Mark(at) => s.menu.choosing = Some((o, at)),
            Choice::Use(at) => {
                s.menu.choosing = None;
                if in_use(&s.opts[o]) != Some(at) {
                    change(s, o, pick(at));
                }
            }
            Choice::Leave => s.menu.choosing = None,
        }
        return;
    }
    s.menu.choosing = None;
    let tab = s.menu.tab;
    let rows = entries(s, tab);
    let opts = options(&rows);
    if act & (PREV_PAGE | NEXT_PAGE) != 0 {
        s.menu.tab = if act & PREV_PAGE != 0 { (tab + TABS.len() - 1) % TABS.len() } else { (tab + 1) % TABS.len() };
        s.menu.note = None;
        return;
    }
    if act & BACK != 0 {
        close(s);
        return;
    }
    if act & RESTORE != 0 {
        s.menu.confirm = true;
        return;
    }
    if opts.is_empty() {
        return;
    }
    let at = s.menu.cursor[tab].min(opts.len() - 1);
    let o = opts[at].1;
    if act & UP != 0 {
        s.menu.cursor[tab] = (at + opts.len() - 1) % opts.len();
        s.menu.note = None;
    } else if act & DOWN != 0 {
        s.menu.cursor[tab] = (at + 1) % opts.len();
        s.menu.note = None;
    } else if let (Entry::Bind(o), true) = (o, act & (LEFT | RIGHT | CONFIRM) != 0) {
        let name = mnk::CONTROLS[o].0;
        if act & LEFT != 0 {
            s.menu.note = Some(match mnk::unbind(name) {
                Ok(()) => format!("{}: sem tecla.", mnk::CONTROLS[o].1),
                Err(e) => format!("Não deu para tirar a tecla ({e})."),
            });
        } else {
            s.menu.waiting = Some((o, act & RIGHT != 0));
            s.menu.note = None;
        }
    } else if let (Entry::Opt(o), true) = (o, act & (LEFT | RIGHT | CONFIRM) != 0) {
        // The values at the right: nothing changes until one is used.
        s.menu.choosing = Some((o, in_use(&s.opts[o]).unwrap_or(0)));
        s.menu.note = None;
    }
    // The cursor's row stays in view, with its heading if that is just
    // above it.
    let at = opts[s.menu.cursor[tab].min(opts.len() - 1)].0;
    let top = &mut s.menu.top[tab];
    if at < *top || (at > 0 && at - 1 < *top && matches!(rows[at - 1], Entry::Section(_))) {
        *top = if at > 0 && matches!(rows[at - 1], Entry::Section(_)) { at - 1 } else { at };
    }
    while *top < at && !fits(&rows, *top, at) {
        *top += 1;
    }
}

/// Every option back to its default: those the launcher set and the menu
/// left alone stay as the launcher has them; the menu's changes to the
/// launcher's options are dropped from its profile, so that the
/// launcher's own come back at the next start.
fn restore_all(s: &mut State) {
    let mut n = 0;
    for o in 0..s.opts.len() {
        if s.opts[o].env.is_none() && s.opts[o].wanted.is_some() {
            change(s, o, None);
            n += 1;
        }
    }
    forget_for_launcher();
    println!("settings       menu: {n} options put back to their defaults");
    s.menu.note = Some(
        "Pronto: tudo voltou ao padrão. O que foi escolhido no launcher volta a valer na próxima abertura.".to_owned(),
    );
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to && opt.env.is_none() {
        return;
    }
    // Set by the launcher: from now on the menu's value, here and at the
    // next start (the launcher's profile keeps it, `keep_for_launcher`).
    opt.env = None;
    if let Some(var) = opt.def.env {
        let def = opt.def;
        let text = to.map(|i| match def.target {
            // (A title field's variable takes the number alone: 300 for "unlimited".)
            Target::UpscalerScale | Target::Field { .. } => format!("{}", def.choices[i].value),
            Target::Variable(_) => super::variable_text(def, i),
            _ => def.choices[i].text.to_owned(),
        });
        keep_for_launcher(var, text.as_deref());
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!("settings       menu: {} {} -> {}, {when}; {saved}", def.key, was, opt.text(to));
    if def.target == Target::RayTracingOff {
        super::requeue_ray_tracing(s);
    }
}

fn setting_label(def: &rockstche_game::settings::Setting) -> &str {
    let key = format!("setting.{}.label", def.key);
    rockstche_core::i18n::lookup(&key).unwrap_or(def.label)
}

fn setting_about(def: &rockstche_game::settings::Setting) -> &str {
    let key = format!("setting.{}.about", def.key);
    rockstche_core::i18n::lookup(&key).unwrap_or(def.about)
}

/// At most `n` characters of `text`.
fn short(text: String, n: usize) -> String {
    if text.chars().count() <= n {
        return text;
    }
    let mut cut: String = text.chars().take(n - 3).collect();
    cut.push_str("...");
    cut
}

/// An option's row.
fn line(s: &State, o: usize, selected: bool) -> Line {
    let opt = &s.opts[o];
    let n = opt.def.choices.len() + 1;
    let cur = current(opt);
    let value = match (&opt.env, cur) {
        (Some(_), Some(i)) => opt.display_text(pick(i)),
        (Some((text, _)), None) => text.clone(),
        (None, _) => opt.display_text(opt.wanted),
    };
    let (control, value, step) = if is_switch(opt) {
        let on = switch_on(opt);
        (Control::Toggle(on), if on { "Sim" } else { "Não" }.to_owned(), None)
    } else if is_scale(opt) {
        (Control::Slider(scale_at(opt)), value, None)
    } else {
        (Control::Arrows, value, Some((cur.map_or(0, |i| i + 1), n)))
    };
    let tag = selected.then(|| match opt.when(s.live) {
        When::Now | When::Reset => ("MUDA JÁ".to_owned(), Tag::Now),
        When::Start(_) => ("PRÓXIMA ABERTURA".to_owned(), Tag::Later),
    });
    Line {
        label: short(setting_label(opt.def).to_owned(), 40),
        value: short(value, if selected { 26 } else { 34 }),
        step,
        control,
        tag,
        selected,
    }
}

/// A row of the MOUSE E TECLADO tab: the control and its keys.
fn bind_line(s: &State, b: usize, selected: bool) -> Line {
    let (name, label) = mnk::CONTROLS[b];
    let value = match s.menu.waiting {
        Some((row, add)) if row == b => if add { "aperte mais uma tecla..." } else { "aperte a nova tecla..." }.to_owned(),
        _ => mnk::binding_text(name).unwrap_or_else(|| "(nenhuma)".to_owned()),
    };
    Line {
        label: short(label.to_owned(), 40),
        value: short(value, if selected { 26 } else { 34 }),
        step: None,
        control: Control::Arrows,
        tag: selected.then(|| ("MUDA JÁ".to_owned(), Tag::Now)),
        selected,
    }
}

/// The page for the menu as it stands, shown from the next present.
fn show(s: &State) {
    let tab = s.menu.tab;
    let rows = entries(s, tab);
    let opts = options(&rows);
    let at = s.menu.cursor[tab].min(opts.len().saturating_sub(1));
    let selected_row = opts.get(at).map(|&(row, _)| row);
    let top = s.menu.top[tab].min(rows.len().saturating_sub(1));
    let mut items = Vec::new();
    let mut last = top;
    while last < rows.len() && fits(&rows, top, last) {
        last += 1;
    }
    for (row, e) in rows.iter().enumerate().take(last).skip(top) {
        items.push(match e {
            Entry::Section(name) => Item::Section((*name).to_owned()),
            Entry::Opt(o) => Item::Line(line(s, *o, Some(row) == selected_row)),
            Entry::Bind(b) => Item::Line(bind_line(s, *b, Some(row) == selected_row)),
        });
    }
    let (mut about_title, mut about, mut about_dim) = (String::new(), Vec::new(), Vec::new());
    let mut values = None;
    if let Some(&(_, Entry::Bind(b))) = opts.get(at) {
        about_title = mnk::CONTROLS[b].1.to_uppercase();
        about.push(
            "Enter troca a tecla (aperte a nova; vale também botão do mouse). Seta para a direita acrescenta \
             mais uma tecla; seta para a esquerda tira a tecla. Esc cancela a espera."
                .to_owned(),
        );
        about_dim.push("Muda na hora e fica salvo em bindings.ini. Os ícones de tecla do jogo mudam na próxima abertura.".to_owned());
        if !mnk::enabled() {
            about_dim.push("Mouse e teclado está desligado: ligue no começo desta aba para as teclas valerem.".to_owned());
        }
    } else if let Some(&(_, Entry::Opt(o))) = opts.get(at) {
        let opt = &s.opts[o];
        about_title = setting_label(opt.def).to_uppercase();
        about.push(setting_about(opt.def).to_owned());
        values = Some(Values {
            names: value_names(opt),
            in_use: in_use(opt),
            marked: s.menu.choosing.filter(|&(c, _)| c == o).map(|(_, at)| at),
        });
        let when = opt.when(s.live);
        about_dim.push(file::when_localized(when));
        if opt.env.is_some() {
            about_dim.push(
                "Valor escolhido no launcher. Mudando aqui, a escolha vale também nas próximas aberturas.".to_owned(),
            );
        }
        let running = if opt.wanted != opt.running && !matches!(when, When::Now | When::Reset) {
            rockstche_core::i18n::format("menu.status.this_run", &[&opt.display_text(opt.running)])
        } else {
            super::ours_status(opt.def.target)
        };
        if !running.is_empty() {
            about_dim.push(running);
        }
        if s.manager.is_none() && opt.def.target.in_block() {
            about_dim.push(rockstche_core::i18n::text("menu.status.no_hooks").to_owned());
        }
    }
    let on_a_key = matches!(opts.get(at), Some((_, Entry::Bind(_))));
    let dialog = s.menu.confirm.then(|| if on_a_key {
        Dialog {
            title: "TECLAS DE VOLTA AO PADRÃO?".to_owned(),
            text: "Todas as teclas desta aba voltam às originais (W A S D, Espaço, Shift...).".to_owned(),
            buttons: vec![("CONFIRMAR".to_owned(), "A".to_owned()), ("CANCELAR".to_owned(), "B".to_owned())],
        }
    } else { Dialog {
        title: "RESTAURAR TUDO PARA O PADRÃO?".to_owned(),
        text: "Todas as configurações deste menu voltam ao padrão. O que foi escolhido no launcher volta a valer \
               na próxima abertura. Use se algo ficou ruim e você não sabe como voltar."
            .to_owned(),
        buttons: vec![("CONFIRMAR".to_owned(), "A".to_owned()), ("CANCELAR".to_owned(), "B".to_owned())],
    }});
    let choosing = s.menu.choosing.is_some();
    let buttons = if choosing {
        [("USAR ESTA OPÇÃO", "A"), ("SAIR SEM MUDAR", "B")]
    } else {
        [("RESTAURAR PADRÃO", "X"), ("VOLTAR", "B")]
    };
    let keys = if choosing {
        "Teclado: cima e baixo escolhem  ·  Enter usa esta opção  ·  Esc sai sem mudar"
    } else if on_a_key {
        "Teclado: cima e baixo escolhem  ·  Enter troca a tecla  ·  Tab / PgDn / PgUp trocam a aba  ·  R restaura  ·  Esc ou F10 fecha"
    } else {
        "Teclado: cima e baixo escolhem  ·  Enter abre as opções  ·  Tab / PgDn / PgUp trocam a aba  ·  R restaura  ·  Esc ou F10 fecha"
    };
    overlay::show_screen(Screen {
        title: "CONFIGURAÇÕES".to_owned(),
        brand: "ROCKSTCHE".to_owned(),
        corner: "ROCKSTCHE · F10".to_owned(),
        tabs: TABS.iter().map(|t| t.name.to_owned()).collect(),
        tab,
        items,
        about_title,
        about,
        about_dim,
        values,
        note: s.menu.note.clone(),
        count: if opts.is_empty() { String::new() } else { format!("{} / {}", at + 1, opts.len()) },
        buttons: buttons.map(|(label, key)| (label.to_owned(), key.to_owned())).to_vec(),
        keys: keys.to_owned(),
        dialog,
    });
}

/// Keeps a change of an option the launcher sets (its variable `var`) for
/// the next start: `RTCHE_JOGO_<var>=<text>` in the launcher's profile
/// (`RTCHE_PROFILE_FILE`, which `rockstche play` names), which `play` puts
/// over the launcher's own value; with no text (the default) the line goes,
/// and the launcher's value is used again. The launcher takes the line into
/// its own settings when it opens, and drops it when the player changes that
/// setting there.
fn keep_for_launcher(var: &str, text: Option<&str>) {
    let key = format!("RTCHE_JOGO_{var}");
    let line = text.map(|text| format!("{key}={text}"));
    rewrite_profile(|k| k == key, line.as_deref());
}

/// Drops every `RTCHE_JOGO_` line from the launcher's profile: the
/// launcher's own values come back at the next start.
fn forget_for_launcher() {
    rewrite_profile(|k| k.starts_with("RTCHE_JOGO_"), None);
}

/// The launcher's profile without the lines whose key `drop` names, and
/// `add` after them.
fn rewrite_profile(drop: impl Fn(&str) -> bool, add: Option<&str>) {
    let Some(path) = std::env::var_os("RTCHE_PROFILE_FILE").map(std::path::PathBuf::from) else {
        return;
    };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<&str> =
        old.lines().filter(|l| l.trim().split_once('=').is_none_or(|(k, _)| !drop(k.trim()))).collect();
    lines.extend(add);
    let mut new = lines.join("\r\n");
    new.push_str("\r\n");
    if let Err(e) = save(&path, &new) {
        println!("settings       menu: the launcher's profile not written ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_cap_goes_up_to_none_and_its_variable_takes_every_choice() {
        let def = rockstche_game::settings::SETTINGS.iter().find(|s| s.key == "frame_rate").unwrap();
        let shown: Vec<_> = def.choices.iter().map(|c| super::super::display_choice(def.target, c.text)).collect();
        assert_eq!(shown, ["30", "40", "50", "60", "120", "Ilimitado"]);
        // As `change` writes it for the launcher, and the variable is read back.
        for c in def.choices {
            assert!(format!("{}", c.value).parse::<u32>().is_ok_and(|v| (1..=1000).contains(&v)), "{}", c.text);
        }
    }

    #[test]
    fn every_tab_names_options_there_are_and_none_twice() {
        let mut seen = std::collections::BTreeSet::new();
        for key in TABS.iter().flat_map(|t| t.sections).flat_map(|(_, keys)| *keys) {
            assert!(seen.insert(*key), "{key} twice");
            if !matches!(*key, "upscaler_sharpener" | "nvapi_cvv") {
                assert!(rockstche_game::settings::SETTINGS.iter().any(|s| s.key == *key), "{key}");
            }
        }
        assert_eq!(TABS[CONTROLS_TAB].name, "MOUSE E TECLADO");
    }

    #[test]
    fn marking_a_value_goes_round_and_only_confirm_uses_it() {
        assert_eq!(choose(DOWN, 0, 4), Choice::Mark(1));
        assert_eq!(choose(DOWN, 3, 4), Choice::Mark(0));
        assert_eq!(choose(UP, 0, 4), Choice::Mark(3));
        assert_eq!(choose(RIGHT, 2, 4), Choice::Mark(2));
        assert_eq!(choose(RESTORE, 2, 4), Choice::Mark(2));
        assert_eq!(choose(CONFIRM, 2, 4), Choice::Use(2));
        assert_eq!(choose(BACK, 2, 4), Choice::Leave);
        assert_eq!(choose(LEFT, 2, 4), Choice::Leave);
    }
}
