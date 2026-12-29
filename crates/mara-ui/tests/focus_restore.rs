//! An element built again keeps the keyboard focus it had.

mod common;

use common::Harness;
use mara_reactive::{Scope, Signal};
use mara_ui::prelude::*;
use mara_ui::{Key, Modifiers};
use std::cell::Cell;
use std::rc::Rc;

fn focused(ui: &Harness) -> Option<SharedStr> {
    ui.ui.focused().and_then(|id| ui.ui.test_id(id))
}

fn press(ui: &mut Harness, key: Key) {
    ui.key(key, Modifiers::NONE);
    ui.frame();
}

/// A button that is built again by its own click.
fn counter(clicks: Signal<u32>, test_id: &'static str) -> Element {
    dynamic(move |_| {
        row()
            .size(40.0)
            .focusable(true)
            .test_id(test_id)
            .on_click(move || clicks.update(|n| *n += 1))
            .child(text(clicks.get().to_string()))
    })
}

#[test]
fn a_button_rebuilt_by_its_own_click_keeps_the_keyboard() {
    let count = Rc::new(Cell::new(None));
    let out = count.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let clicks = cx.signal(0);
        out.set(Some(clicks));
        column().child(counter(clicks, "like"))
    });
    press(&mut ui, Key::Tab);
    assert_eq!(focused(&ui).as_deref(), Some("like"));
    let first = ui.ui.focused();
    press(&mut ui, Key::Enter);
    assert_ne!(ui.ui.focused(), first, "the button was not rebuilt");
    assert_eq!(focused(&ui).as_deref(), Some("like"));
    // Without a frame in between, the next key still finds it.
    ui.key(Key::Enter, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(count.get().map(|s| s.get_untracked()), Some(3));
}

#[test]
fn a_focus_key_counts_before_the_test_id() {
    let version = Rc::new(Cell::new(None));
    let out = version.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let n = cx.signal(0);
        out.set(Some(n));
        column().child(dynamic(move |_| {
            let v = n.get();
            row()
                .size(40.0)
                .focusable(true)
                .focus_key("send")
                .test_id(format!("send-{v}"))
        }))
    });
    press(&mut ui, Key::Tab);
    version.get().expect("built").set(1);
    ui.frame();
    assert_eq!(focused(&ui).as_deref(), Some("send-1"));
}

#[test]
fn a_guess_is_never_taken_for_the_same_element() {
    let version = Rc::new(Cell::new(None));
    let out = version.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let n = cx.signal(0);
        out.set(Some(n));
        column()
            // A namesake that is not part of what is rebuilt.
            .child(row().size(40.0).focusable(true).test_id("other"))
            .child(dynamic(move |_| {
                let v = n.get();
                let button = |id: &'static str| row().size(40.0).focusable(true).test_id(id);
                match v {
                    0 => column().child(button("only")),
                    // Two of them: either could be the one.
                    1 => column().child(button("only")).child(button("only")),
                    _ => column().child(button("other")),
                }
            }))
    });
    let n = version.get().expect("built");
    press(&mut ui, Key::Tab);
    press(&mut ui, Key::Tab);
    assert_eq!(focused(&ui).as_deref(), Some("only"));
    n.set(1);
    ui.frame();
    assert_eq!(focused(&ui), None);
}

#[test]
fn what_is_hidden_does_not_hand_its_focus_to_a_namesake_elsewhere() {
    let shown = Rc::new(Cell::new(None));
    let out = shown.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let open = cx.signal(true);
        out.set(Some(open));
        column()
            .child(row().size(40.0).focusable(true).test_id("close"))
            .child(column().child(show(open, |_| {
                row().size(40.0).focusable(true).test_id("close")
            })))
    });
    press(&mut ui, Key::Tab);
    press(&mut ui, Key::Tab);
    shown.get().expect("built").set(false);
    ui.frame();
    assert_eq!(focused(&ui), None);
}

#[test]
fn an_element_that_leaves_with_an_animation_hands_over_at_once() {
    let version = Rc::new(Cell::new(None));
    let out = version.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let n = cx.signal(0);
        out.set(Some(n));
        column().child(dynamic(move |_| {
            n.get();
            row()
                .size(40.0)
                .focusable(true)
                .test_id("fading")
                .exit(|s| s.opacity(0.0))
                .transition(Transition::new([Prop::Opacity], ms(200), Ease::LINEAR))
        }))
    });
    press(&mut ui, Key::Tab);
    let first = ui.ui.focused();
    version.get().expect("built").set(1);
    ui.frame();
    assert_ne!(ui.ui.focused(), first);
    assert_eq!(focused(&ui).as_deref(), Some("fading"));
    ui.advance(400);
    ui.frame();
    assert_eq!(focused(&ui).as_deref(), Some("fading"));
}

#[test]
fn a_row_of_a_list_rebuilt_under_the_keyboard_keeps_it() {
    let version = Rc::new(Cell::new(None));
    let out = version.clone();
    let mut ui = Harness::new(move |cx: Scope| {
        let n = cx.signal(0);
        out.set(Some(n));
        let items = cx.signal((0..50).collect::<Vec<u32>>());
        virtual_list(
            items,
            40.0,
            |i| *i,
            move |_, item| {
                dynamic(move |_| {
                    let i = item.get();
                    n.get();
                    row()
                        .height(40.0)
                        .focusable(true)
                        .test_id(format!("row-{i}"))
                })
            },
        )
        .height(200.0)
    });
    press(&mut ui, Key::Tab);
    press(&mut ui, Key::Tab);
    assert_eq!(focused(&ui).as_deref(), Some("row-1"));
    version.get().expect("built").set(1);
    ui.frame();
    assert_eq!(focused(&ui).as_deref(), Some("row-1"));
}
