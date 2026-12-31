//! Buttons with the app's own content or look keep their behaviour.

mod common;

use common::{Settled, looks, mount_with, mouse, settle, sheet};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role_name};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{Align, BorderColors, Color, Element, Interactive, Styled, column, row, text};
use mara_widgets::{ButtonState, badge, button, custom_button, icons, use_theme};
use std::cell::RefCell;

thread_local! {
    static SEEN: RefCell<Vec<ButtonState>> = const { RefCell::new(Vec::new()) };
}

const ROSE: u32 = 0x9c36b5;

fn tag(state: ButtonState) -> Element {
    SEEN.with_borrow_mut(|s| s.push(state.clone()));
    let theme = use_theme();
    let name = state.label();
    let (fill, edge, ink, busy) = (state.clone(), state.clone(), state.clone(), state.clone());
    row()
        .height(34.0)
        .padding_x(14.0)
        .gap(8.0)
        .align(Align::Center)
        .bg_rx(move || {
            if fill.pressed() {
                Color::hex(0x5f3dc4)
            } else if fill.hovered() {
                Color::hex(ROSE)
            } else {
                Color::TRANSPARENT
            }
        })
        .color_rx(move || {
            let (lit, off) = (ink.hovered() || ink.pressed(), ink.disabled());
            theme.with(|t| {
                if off {
                    t.colors.text_muted
                } else if lit {
                    Color::WHITE
                } else {
                    t.colors.text
                }
            })
        })
        .border_width(2.0)
        .border_color_rx(move || {
            let color = if edge.focused() {
                Color::hex(0xd9480f)
            } else {
                theme.with(|t| t.colors.text)
            };
            BorderColors([color; 4])
        })
        .child(text(name).text_wrap(false))
        .child(
            column()
                .size(8.0)
                .rounded_full()
                .visible_rx(move || busy.loading())
                .bg(Color::hex(0xd9480f)),
        )
}

#[derive(Clone, Copy)]
struct Signals {
    clicks: Signal<u32>,
    busy: Signal<bool>,
    off: Signal<bool>,
}

fn screen(cx: Scope, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        clicks: cx.signal(0),
        busy: cx.signal(false),
        off: cx.signal(false),
    };
    let make = move |name: &'static str| {
        if replaced {
            custom_button(name, tag)
        } else {
            button(name)
        }
    };
    let view = row()
        .gap(8.0)
        .disabled_rx(move || s.off.get())
        .child(
            make("Save")
                .loading(s.busy)
                .on_click(move || s.clicks.update(|n| *n += 1)),
        )
        .child(
            make("Never")
                .disabled(true)
                .on_click(move || s.clicks.update(|n| *n += 100)),
        );
    (s, view)
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    SEEN.with_borrow_mut(Vec::clear);
    mount_with(TestApp::builder().size(300.0, 100.0), move |cx| {
        screen(cx, replaced)
    })
}

#[test]
fn clicks_keys_loading_and_disabled_are_those_of_the_themed_button() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = pair(replaced);
        let mut run = Vec::new();
        let save = role_name(Role::Button, "Save");
        let step = |app: &TestApp, s: &Signals| {
            let id = app.find(role_name(Role::Button, "Save")).expect("button");
            let focus = app.ui().focused() == Some(id);
            (s.clicks.get_untracked(), app.ui().is_disabled(id), focus)
        };
        m.app.click(save.clone());
        run.push(step(&m.app, &m.state));
        m.app.key("Enter");
        m.app.key("Space");
        run.push(step(&m.app, &m.state));
        m.app.click(role_name(Role::Button, "Never"));
        run.push(step(&m.app, &m.state));
        m.app.key("Tab");
        run.push(step(&m.app, &m.state));
        m.state.busy.set(true);
        m.app.render();
        m.app.click(save.clone());
        m.app.key("Enter");
        run.push(step(&m.app, &m.state));
        m.state.busy.set(false);
        m.app.render();
        m.app.click(save.clone());
        run.push(step(&m.app, &m.state));
        runs.push(run);
    }
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[0].last().map(|r| r.0), Some(4));
}

#[test]
fn the_look_reads_every_state() {
    let mut m = pair(true);
    let seen = SEEN.with_borrow(Clone::clone);
    let (save, never) = (&seen[0], &seen[1]);
    assert!(never.disabled() && !save.disabled());
    let id = m.app.find(role_name(Role::Button, "Save")).expect("button");
    let at = m.app.ui().bounds(id).expect("laid out").center();
    m.app.move_to(at.x, at.y);
    assert!(save.hovered() && !save.pressed());
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        at.x,
        at.y,
    );
    m.app.render();
    assert!(save.pressed());
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        at.x,
        at.y,
    );
    m.app.render();
    assert!(!save.pressed() && !save.focused());
    m.app.key("Enter");
    assert!(save.focused());
    m.state.busy.set(true);
    m.app.render();
    settle(&mut m.app);
    assert!(
        save.loading() && !save.disabled(),
        "loading is not disabled"
    );
    m.state.busy.set(false);
    m.state.off.set(true);
    settle(&mut m.app);
    assert!(save.disabled(), "from an ancestor");
    m.app.move_to(1.0, 1.0);
    m.app.assert_idle_after_settling();
}

fn gallery(cx: Scope) -> ((), Element) {
    let busy = cx.signal(true);
    let theme = use_theme();
    let view = column()
        .gap(12.0)
        .align(Align::Start)
        .color_rx(move || theme.with(|t| t.colors.text))
        .child(
            row()
                .gap(8.0)
                .child(custom_button("Plain", tag))
                .child(custom_button("Hovered", tag))
                .child(custom_button("Off", tag).disabled(true))
                .child(custom_button("Busy", tag).loading(busy)),
        )
        .child(
            row()
                .gap(8.0)
                .child(button("Inbox").icon(icons::FOLDER).suffix(badge("12")))
                .child(
                    button("Ada")
                        .primary()
                        .prefix(column().size(14.0).rounded_full().bg(Color::WHITE)),
                ),
        );
    ((), view)
}

#[test]
fn buttons_of_the_apps_own() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(380.0, 130.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            gallery,
        );
        m.theme.set(theme);
        m.app.render();
        m.app.key("Tab");
        m.app.hover(role_name(Role::Button, "Hovered"));
        settle(&mut m.app);
        sheet(&mut m.app, &format!("button_own_{name}"));
        m.app.snapshot(&format!("button_own_{name}"));
    }
}
