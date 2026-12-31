//! A combobox whose every part is the app's own element keeps its behaviour.

mod common;

use common::{Settled, looks, mount_with, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{Align, BorderColors, Color, Element, Interactive, Styled, column, row, text};
use mara_widgets::{ComboboxState, combobox, use_theme};
use std::cell::Cell;

thread_local! {
    static STATE: Cell<Option<ComboboxState>> = const { Cell::new(None) };
}

const WINE: u32 = 0xa61e4d;

fn own(value: Signal<String>) -> mara_widgets::Combobox {
    let theme = use_theme();
    let ink = move || theme.with(|t| t.colors.text);
    combobox(value, ["Berlin", "Bern", "Lisbon", "Oslo"])
        .frame_view(move |field| {
            STATE.set(Some(field));
            row()
                .align(Align::Center)
                .height(34.0)
                .padding_x(4.0)
                .color_rx(ink)
                .border_bottom_rx(move || {
                    let color = if field.focused() {
                        Color::hex(WINE)
                    } else {
                        ink()
                    };
                    (if field.focused() { 3.0 } else { 1.0 }, color)
                })
        })
        .placeholder("Where to?")
        .width(220.0)
        .button_view(move |field| {
            column()
                .padding((2.0, 8.0))
                .bg_rx(move || {
                    if field.open() {
                        Color::hex(WINE)
                    } else {
                        Color::TRANSPARENT
                    }
                })
                .border_width(1.0)
                .border_color_rx(move || BorderColors([ink(); 4]))
                .color_rx(move || if field.open() { Color::WHITE } else { ink() })
                .child(text("list").font_size(11.0))
        })
        .option_height(26.0)
        .option_view(move |option| {
            let marked = option.clone();
            row()
                .align(Align::Center)
                .padding_x(10.0)
                .bg_rx(move || {
                    if marked.highlighted() {
                        Color::hex(WINE)
                    } else {
                        Color::TRANSPARENT
                    }
                })
                .child(text(option.label.clone()))
        })
        .popup_view(|options| {
            column()
                .bg(Color::hex(0x212529))
                .color(Color::WHITE)
                .padding((6.0, 0.0))
                .child(options)
        })
        .popup_width(260.0)
        .empty_view(|| text("Nowhere like that").padding(8.0))
}

#[derive(Clone, Copy)]
struct Signals {
    value: Signal<String>,
    picked: Signal<Vec<usize>>,
}

fn screen(cx: Scope, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        value: cx.signal(String::new()),
        picked: cx.signal(Vec::new()),
    };
    let control = if replaced {
        own(s.value)
    } else {
        combobox(s.value, ["Berlin", "Bern", "Lisbon", "Oslo"])
            .placeholder("Where to?")
            .width(220.0)
    };
    let view = column()
        .align(Align::Start)
        .child(control.on_change(move |i| s.picked.update(|p| p.push(i))))
        .child(
            column()
                .padding_top(150.0)
                .focusable(true)
                .child(text("elsewhere")),
        );
    (s, view)
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    mount_with(TestApp::builder().size(320.0, 260.0), move |cx| {
        screen(cx, replaced)
    })
}

fn told(app: &TestApp) -> String {
    let mut out = Vec::new();
    for r in [Role::TextInput, Role::ListBox, Role::ListOption] {
        for id in app.find_all(role(r)) {
            let name = app.ui().aria_label(id).map(|s| s.to_string());
            out.push(format!("{r:?} {name:?} {}", value(app, id)));
        }
    }
    let focused = app.ui().focused().and_then(|id| app.ui().role(id));
    out.push(format!("focus {focused:?}"));
    out.push(format!(
        "button {}",
        app.find_all(role_name(Role::Button, "Show options")).len()
    ));
    out.join("; ")
}

#[test]
fn typing_keys_clicks_and_accessibility_are_those_of_the_themed_combobox() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = pair(replaced);
        let mut run = Vec::new();
        let step = |app: &TestApp, s: &Signals| {
            format!(
                "{} | {:?} {:?}",
                told(app),
                s.value.get_untracked(),
                s.picked.get_untracked()
            )
        };
        m.app.key("Tab");
        run.push(step(&m.app, &m.state));
        m.app.type_text("Be");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        for key in ["ArrowDown", "Enter", "ArrowDown", "Escape"] {
            m.app.key(key);
            settle(&mut m.app);
            run.push(step(&m.app, &m.state));
        }
        m.app.click(role_name(Role::Button, "Show options"));
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        m.app.click("Oslo");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        m.app.key("Ctrl+A");
        m.app.type_text("zz");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        m.app.key("Tab");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        runs.push(run);
    }
    for (i, (a, b)) in runs[0].iter().zip(&runs[1]).enumerate() {
        assert_eq!(a, b, "step {i}");
    }
    assert!(runs[0][3].ends_with("\"Bern\" [1]"), "{}", runs[0][3]);
}

#[test]
fn the_parts_read_open_and_focus() {
    let mut m = pair(true);
    let s = STATE.get().expect("the field was built");
    assert!(!s.open() && !s.focused());
    sheet(&mut m.app, "combobox_own_placeholder");
    m.app.click(role(Role::TextInput));
    assert!(s.focused() && !s.open());
    m.app.click(role_name(Role::Button, "Show options"));
    assert!(s.open() && s.focused(), "the focus stays in the text");
    m.app.type_text("zz");
    settle(&mut m.app);
    assert!(m.app.find("Nowhere like that").is_some());
    m.app.key("Escape");
    assert!(!s.open());
    // Something else takes the keyboard.
    m.app.click("elsewhere");
    assert!(!s.focused());
    m.app.assert_idle_after_settling();
}

#[test]
fn a_combobox_of_the_apps_own_parts() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(300.0, 220.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| screen(cx, true),
        );
        m.theme.set(theme);
        m.app.render();
        m.app.key("Tab");
        m.app.type_text("B");
        m.app.key("ArrowDown");
        settle(&mut m.app);
        sheet(&mut m.app, &format!("combobox_own_{name}"));
        m.app.snapshot(&format!("combobox_own_{name}"));
    }
}
