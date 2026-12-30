//! Build a picture and its row-to-item map together, only on changes.

use super::*;
use catalog::Kind;
use change::{Steps, default_value, effective, waits_for_start};
use rockstche_core::i18n::{say, say_any, say_with};
use rockstche_game::settings::{Target as OptionTarget, When};
use rockstche_overlay::settings::{Control, Dialog, Info, PadHint, PadLook, Row, Setting, Tag, Values};

pub(super) fn refresh(s: &mut State, now: Instant, mut dirty: bool) {
    let playstation = crate::modules::gameinput::playstation_connected();
    dirty |= std::mem::replace(&mut s.menu.playstation, playstation) != playstation;
    let look = crate::modules::gameinput::pad_look_playstation();
    dirty |= std::mem::replace(&mut s.menu.pad_look_ps, look) != look;
    if s.menu.sampled.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(500)) {
        let frame_gen = rockstche_gpu::dlssfg::live();
        dirty |= frame_gen != s.menu.frame_gen;
        s.menu.frame_gen = frame_gen;
        s.menu.sampled = Some(now);
    }
    if !dirty {
        return;
    }
    let view = build(s);
    if s.menu.shown.as_ref() != Some(&view) {
        overlay::show_settings(view.clone());
        s.menu.shown = Some(view);
    }
}

fn visible(s: &State, item: Item) -> bool {
    let Item::Option(key) = item else { return true };
    option(s, key).is_some() && catalog::usable(key) && catalog::relevant(key, &|k| {
        // A choice that waits for Enter changes no other row yet.
        option(s, k).and_then(|opt| {
            let waits = matches!(s.menu.unconfirmed(), Some(Item::Option(key)) if key == k);
            if waits { change::used(s, opt) } else { effective(s, opt) }
        }).unwrap_or_default()
    })
}

pub(super) fn build(s: &mut State) -> SettingsView {
    let page = s.menu.page;
    let mut rows = Vec::new();
    let mut items = Vec::new();
    if Tab::ALL[page] == Tab::DualSense && !s.menu.playstation {
        rows.push(Row::Heading { title: say(catalog::FOR_PLAYSTATION).into(), note: None, major: false });
        items.push(None);
    }
    for group in catalog::groups(Tab::ALL[page]) {
        let mut entries = group.items.iter().copied().filter(|&item| visible(s, item)).peekable();
        if entries.peek().is_none() {
            continue;
        }
        rows.push(Row::Heading {
            title: say(group.title).to_uppercase(),
            note: group.note.map(|note| say(note).to_owned()),
            major: group.major,
        });
        items.push(None);
        for item in entries {
            rows.push(Row::Setting(setting(s, item)));
            items.push(Some(item));
        }
    }

    let selected = s.menu.selected().and_then(|item| items.iter().position(|&i| i == Some(item)))
        .or_else(|| items.iter().position(Option::is_some)).unwrap_or_default();
    let item = items.get(selected).copied().flatten();
    let choices = items.iter().flatten().count();
    let count = item.map(|_| format!("{} / {choices}", items[..=selected].iter().flatten().count())).unwrap_or_default();
    s.menu.positions[page].item = item;
    s.menu.items = items;
    let list = item.filter(|_| s.menu.lists).and_then(|i| change::list(s, i));
    let menu_key = crate::modules::gameinput::mnk::vk_name(crate::modules::gameinput::menu_key());
    let mut view = SettingsView {
        window: option(s, "menu_window").is_some_and(|o| effective(s, o).is_some_and(|v| v >= 0.5)),
        title: say("Settings").to_uppercase(),
        brand: "ROCKSTCHE".into(),
        corner: format!("ROCKSTCHE {}  ·  {menu_key}", overlay::version()),
        tabs: Tab::ALL.map(|t| say(t.name()).to_uppercase()).into(),
        tab: page,
        rows,
        selected,
        scroll: s.menu.positions[page].scroll,
        count,
        info: item.map(|i| info(s, i)).unwrap_or_default(),
        values: list.map(|l| Values { names: l.names, in_use: l.in_use, marked: s.menu.choosing }).unwrap_or_default(),
        in_use: say("In use").to_uppercase(),
        status: s.menu.status.clone().or_else(|| item.and_then(|i| status(s, i))),
        keys: keys(s, item, &menu_key),
        buttons: buttons(s),
        pad: look(s),
        dialog: s.menu.question.map(question),
        hover: s.menu.hover,
    };
    view.scroll = view.scroll.min(view.scroll_most());
    if std::mem::take(&mut s.menu.reveal) && item.is_some() {
        view.scroll = view.scroll_to(selected);
    }
    s.menu.positions[page].scroll = view.scroll;
    view
}

fn look(s: &State) -> PadLook {
    if s.menu.pad_look_ps { PadLook::PlayStation } else { PadLook::Xbox }
}

/// The pad's buttons, in the overlay's order.
const A: u8 = 0;
const B: u8 = 1;
const X: u8 = 2;

fn hint(button: u8, action: &str) -> PadHint {
    PadHint { button, action: say(action).to_uppercase() }
}

/// What the buttons at the bottom do. None while a key or a button is waited for.
fn buttons(s: &State) -> Vec<PadHint> {
    if s.menu.rebind.is_some() || s.menu.pad_rebind.is_some() {
        Vec::new()
    } else if s.menu.choosing.is_some() {
        vec![hint(A, "Use this option"), hint(B, "Leave without a change")]
    } else {
        vec![hint(X, "Restore defaults"), hint(B, "Back")]
    }
}

/// What the keyboard does now.
fn keys(s: &State, item: Option<Item>, menu: &str) -> String {
    let text = if s.menu.pad_rebind.is_some() {
        "Controller: press the new button within 5 seconds  ·  Esc cancels"
    } else if s.menu.rebind.is_some() {
        "Keyboard: press the new key or a mouse button  ·  Del clears it  ·  Esc cancels"
    } else if s.menu.question.is_some() {
        "Keyboard: Enter confirms  ·  Esc cancels"
    } else if s.menu.choosing.is_some() {
        "Keyboard: up and down choose  ·  Enter uses this option  ·  Esc leaves without a change"
    } else if s.menu.unconfirmed().is_some() {
        "Keyboard: Enter applies  ·  left and right change  ·  up and down cancel"
    } else {
        let does = match item {
            Some(Item::Control(Id::Bind(_))) => "Enter changes the key",
            Some(Item::Pad(at)) if at != catalog::RESET_BUTTONS => "Enter changes the button",
            _ => "Enter opens the options",
        };
        return say_with(
            "Keyboard: up and down choose  ·  {0}  ·  Tab / PgDn / PgUp change the tab  ·  R restores  ·  Esc or {1} closes",
            &[&say(does), &menu],
        );
    };
    say(text).into()
}

fn question(what: Restore) -> Dialog {
    let (title, text) = match what {
        Restore::Options => (
            "Put everything back to its default?",
            "Every option of this menu goes back to its default. What you chose in the launcher counts again the next \
             time you open the game. Use it when something got worse and you do not know how to go back.",
        ),
        Restore::Keys => (
            "Keys back to their defaults?",
            "Every mouse option and every key of this tab goes back to the original (W A S D, Space, Shift...).",
        ),
        Restore::Buttons => (
            "Controller buttons back to their defaults?",
            "Every action goes back to its own button, on foot and in every vehicle.",
        ),
    };
    Dialog {
        title: say(title).to_uppercase(),
        text: say(text).into(),
        buttons: vec![hint(A, "Confirm"), hint(B, "Cancel")],
    }
}

pub(super) fn yes_or_no(on: bool) -> String {
    say(if on { "Yes" } else { "No" }).into()
}

pub(super) fn value(opt: &Opt, number: Option<f64>) -> String {
    let Some(v) = number else {
        return if opt.def.page == rockstche_game::settings::Page::Controller {
            say_any(change::default_text(opt)).into_owned()
        } else {
            say("Game").into()
        };
    };
    if let Some(c) = opt.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
        return say_any(catalog::choice(opt.def.key, c.text)).into_owned();
    }
    if opt.def.target == OptionTarget::ColorFilter {
        return format!("{v:.0}%");
    }
    if opt.def.target == OptionTarget::PanelScale {
        return format!("{:.0}%", v * 100.0);
    }
    opt.number(v).replace('x', "×")
}

/// What a setting does with no choice, in words.
pub(super) fn default_name(s: &State, opt: &Opt) -> String {
    if opt.def.key == framegen::GENERATOR {
        framegen::auto_label(&s.menu.frame_gen)
    } else {
        value(opt, default_value(s, opt))
    }
}

/// What a row does and how to use it, said apart.
fn about(text: &str) -> String {
    match text.strip_suffix(controls::KEY_HELP) {
        Some("") => say(controls::KEY_HELP).into(),
        Some(what) => format!("{} {}", say(what.trim_end()), say(controls::KEY_HELP)),
        None => say(text).into(),
    }
}

/// A trigger's own strength that is not chosen: it goes with Trigger strength.
const FOLLOWS: &str = "Match trigger strength";

fn follows(s: &State, opt: &Opt) -> bool {
    opt.env.is_none()
        && s.menu.shown_index(Item::Option(opt.def.key)).or(opt.wanted).is_none()
        && catalog::follows_trigger_strength(opt.def)
}

fn shown_value(s: &State, opt: &Opt, number: Option<f64>) -> String {
    if framegen::is_auto(s, opt) { framegen::auto_label(&s.menu.frame_gen) } else { value(opt, number) }
}

fn setting(s: &State, item: Item) -> Setting {
    let pending = s.menu.shown_index(item);
    match item {
        Item::Option(key) => {
            let opt = option(s, key).unwrap();
            let def = opt.def;
            let current = effective(s, opt);
            let control = if matches!(def.target, OptionTarget::OutputSize { .. }) {
                let (w, h) = output();
                Control::Fixed(if w == 0 { value(opt, current) } else { format!("{w}×{h}") })
            } else if opt.env.is_some() || opt.held().is_some() {
                Control::Fixed(shown_value(s, opt, current))
            } else {
                let steps = Steps::option(s, opt);
                let index = steps.at.unwrap_or_default();
                let count = steps.order.len();
                match catalog::kind(def) {
                    Kind::Fixed => Control::Fixed(value(opt, current)),
                    Kind::Switch => Control::Switch(current.is_some_and(|v| v != 0.0)),
                    Kind::Slider => Control::Slider {
                        value: value(opt, current),
                        fraction: index as f32 / count.saturating_sub(1).max(1) as f32,
                    },
                    Kind::Stepper => Control::Stepper { value: shown_value(s, opt, current), index, count },
                }
            };
            let saved = change::chosen(s, opt);
            let tag = if s.menu.unconfirmed() == Some(item) {
                Some(warn("Not applied"))
            } else if let Some(text) = framegen::report(s, key).tag {
                Some(Tag { text: say_any(text).into_owned(), warn: true })
            } else if opt.env.is_some() && !def.at_launch() {
                Some(say("Environment").into())
            } else if opt.held().is_some() {
                Some(say("Raw reflections").into())
            } else if waits_for_start(s, opt, saved) {
                Some(Tag { warn: s.menu.lists, ..say("Next start").into() })
            } else if follows(s, opt) {
                // Its slider has only room for a number.
                Some(say(FOLLOWS).into())
            } else {
                changes(s, item, !matches!(opt.when(s.live), When::Start(_)))
            };
            let changed = opt.env.is_none() && saved.is_some_and(|i| {
                default_value(s, opt).is_none_or(|v| (def.choices[i].value - v).abs() >= 1e-4)
            });
            Setting { label: catalog::label(key).into(), word: word(&control), control, tag, changed }
        }
        Item::Control(id) => {
            if let Some((_, value)) = controls::fixed(id) {
                return Setting {
                    label: say(controls::words(id).0).into(),
                    control: Control::Fixed(say(value).into()),
                    tag: Some(say("Environment").into()),
                    ..Default::default()
                };
            }
            let listening = s.menu.rebind.as_ref().is_some_and(|rb| id == Id::Bind(rb.control_idx));
            let control = if id == Id::ResetDefaults && s.menu.armed {
                Control::Button(say("Press again to reset").into())
            } else {
                in_words(controls::control(id, pending, listening))
            };
            let changed = !controls::is_default(id);
            let tag = if controls::waits_for_start(id, pending) {
                Some(Tag { warn: s.menu.lists, ..say("Next start").into() })
            } else {
                changes(s, item, !controls::next_start(id))
            };
            Setting { label: say(controls::words(id).0).into(), word: word(&control), control, tag, changed }
        }
        Item::Pad(at) => {
            let label = say(catalog::pad_words(at).label).into();
            let layout = change::Layout::read(s);
            let Some(a) = change::pad_action(at) else {
                let text = if s.menu.armed { "Press again to reset" } else { "Reset" };
                return Setting { label, control: Control::Button(say(text).into()), changed: layout.any_moved(), ..Default::default() };
            };
            // The buttons that do the action, as a key row shows its keys.
            let listening = s.menu.pad_rebind.as_ref().is_some_and(|p| p.at == at);
            let buttons = layout.pressing(&a);
            let word = say(if listening { "press the new button..." } else { "(none)" }).to_owned();
            let control = Control::Pad { buttons, look: look(s), listening };
            Setting { label, control, word, tag: changes(s, item, true), changed: layout.moved(&a) }
        }
    }
}

/// The words beside a switch.
fn word(control: &Control) -> String {
    if let Control::Switch(on) = control { yes_or_no(*on) } else { String::new() }
}

/// A control's own words in the player's language.
fn in_words(control: Control) -> Control {
    match control {
        Control::Stepper { value, index, count } => Control::Stepper { value: say_any(value).into_owned(), index, count },
        Control::Key { text, listening: true } => Control::Key { text: say_any(text).into_owned(), listening: true },
        Control::Key { text, listening } => Control::Key { text: key_names(&text), listening },
        Control::Button(text) => Control::Button(say_any(text).into_owned()),
        other => other,
    }
}

/// "Space, Up" in the player's language.
fn key_names(text: &str) -> String {
    text.split(", ").map(say).collect::<Vec<_>>().join(", ")
}

/// When a change of the selected row counts: at once, or the next time the game opens.
fn changes(s: &State, item: Item, now: bool) -> Option<Tag> {
    (s.menu.lists && s.menu.selected() == Some(item)).then(|| if now { say("Changes now").into() } else { warn("Next start") })
}

fn warn(text: &str) -> Tag {
    Tag { text: say(text).into(), warn: true }
}

fn fixed_info(title: &str, about: &str, var: &str) -> Info {
    Info {
        title: title.into(),
        about: format!("{about} {}", say_with("The environment variable {0} fixes this value.", &[&var])),
        ..Info::default()
    }
}

fn info(s: &State, item: Item) -> Info {
    let report = match item {
        Item::Option(key) => framegen::report(s, key),
        Item::Control(_) | Item::Pad(_) => Default::default(),
    };
    let mut facts = Vec::new();
    let (title, about, applies, default) = match item {
        Item::Option(key) => {
            let opt = option(s, key).unwrap();
            let (label, about) = (catalog::label(key), catalog::about(key));
            if opt.def.at_launch() {
                return Info { title: label.into(), about: about.into(), ..Info::default() };
            }
            if opt.env.is_some() && let Some(var) = opt.def.env {
                let facts = framegen::facts(s, key);
                return Info { notice: report.notice, facts, ..fixed_info(label, about, var) };
            }
            if let Some(why) = opt.held() {
                return Info {
                    title: label.into(), about: about.into(), notice: Some(say(why).into()), ..Info::default()
                };
            }
            let applies = match opt.when(s.live) {
                When::Now => "Now",
                When::Reset => "Now, the picture resets once",
                When::Start(_) => "Next start",
            };
            facts = framegen::facts(s, key);
            (label, about.to_owned(), report.applies.unwrap_or(applies), default_name(s, opt))
        }
        Item::Control(id) => {
            let (label, text) = controls::words(id);
            let (label, text) = (say(label), about(text));
            if let Some((var, _)) = controls::fixed(id) {
                return fixed_info(label, &text, var);
            }
            if id == Id::ResetDefaults {
                return Info { title: label.into(), about: text, ..Info::default() };
            }
            let applies = if controls::next_start(id) { "Next start" } else { "Now" };
            (label, text, applies, key_names(&controls::default_text(id)))
        }
        Item::Pad(at) => {
            let words = catalog::pad_words(at);
            let Some(a) = change::pad_action(at) else {
                return Info { title: say(words.label).into(), about: say(words.about).into(), ..Info::default() };
            };
            let default = say(crate::modules::gameinput::remap::name(a.button)).to_owned();
            (say(words.label), format!("{} {}", say(words.about), say(catalog::PAD_HELP)), "Now", default)
        }
    };
    facts.insert(0, (say("Applies").into(), say(applies).into()));
    // The list of values begins with the default.
    if !s.menu.lists || change::list(s, item).is_none() {
        facts.push((say("Default").into(), default));
    }
    Info { title: title.into(), notice: report.notice, about, facts }
}

pub(super) fn status(s: &State, item: Item) -> Option<Status> {
    let text = match item {
        Item::Control(_) if s.menu.rebind.is_some() => say("Press a key or Mouse1 to Mouse5.").into(),
        Item::Control(_) => say(controls::active().err()?).to_owned(),
        Item::Pad(_) if s.menu.pad_rebind.is_some() => say("Press a controller button within 5 seconds. Esc cancels.").into(),
        Item::Pad(_) if !crate::mouselook::pad_screens_supported() => {
            say("Button remapping is not active on this game version. Your choices are saved.").into()
        }
        Item::Pad(_) => return None,
        Item::Option(key) => {
            let opt = option(s, key)?;
            if s.menu.unconfirmed() == Some(item) {
                let confirm = if s.menu.pad_look_ps { "Cross" } else { "A" };
                let to = value(opt, effective(s, opt));
                return Some(Status {
                    text: say_with("Press Enter or {0}, or click this row, to switch to {1}.", &[&confirm, &to]),
                    problem: false,
                });
            }
            // Whatever the next start will do: this run needs one.
            if opt.def.target == OptionTarget::RawReflections && rockstche_gpu::rrraw::overdue() {
                return Some(Status { text: say_any(rockstche_gpu::rrraw::status()).into_owned(), problem: true });
            }
            if s.manager.is_none() && opt.def.target.in_block() && !opt.def.at_launch() {
                return Some(Status {
                    text: say("This game build cannot apply this setting.").into(),
                    problem: true,
                });
            }
            if framegen::report(s, key).blocked && s.menu.frame_gen.running.is_none() {
                return Some(Status { text: say("Frame generation is not running.").into(), problem: true });
            }
            if waits_for_start(s, opt, opt.wanted) {
                let running = opt.running.map(|i| opt.def.choices[i].value).or_else(|| default_value(s, opt));
                say_with("This run: {0}", &[&value(opt, running)])
            } else {
                say_any(crate::settings::ours_status(opt.def)).into_owned()
            }
        }
    };
    (!text.is_empty()).then_some(Status { text, problem: false })
}
