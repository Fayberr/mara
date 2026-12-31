//! Toasts.

mod common;

use common::*;
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{Interactive, Styled, column};
use mara_widgets::{Toasts, button, text_input, toast, toaster};

#[derive(Clone, Copy)]
struct State {
    toasts: Toasts,
    undone: Signal<u32>,
    text: Signal<String>,
}

fn screen() -> Mounted<State> {
    mount_with(TestApp::builder().size(640.0, 480.0), |cx| {
        let s = State {
            toasts: Toasts::new(cx),
            undone: cx.signal(0),
            text: cx.signal(String::new()),
        };
        let view = column()
            .width(200.0)
            .gap(8.0)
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
            .child(text_input(s.text))
            .child(toaster(s.toasts));
        (s, view)
    })
}

fn shown(app: &TestApp) -> usize {
    app.find_all(role(Role::Status)).len()
}

#[test]
fn a_toast_appears_bottom_right_and_leaves_by_itself() {
    let mut m = screen();
    m.app.click("Save");
    m.app.advance(400);
    assert_eq!(shown(&m.app), 1);
    let card = m.app.find(role(Role::Status)).expect("card");
    let b = m.app.ui().bounds(card).expect("laid out");
    assert!(
        (b.right() - 624.0).abs() < 1.0 && (b.bottom() - 464.0).abs() < 1.0,
        "{b:?}"
    );
    m.app.advance(4000);
    assert_eq!(shown(&m.app), 1, "not yet");
    m.app.advance(1500);
    m.app.advance(400);
    assert_eq!(shown(&m.app), 0);
    m.app.assert_idle();
}

#[test]
fn hovering_holds_the_clock_and_the_rest_of_the_app_stays_usable() {
    let mut m = screen();
    m.app.click("Archive");
    m.app.advance(400);
    let card = m.app.find(role(Role::Status)).expect("card");
    assert_eq!(value(&m.app, card), "The project is out of the way.");
    let at = m.app.ui().bounds(card).expect("laid out").center();
    m.app.move_to(at.x, at.y);
    m.app.advance(20_000);
    m.app.advance(400);
    assert_eq!(shown(&m.app), 1, "still under the pointer");
    m.app.move_to(10.0, 470.0);
    m.app.advance(7000);
    assert_eq!(shown(&m.app), 1, "the time under the pointer did not count");
    m.app.advance(1500);
    m.app.advance(400);
    assert_eq!(shown(&m.app), 0);

    // The layer covers the window without taking its events.
    m.app.click("Save");
    m.app.advance(400);
    m.app.click("Save");
    m.app.advance(400);
    assert_eq!(shown(&m.app), 2, "the button under the layer still works");
}

#[test]
fn the_action_runs_once_and_dismisses() {
    let mut m = screen();
    let s = m.state;
    m.app.click("Archive");
    m.app.advance(400);
    m.app.click(role_name(Role::Button, "Undo"));
    m.app.advance(400);
    assert_eq!(s.undone.get_untracked(), 1);
    assert_eq!(shown(&m.app), 0);
    settle(&mut m.app);
    m.app.assert_idle();
}

#[test]
fn toasts_stack_newest_at_the_bottom_and_only_so_many() {
    let mut m = screen();
    for i in 0..6 {
        s_show(&mut m, i);
    }
    m.app.advance(600);
    assert_eq!(shown(&m.app), 4);
    let top = |name: &str| {
        let id = m.app.find(name).expect(name);
        m.app.ui().bounds(id).expect("laid out").y
    };
    assert!(m.app.find("Message 1").is_none(), "the oldest made room");
    assert!(top("Message 5") > top("Message 2"));
    let dismiss = m.app.find_all(role_name(Role::Button, "Dismiss"))[0];
    let at = m.app.ui().bounds(dismiss).expect("laid out").center();
    m.app.click_at(at.x, at.y);
    m.app.advance(600);
    assert_eq!(shown(&m.app), 3);
}

fn s_show(m: &mut Mounted<State>, i: u32) {
    m.state.toasts.show(toast(format!("Message {i}")));
    m.app.advance(1);
}

#[test]
fn a_leaving_toast_does_not_move_the_focus() {
    let mut m = screen();
    // Focus was on the button when the layer opened, then left it.
    m.app.key("Tab");
    m.app.key("Enter");
    m.app.advance(400);
    assert_eq!(shown(&m.app), 1);
    m.app.click_at(500.0, 100.0);
    assert!(m.app.ui().focused().is_none());
    m.app.advance(6000);
    m.app.advance(400);
    assert_eq!(shown(&m.app), 0);
    assert!(
        m.app.ui().focused().is_none(),
        "focus stays where it was left"
    );
}

#[test]
fn rtl_toast_is_at_the_reading_end_and_its_action_receives_pointer_events() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(640.0, 480.0), move |cx| {
            let toasts = Toasts::new(cx);
            let clicked = cx.signal(false);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            let area = column()
                .direction(dir)
                .child(button("Archive").on_click(move || {
                    toasts.show(toast("Archived").action("Undo", move || clicked.set(true)));
                }))
                .child(toaster(toasts));
            (clicked, column().child(area))
        });
        m.app.click("Archive");
        m.app.advance(400);
        let id = m
            .app
            .find(role_name(Role::Status, "Archived"))
            .expect("toast");
        let bounds = m.app.ui().bounds(id).expect("toast bounds");
        assert!(if rtl {
            (bounds.x - 16.0).abs() < 1.0
        } else {
            (bounds.right() - 624.0).abs() < 1.0
        });
        m.app.click("Undo");
        assert!(m.state.get());
        m.app.advance(400);
        assert_eq!(shown(&m.app), 0);
    }
}
