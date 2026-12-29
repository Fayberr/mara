//! Tooltips and popovers.

mod common;

use common::*;
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, Wakeup, role_name};
use mara_ui::{Element, Interactive, IntoElement, Styled, column, row, text};
use mara_widgets::{button, icon_button, icons, popover, tooltip, tooltip_with_keys};

fn toolbar(cx: mara_reactive::Scope) -> (Signal<bool>, Element) {
    let open = cx.signal(false);
    let view = column().width(300.0).child(
        row()
            .gap(8.0)
            .child(
                icon_button(icons::TRASH, "Delete")
                    .tooltip(tooltip_with_keys("Delete message", "Del")),
            )
            .child(icon_button(icons::COPY, "Copy").tooltip(tooltip("Copy link")))
            .child(
                button("Share")
                    .on_click(move || open.update(|o| *o = !*o))
                    .into_element()
                    .child(popover(open, |_| {
                        column()
                            .gap(8.0)
                            .child(text("Anyone with the link"))
                            .child(button("Copy link"))
                    })),
            ),
    );
    (open, view)
}

fn bounds(app: &TestApp, query: &'static str) -> mara_testing::Rect {
    let id = app.find(query).expect("present");
    app.ui().bounds(id).expect("laid out")
}

#[test]
fn a_tooltip_waits_shows_beside_its_button_and_leaves() {
    let mut m = mount(toolbar);
    m.app.hover(role_name(Role::Button, "Delete"));
    assert!(m.app.find("Delete message").is_none());
    m.app.advance(200);
    assert!(matches!(m.app.wakeup(), Wakeup::At(_) | Wakeup::NextFrame));
    m.app.advance(600);
    let tip = bounds(&m.app, "Delete message");
    assert!(m.app.find("Del").is_some(), "with its shortcut");
    // Dark behind light text in the light theme.
    let behind = pixel(&m.app, tip.x - 4.0, tip.center().y);
    assert!(behind[0] < 60, "{behind:?}");
    assert!(tip.y >= 8.0, "kept inside the window: {tip:?}");
    m.app.move_to(300.0, 250.0);
    settle(&mut m.app);
    assert!(m.app.find("Delete message").is_none());
    m.app.assert_idle();
}

#[test]
fn a_popover_opens_closes_and_returns_focus() {
    let mut m = mount(toolbar);
    let open = m.state;
    m.app.click(role_name(Role::Button, "Share"));
    settle(&mut m.app);
    assert!(open.get_untracked());
    let trigger = bounds(&m.app, "Share");
    let heading = bounds(&m.app, "Anyone with the link");
    assert!(heading.y > trigger.bottom(), "below its button");
    // Its button is inside and takes the focus.
    let inner = m
        .app
        .find(role_name(Role::Button, "Copy link"))
        .expect("inner");
    assert_eq!(m.app.ui().focused(), Some(inner));
    m.app.key("Escape");
    settle(&mut m.app);
    assert!(!open.get_untracked());
    let share = m
        .app
        .find(role_name(Role::Button, "Share"))
        .expect("trigger");
    assert_eq!(m.app.ui().focused(), Some(share), "focus comes back");
    m.app.assert_idle();

    m.app.click(role_name(Role::Button, "Share"));
    m.app.click_at(340.0, 260.0);
    settle(&mut m.app);
    assert!(!open.get_untracked(), "a press outside closes it");
    assert!(m.app.find("Anyone with the link").is_none());
    m.app.assert_idle();
}

#[test]
fn a_popover_near_the_edges_stays_inside_the_window() {
    let mut m = mount_with(TestApp::builder().size(360.0, 200.0), |cx| {
        let open = cx.signal(false);
        let view = column().child(row().height(150.0)).child(
            row().justify(mara_ui::Justify::End).child(
                button("More")
                    .on_click(move || open.set(true))
                    .into_element()
                    .child(popover(open, |_| {
                        text("A fairly wide line of content here")
                    })),
            ),
        );
        (open, view)
    });
    m.app.click(role_name(Role::Button, "More"));
    settle(&mut m.app);
    let trigger = bounds(&m.app, "More");
    let content = bounds(&m.app, "A fairly wide line of content here");
    assert!(content.right() <= 352.0, "{content:?}");
    assert!(content.bottom() <= trigger.y, "flipped above: {content:?}");
}
