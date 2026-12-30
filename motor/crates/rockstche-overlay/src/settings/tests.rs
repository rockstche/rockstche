use super::layout::*;
use super::*;
use crate::text::{fit, measure};
use crate::Rect;

fn setting(label: &str, control: Control) -> Row {
    let word = if matches!(control, Control::Switch(true)) { "Sim" } else { "Não" };
    Row::Setting(Setting { label: label.into(), control, word: word.into(), ..Setting::default() })
}

fn hints(names: [&str; 2]) -> Vec<PadHint> {
    names.into_iter().zip([2, 1]).map(|(action, button)| PadHint { button, action: action.into() }).collect()
}

const TABS: [&str; 12] = [
    "TELA", "UPSCALING E QUADROS", "DESEMPENHO", "IMAGEM", "MELHORIAS", "RAY TRACING", "TEXTURAS", "JOGO",
    "DUALSENSE", "BOTÕES DO CONTROLE", "MOUSE E TECLADO", "AVANÇADO",
];

fn page(window: bool) -> SettingsView {
    let mut rows = vec![
        Row::Heading { title: "UPSCALER".into(), note: None, major: false },
        setting("Upscaler", Control::Stepper { value: "FSR".into(), index: 1, count: 4 }),
        setting("HDR", Control::Switch(true)),
        setting("Brilho máximo", Control::Slider { value: "1000 nits".into(), fraction: 0.5 }),
        setting("Habilidade especial", Control::Key { text: "CapsLock, Mouse4".into(), listening: false }),
        setting("Voltar as teclas ao padrão", Control::Button("Voltar".into())),
        setting("Resolução", Control::Fixed("1920×1080".into())),
    ];
    rows.extend(vec![setting("Sombras", Control::Switch(false)); 10]);
    rows.push(Row::Heading {
        title: "NÃO TESTADAS".into(),
        note: Some("Algumas opções podem estragar a imagem. ".repeat(5)),
        major: true,
    });
    rows.extend(vec![setting("Sombras do sol", Control::Switch(true)); 12]);
    SettingsView {
        window,
        title: "CONFIGURAÇÕES".into(),
        brand: "ROCKSTCHE".into(),
        corner: "ROCKSTCHE 1.0.0 · F10".into(),
        tabs: TABS.map(String::from).into(),
        rows,
        selected: 1,
        count: "1 / 28".into(),
        info: Info {
            title: "UPSCALER".into(),
            about: "Uma descrição comprida de como a imagem muda. ".repeat(6),
            facts: vec![("Vale".into(), "agora".into()), ("Padrão".into(), "FSR".into())],
            ..Info::default()
        },
        values: Values {
            names: (0..14).map(|n| format!("valor {n}")).collect(), in_use: Some(1), marked: None,
        },
        in_use: "EM USO".into(),
        keys: "Teclado: cima e baixo escolhem  ·  Enter abre as opções  ·  Tab / PgDn / PgUp trocam a aba  ·  \
               R restaura  ·  Esc ou F10 fecha".into(),
        buttons: hints(["RESTAURAR PADRÃO", "VOLTAR"]),
        ..SettingsView::default()
    }
}

fn dialog() -> Dialog {
    Dialog {
        title: "RESTAURAR TUDO PARA O PADRÃO?".into(),
        text: "Todas as configurações deste menu voltam ao padrão. ".repeat(3),
        buttons: hints(["CONFIRMAR", "CANCELAR"]),
    }
}

fn control(view: &SettingsView, index: usize) -> Rect {
    let list = List::new(view);
    let (_, row, _) = list.visible_rows().find(|(i, _, _)| *i == index).unwrap();
    let Row::Setting(setting) = &view.rows[index] else { panic!("expected setting") };
    control_rect(setting, row.center().y)
}

/// Every tab is whole and in sight, above the rows, in a window and on a page.
#[test]
fn every_tab_is_whole_beside_the_others() {
    for window in [false, true] {
        let mut view = page(window);
        for count in [TABS.len(), 5] {
            view.tabs.truncate(count);
            let tabs = tabs(&view);
            assert_eq!(tabs.pills.is_none(), window);
            let mut last: Option<Rect> = None;
            for (i, rect) in tabs.places.iter().enumerate() {
                assert!(rect.x >= LEFT && rect.right() <= right(&view) && rect.bottom() <= LIST.y, "{rect:?}");
                assert!(measure(&view.tabs[i], tabs.style) + 2.0 * tabs.inset <= rect.width + 0.01);
                assert_eq!(view.target(rect.center()), Some(Target::Tab(i)));
                if let Some(last) = last {
                    assert!(rect.x >= last.right() || rect.y >= last.bottom());
                }
                last = Some(*rect);
            }
        }
    }
}

/// A row of controller buttons is as wide as its pictures, says so when it has
/// none or listens, and is pressed like a key.
#[test]
fn a_pad_row_shows_its_buttons_and_is_pressed_like_a_key() {
    let row = |buttons: Vec<u8>, listening: bool| Setting {
        word: "aperte um botão".into(),
        control: Control::Pad { buttons, look: PadLook::PlayStation, listening },
        ..Setting::default()
    };
    let one = control_rect(&row(vec![0], false), 100.0);
    let three = control_rect(&row(vec![0, 1, 2], false), 100.0);
    assert!(three.width > one.width);
    assert_eq!(control_rect(&row(vec![3], true), 100.0).width, measure("aperte um botão", LABEL));
    let mut view = page(true);
    view.rows[1] = Row::Setting(row(vec![2], false));
    let rect = control(&view, 1);
    assert_eq!(view.target(rect.center()), Some(Target::Press(1)));
}

#[test]
fn pointer_hits_controls_before_their_rows() {
    for window in [false, true] {
        let view = page(window);
        let [previous, next] = arrows(control(&view, 1).center().y);
        for (bounds, expected) in [
            (close(&view), Target::Close),
            (previous, Target::Previous(1)),
            (next, Target::Next(1)),
            (control(&view, 2), Target::Switch(2)),
            (control(&view, 3), Target::Slider(3, 0.5)),
            (control(&view, 4), Target::Press(4)),
            (control(&view, 5), Target::Press(5)),
            (control(&view, 6), Target::Row(6)),
            (List::new(&view).thumb().unwrap(), Target::Scrollbar(0.0)),
            (actions(&view)[0].all, Target::Button(0)),
            (actions(&view)[1].ring, Target::Button(1)),
        ] {
            assert!(bounds.height >= 24.0);
            assert_eq!(view.target(bounds.center()), Some(expected), "{window}");
        }
        assert_eq!(view.target(Point::new(LABEL_X, control(&view, 1).center().y)), Some(Target::Row(1)));
        assert_eq!(view.target(Point::new(-1.0, LIST.y)), None);
        assert_eq!(view.target(Point::new(LABEL_X, LIST.y + 16.0)), None, "a heading");
    }
}

/// The values stand beside the rows on a page; in a window they take the rows'
/// place while one is chosen.
#[test]
fn values_are_pressed_where_they_are_shown() {
    let mut view = page(false);
    let about = About::new(&view);
    assert!(about.values.len() >= 5 && about.counter.is_some());
    for &(n, rect) in &about.values {
        assert!(rect.bottom() <= 900.0);
        assert_eq!(view.target(rect.center()), Some(Target::Value(n)));
    }
    view.window = true;
    assert!(matches!(view.target(Point::new(LABEL_X, 260.0)), Some(Target::Row(_))));
    view.values.marked = Some(13);
    let about = About::new(&view);
    assert!(about.values.iter().any(|(n, _)| *n == 13), "the marked one is in sight");
    let (n, rect) = about.values[0];
    assert_eq!(view.target(rect.center()), Some(Target::Value(n)));
    // Nothing of the rows underneath takes a click.
    for y in 150..910 {
        assert!(matches!(view.target(Point::new(LABEL_X, y as f32)), None | Some(Target::Value(_))));
    }
    // A question takes every click until it is answered.
    view.dialog = Some(dialog());
    let question = Question::new(&view).unwrap();
    assert_eq!(view.target(rect.center()), None);
    assert_eq!(view.target(close(&view).center()), None);
    for (i, action) in question.actions.iter().enumerate() {
        assert!(action.all.x > question.rect.x && action.all.right() < question.rect.right());
        assert_eq!(view.target(action.ring.center()), Some(Target::Button(i)));
    }
}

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

#[test]
fn long_values_leave_room_for_the_label_and_its_tag() {
    let mut setting = Setting {
        label: "Distância das texturas de materiais".into(),
        control: Control::Stepper { value: "1920×1080".into(), index: 3, count: 10 },
        tag: Some(Tag { text: "PRÓXIMA ABERTURA".into(), warn: true }),
        ..Setting::default()
    };
    assert_eq!(label(&setting, 100.0).text, setting.label);
    setting.label = setting.label.repeat(4);
    let shortened = label(&setting, 100.0);
    assert!(shortened.text.ends_with('…'));
    let tag = shortened.tag.unwrap();
    assert!(LABEL_X + measure(&shortened.text, LABEL) <= tag.x - 15.0);
    let value = control_rect(&setting, 100.0).x - 16.0 - step_width(3, 10) - 16.0 - measure("1920×1080", LABEL);
    assert!(tag.right() <= value - 15.0);
    // A drag does not move the track it holds.
    let mut view = page(true);
    let track = control(&view, 3);
    if let Row::Setting(s) = &mut view.rows[3] {
        s.control = Control::Slider { value: "400 nits".into(), fraction: 0.0 };
    }
    assert_eq!(control(&view, 3), track);
}

/// What to do about a choice that does not work, and what just happened, come
/// after the description; the values give way to them, never below five.
#[test]
fn a_notice_and_a_status_are_whole_beside_the_values() {
    let mut view = page(false);
    let notice = "O DLSS não foi carregado quando o jogo abriu. Nas RTX 20 e 30, ligue o desbloqueio no launcher e \
                  abra o jogo de novo. Para usar agora, escolha o FSR.";
    view.info.notice = Some(notice.into());
    view.status = Some(Status { text: "Não foi possível salvar.".into(), problem: true });
    let about = About::new(&view);
    let of = |tone: Tone| {
        let lines: Vec<&str> = about.lines.iter().filter(|l| l.2 == tone).map(|l| l.0.as_str()).collect();
        lines.join(" ")
    };
    assert_eq!(of(Tone::Note), notice);
    assert_eq!(of(Tone::Problem), "Não foi possível salvar.");
    assert_eq!(of(Tone::Dim), "Vale: agora Padrão: FSR");
    assert!(about.values.len() >= 5);
    assert!(about.lines.windows(2).all(|w| w[0].1 < w[1].1));
}

#[test]
fn partial_rows_only_receive_hits_inside_the_clip() {
    let mut view = page(true);
    let switch = control(&view, 2).center();
    view.scroll = switch.y - LIST.y;
    assert_eq!(view.target(Point::new(switch.x, LIST.y - 1.0)), None);
    assert_eq!(view.target(Point::new(switch.x, LIST.y + 1.0)), Some(Target::Switch(2)));
    view.scroll = 0.0;
    let bottom = control(&view, 12).center();
    view.scroll = bottom.y - LIST.bottom() + 1.0;
    let seen = view.scroll.max(0.0);
    let at = bottom.y - seen;
    assert_eq!(view.target(Point::new(bottom.x, at.min(LIST.bottom() - 1.0))), Some(Target::Switch(12)));
}

#[test]
fn drag_continues_outside_the_control_and_clamps_at_either_end() {
    let mut view = page(true);
    let x = control(&view, 3).center().x;
    let before = Point::new(-100.0, -100.0);
    let after = Point::new(2100.0, 1200.0);
    view.scroll = view.scroll_most();
    assert_eq!(view.slider_fraction(3, before), 0.0);
    assert_eq!(view.slider_fraction(3, Point::new(x, after.y)), 0.5);
    assert_eq!(view.slider_fraction(3, after), 1.0);
    assert_eq!(view.scroll_at(before), 0.0);
    assert_eq!(view.scroll_at(after), view.scroll);
    view.scroll *= 0.4;
    let thumb = List::new(&view).thumb().unwrap();
    assert!((view.scroll_at(thumb.center()) - view.scroll).abs() < 0.01);
    assert!(matches!(view.target(Point::new(TRACK.x + 0.5, thumb.y)), Some(Target::Scrollbar(_))));
}

#[test]
fn navigation_keeps_each_row_and_its_heading_visible() {
    let mut view = page(true);
    let most = view.scroll_most();
    assert!(most > 0.0);
    for start in [0.0, most * 0.5, most] {
        for i in 0..view.rows.len() {
            view.scroll = start;
            view.scroll = view.scroll_to(i);
            let list = List::new(&view);
            let (_, rect, _) = list.visible_rows().find(|(n, _, _)| *n == i).unwrap();
            assert!(rect.y >= LIST.y - 0.01 && rect.bottom() <= LIST.bottom() + 0.01);
            if i > 0 && matches!(view.rows[i - 1], Row::Heading { .. }) {
                let (_, heading, _) = list.visible_rows().find(|(n, _, _)| *n == i - 1).unwrap();
                assert!(heading.y >= LIST.y - 0.01);
            }
            assert_eq!(view.scroll_to(i), view.scroll);
        }
    }
    assert_eq!(view.scroll_to(1), 0.0);
    view.scroll = 0.0;
    assert_eq!(view.scroll_to(view.rows.len() - 1), most);
}

#[test]
fn an_empty_page_has_no_scroll_or_row_targets() {
    for window in [false, true] {
        let view = SettingsView { window, scroll: 100.0, ..SettingsView::default() };
        assert_eq!(view.scroll_most(), 0.0);
        assert_eq!(view.scroll_at(TRACK.center()), 0.0);
        assert_eq!(view.scroll_to(0), 0.0);
        assert_eq!(view.slider_fraction(0, LIST.center()), 0.0);
        for at in [LIST.center(), TRACK.center(), Point::new(LEFT, 90.0), Point::new(900.0, 1043.0)] {
            assert_eq!(view.target(at), None);
        }
        let picture = view.draw(0.5, size(window));
        assert_eq!((picture.width, picture.height), (size(window).width as u32 / 2, 540));
    }
}

/// The menu hides what is behind it: every pixel is opaque, whatever is on it.
#[test]
fn the_picture_is_opaque_and_covers_its_area() {
    for (window, scale, area) in [
        (true, 1.4, size(true)), (false, 1.0, size(false)), (false, 4.0 / 3.0, Size::new(2580.0, 1080.0)),
    ] {
        let mut view = page(window);
        view.dialog = Some(dialog());
        let p = view.draw(scale, area);
        assert_eq!(p.width, (area.width * scale).round() as u32);
        assert_eq!(p.corner, 0);
        assert!(p.alpha.iter().all(|&a| a == 255));
        assert!(p.pixels.contains(&[255; 3]));
    }
    assert_eq!(fit("SOMBRAS", BODY, 1000.0), "SOMBRAS");
}

/// Writes the menu as pictures into the folder `ROCKSTCHE_MENU_PREVIEW`, to look
/// at it off the game.
#[test]
#[ignore]
fn write_preview() {
    let Some(folder) = std::env::var_os("ROCKSTCHE_MENU_PREVIEW").map(std::path::PathBuf::from) else { return };
    let mut window = page(true);
    if let Row::Setting(s) = &mut window.rows[1] {
        s.tag = Some(Tag { text: "PRÓXIMA ABERTURA".into(), warn: true });
    }
    if let Row::Setting(s) = &mut window.rows[6] {
        s.tag = Some(Tag { text: "MUDA JÁ".into(), warn: false });
    }
    window.rows.truncate(12);
    window.status = Some(Status { text: "Upscaler: FSR".into(), problem: false });
    let mut choosing = window.clone();
    choosing.values.marked = Some(3);
    let mut asking = window.clone();
    asking.dialog = Some(dialog());
    let mut long = page(true);
    long.selected = 24;
    long.scroll = long.scroll_most() * 0.6;
    let mut full = page(false);
    full.rows[1] = window.rows[1].clone();
    let wide = SettingsView { values: Values { marked: Some(5), ..full.values.clone() }, ..full.clone() };
    for (name, view, scale, area) in [
        ("janela", &window, 1.4, size(true)), ("janela-valores", &choosing, 1.4, size(true)),
        ("janela-pergunta", &asking, 1.4, size(true)), ("janela-rolada", &long, 1.4, size(true)),
        ("pagina", &full, 1.0, size(false)), ("pagina-3440", &wide, 4.0 / 3.0, Size::new(2580.0, 1080.0)),
    ] {
        let p = view.draw(scale, area);
        let mut out = format!("P6\n{} {}\n255\n", p.width, p.height).into_bytes();
        out.extend(p.pixels.iter().flatten());
        std::fs::write(folder.join(format!("{name}.ppm")), out).unwrap();
    }
}
