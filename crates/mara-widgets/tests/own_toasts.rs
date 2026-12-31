//! Messages of the app's own elements keep their behaviour.

mod common;

use common::{looks, mount_with, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{
    Align, Color, Element, Interactive, IntoElement, Prop, Styled, Transition, column, row, text,
    text_rx,
};
use mara_widgets::{Toasts, button, toast, toast_layer, toaster, use_theme};
use std::time::Duration;

const TEAL: u32 = 0x0b7285;

fn key_cap(label: &'static str) -> Element {
    column()
        .padding((2.0, 8.0))
        .border_width(1.0)
        .border_color(mara_ui::BorderColors([Color::WHITE; 4]))
        .focus_visible(|s| s.bg(Color::hex(0x000000)))
        .child(text(label).text_wrap(false))
}

/// A teal bar at the top of the window.
fn own(toasts: Toasts) -> Element {
    toast_layer(toasts)
        .toast_view(|state, action, close| {
            let held = state.clone();
            row()
                .align(Align::Center)
                .gap(10.0)
                .padding((6.0, 12.0))
                .bg_rx(move || {
                    if held.held() {
                        Color::hex(0x095c6b)
                    } else {
                        Color::hex(TEAL)
                    }
                })
                .color(Color::WHITE)
                .enter(|s| s.opacity(0.0).translate(0.0, -20.0))
                .exit(|s| s.opacity(0.0))
                .transition(Transition::new(
                    [Prop::Opacity, Prop::Transform],
                    Duration::from_millis(150),
                    mara_ui::Ease::OUT,
                ))
                .child(
                    column()
                        .grow(1.0)
                        .child(
                            text(if state.danger() {
                                "Problem"
                            } else if state.success() {
                                "Done"
                            } else {
                                "Note"
                            })
                            .font_size(10.0),
                        )
                        .child(text(state.title()))
                        .child(state.description().map(|d| text(d).font_size(12.0))),
                )
                .child(action)
                .child(close)
        })
        .action_view(|state| {
            let label = state.action_label().unwrap_or_default();
            column()
                .padding((2.0, 8.0))
                .bg(Color::WHITE)
                .color(Color::hex(TEAL))
                .child(text_rx(move || label.clone()))
        })
        .close_view(|_| key_cap("Close"))
        .place_view(|messages| {
            column()
                .width(mara_ui::pct(100.0))
                .height(mara_ui::pct(100.0))
                .align(Align::Center)
                .child(messages.width(320.0).gap(2.0).reverse(true))
        })
        .into_element()
}

#[derive(Clone, Copy)]
struct Signals {
    toasts: Toasts,
    undone: Signal<u32>,
}

fn screen(cx: Scope, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        toasts: Toasts::new(cx),
        undone: cx.signal(0),
    };
    let theme = use_theme();
    let layer = if replaced {
        own(s.toasts)
    } else {
        toaster(s.toasts)
    };
    let view = column()
        .width(100.0)
        .color_rx(move || theme.with(|t| t.colors.text))
        .padding_top(150.0)
        .child(button("Save").on_click(move || {
            s.toasts.show(toast("Saved").success());
        }))
        .child(button("Archive").on_click(move || {
            s.toasts.show(
                toast("Archived")
                    .description("The project is out of the way.")
                    .action("Undo", move || s.undone.update(|n| *n += 1)),
            );
        }))
        .child(layer);
    (s, view)
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    mount_with(TestApp::builder().size(520.0, 360.0), move |cx| {
        screen(cx, replaced)
    })
}

fn count(app: &TestApp) -> usize {
    app.find_all(role(Role::Status)).len()
}

/// Name and value of every message, and how many buttons there are. A themed
/// button is named by its text, a replaced one also says so, so the buttons
/// are told apart by clicking them by name.
fn told(app: &TestApp) -> (Vec<(Option<String>, String)>, usize) {
    let messages = app
        .find_all(role(Role::Status))
        .into_iter()
        .map(|id| {
            let name = app.ui().aria_label(id).map(|s| s.to_string());
            (name, value(app, id))
        })
        .collect();
    (messages, app.find_all(role(Role::Button)).len())
}

#[test]
fn time_keys_clicks_and_accessibility_are_those_of_the_themed_messages() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = pair(replaced);
        let mut run = Vec::new();
        m.app.click("Archive");
        m.app.advance(400);
        let said = told(&m.app);
        run.push(format!("{said:?}"));
        // The action is reached by keys, runs and dismisses.
        let undo = role_name(Role::Button, "Undo");
        m.app.click(undo);
        m.app.advance(400);
        run.push(format!(
            "{} {}",
            m.state.undone.get_untracked(),
            count(&m.app)
        ));
        // Held under the pointer, gone after its time without it.
        m.app.click("Save");
        m.app.advance(400);
        let at = m.app.find(role(Role::Status)).expect("message");
        let at = m.app.ui().bounds(at).expect("laid out").center();
        m.app.move_to(at.x, at.y);
        m.app.advance(20_000);
        m.app.advance(400);
        run.push(format!("held {}", count(&m.app)));
        m.app.move_to(1.0, 350.0);
        m.app.advance(4000);
        run.push(format!("not yet {}", count(&m.app)));
        m.app.advance(1500);
        m.app.advance(400);
        run.push(format!("gone {}", count(&m.app)));
        m.app.assert_idle();
        m.app.click("Save");
        m.app.advance(400);
        m.app.click(role_name(Role::Button, "Dismiss"));
        m.app.advance(400);
        run.push(format!("dismissed {}", count(&m.app)));
        runs.push(run);
    }
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[0][1..3], ["1 0", "held 1"]);
    assert_eq!(runs[0][4..], ["gone 0", "dismissed 0"]);
}

#[test]
fn the_app_places_the_messages_and_moves_them_in_and_out() {
    let mut m = pair(true);
    m.app.click("Save");
    m.app.click("Archive");
    let first = |app: &TestApp, name: &str| {
        let id = app.find(role_name(Role::Status, name)).expect("message");
        app.ui().bounds(id).expect("laid out")
    };
    m.app.advance(400);
    let (saved, archived) = (first(&m.app, "Saved"), first(&m.app, "Archived"));
    assert_eq!((saved.width, saved.x), (320.0, 100.0), "centered");
    assert_eq!(archived.y, 0.0, "the newest at the top");
    assert!(saved.y > archived.bottom());
    // The first Dismiss belongs to the message at the bottom.
    let close = m.app.find_all(role_name(Role::Button, "Dismiss"));
    let at = m.app.ui().bounds(close[0]).expect("laid out").center();
    m.app.click_at(at.x, at.y);
    assert_eq!(count(&m.app), 2, "one is on its way out");
    m.app.advance(400);
    assert_eq!(count(&m.app), 1);
}

#[test]
fn messages_of_the_apps_own_parts() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(380.0, 260.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| screen(cx, true),
        );
        m.theme.set(theme);
        m.app.render();
        m.state
            .toasts
            .show(toast("Upload failed").danger().persistent());
        m.state.toasts.show(
            toast("Archived")
                .description("The project is out of the way.")
                .action("Undo", || ())
                .persistent(),
        );
        m.app.advance(600);
        sheet(&mut m.app, &format!("toasts_own_{name}"));
        m.app.snapshot(&format!("toasts_own_{name}"));
    }
}
