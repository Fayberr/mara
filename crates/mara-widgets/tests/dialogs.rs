//! Dialogs and confirmations.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{Element, Interactive, Styled, column};
use mara_widgets::{button, confirm, dialog, menu, menu_item, text_input};

#[derive(Clone, Copy)]
struct State {
    open: Signal<bool>,
    deleted: Signal<u32>,
}

fn delete_screen(cx: Scope) -> (State, Element) {
    let s = State {
        open: cx.signal(false),
        deleted: cx.signal(0),
    };
    let view = column()
        .width(200.0)
        .gap(8.0)
        .child(button("Delete project").on_click(move || s.open.set(true)))
        .child(button("Behind").on_click(move || s.deleted.set(99)))
        .child(
            confirm(s.open, "Delete project?")
                .description("All files in it are removed. This cannot be undone.")
                .confirm_label("Delete")
                .destructive()
                .on_confirm(move || s.deleted.update(|n| *n += 1)),
        );
    (s, view)
}

fn screen() -> Mounted<State> {
    mount_with(TestApp::builder().size(560.0, 420.0), delete_screen)
}

fn focused_name(app: &TestApp) -> String {
    let id = app.ui().focused().expect("focus");
    app.ui().text_content(id)
}

fn dialogs(app: &TestApp) -> usize {
    app.find_all(role(Role::AlertDialog)).len()
}

#[test]
fn a_confirmation_traps_focus_starting_on_cancel_and_gives_it_back() {
    let mut m = screen();
    let s = m.state;
    m.app.key("Tab");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(dialogs(&m.app), 1);
    let node = m.app.find(role(Role::AlertDialog)).expect("dialog");
    assert_eq!(
        m.app.ui().aria_label(node).as_deref(),
        Some("Delete project?")
    );
    assert!(value(&m.app, node).starts_with("All files"), "described");
    assert!(m.app.find(role(Role::Heading)).is_some());
    assert_eq!(focused_name(&m.app), "Cancel", "the harmless answer first");
    let mut seen = Vec::new();
    for _ in 0..3 {
        m.app.key("Tab");
        seen.push(focused_name(&m.app));
    }
    assert_eq!(seen, ["Delete", "Cancel", "Delete"], "Tab stays inside");
    // Centered.
    let b = m.app.ui().bounds(node).expect("laid out");
    assert!((b.center().x - 280.0).abs() < 1.0 && (b.center().y - 210.0).abs() < 1.0);

    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(dialogs(&m.app), 0);
    assert_eq!(s.deleted.get_untracked(), 0);
    assert_eq!(focused_name(&m.app), "Delete project", "focus is back");
    m.app.assert_idle();
}

#[test]
fn the_scrim_blocks_what_is_behind_and_does_not_answer() {
    let mut m = screen();
    let s = m.state;
    let dim = pixel(&m.app, 540.0, 400.0);
    m.app.click("Delete project");
    settle(&mut m.app);
    assert!(pixel(&m.app, 540.0, 400.0)[0] + 40 < dim[0], "dimmed");
    m.app.click_at(60.0, 70.0);
    settle(&mut m.app);
    assert_eq!(s.deleted.get_untracked(), 0, "nothing behind reacts");
    assert_eq!(dialogs(&m.app), 1, "a press outside is no answer");
    m.app.click(role_name(Role::Button, "Delete"));
    settle(&mut m.app);
    assert_eq!(s.deleted.get_untracked(), 1);
    assert_eq!(dialogs(&m.app), 0);
    assert_eq!(pixel(&m.app, 540.0, 400.0), dim);
    m.app.assert_idle();
}

#[test]
fn a_dialog_holds_content_and_closes_on_an_outside_press() {
    let mut m = mount_with(TestApp::builder().size(560.0, 420.0), |cx| {
        let open = cx.signal(true);
        let name = cx.signal(String::new());
        let view = column().child(
            dialog(open, "Rename project")
                .description("Pick a short name.")
                .body(move |_| text_input(name).autofocus())
                .actions(move |_| button("Done").primary().on_click(move || open.set(false))),
        );
        ((open, name), view)
    });
    let (open, name) = m.state;
    settle(&mut m.app);
    m.app.type_text("Atlas");
    assert_eq!(name.get_untracked(), "Atlas", "typing goes into the dialog");
    m.app.click_at(20.0, 400.0);
    settle(&mut m.app);
    assert!(!open.get_untracked());
    assert!(m.app.find("Rename project").is_none());
}

#[test]
fn a_narrow_window_narrows_the_dialog() {
    let mut m = mount_with(TestApp::builder().size(300.0, 300.0), |cx| {
        let open = cx.signal(true);
        let view = column().child(dialog(open, "A title").description("And a description."));
        (open, view)
    });
    settle(&mut m.app);
    let node = m.app.find(role(Role::Dialog)).expect("dialog");
    let b = m.app.ui().bounds(node).expect("laid out");
    assert!(b.x >= 0.0 && b.right() <= 300.0, "{b:?}");
}

#[test]
fn a_tall_dialog_stays_in_the_window_and_scrolls() {
    let mut m = mount_with(TestApp::builder().size(400.0, 260.0), |cx| {
        let open = cx.signal(true);
        let view = column().child(dialog(open, "Terms").body(|_| {
            (0..30).fold(column(), |c, i| {
                c.child(mara_ui::text(format!("Clause {i}")))
            })
        }));
        (open, view)
    });
    settle(&mut m.app);
    let node = m.app.find(role(Role::Dialog)).expect("dialog");
    let b = m.app.ui().bounds(node).expect("laid out");
    assert!(b.y >= 0.0 && b.bottom() <= 260.0, "{b:?}");
    let first = |app: &TestApp| {
        let id = app.find("Clause 0").expect("first clause");
        app.ui().bounds(id).expect("laid out").y
    };
    let before = first(&m.app);
    m.app.scroll("Clause 0", (0.0, -100.0));
    settle(&mut m.app);
    assert!(first(&m.app) < before - 40.0, "it scrolls");
}

#[test]
fn focus_returns_past_a_menu_that_opened_the_dialog() {
    let mut m = mount_with(TestApp::builder().size(560.0, 420.0), |cx| {
        let asking = cx.signal(false);
        let view = column()
            .width(200.0)
            .child(
                menu(button("Project"))
                    .item(menu_item("Delete…").on_select(move || asking.set(true))),
            )
            .child(confirm(asking, "Delete project?").confirm_label("Delete"));
        (asking, view)
    });
    m.app.key("Tab");
    m.app.key("Enter");
    settle(&mut m.app);
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(focused_name(&m.app), "Cancel");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(dialogs(&m.app), 0);
    assert_eq!(focused_name(&m.app), "Project", "back on the menu's button");
}
