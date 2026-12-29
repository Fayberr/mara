//! List items, empty states and shortcut hints.

mod common;

use common::Settled as _;
use common::*;
use mara_testing::{Role, role_name};
use mara_ui::{Interactive, Styled, column};
use mara_widgets::{button, card, empty_state, icons, kbd, list_item, sidebar_item};

#[test]
fn list_items_click_select_and_truncate() {
    let mut m = mount(|cx| {
        let open = cx.signal(0usize);
        let view = column()
            .width(220.0)
            .child(
                sidebar_item(icons::INBOX, "Inbox")
                    .selected(move || open.get() == 0)
                    .on_click(move || open.set(0)),
            )
            .child(
                list_item("A title much too long to fit into a narrow sidebar column")
                    .detail("Second line")
                    .trailing("now")
                    .selected(move || open.get() == 1)
                    .on_click(move || open.set(1)),
            );
        (open, view)
    });
    let open = m.state;
    let inbox = m
        .app
        .find(role_name(Role::ListItem, "Inbox"))
        .expect("item");
    assert_eq!(value(&m.app, inbox), "selected");
    let long = m
        .app
        .find_all(mara_testing::role(Role::ListItem))
        .into_iter()
        .nth(1)
        .expect("second");
    let b = m.app.ui().bounds(long).expect("laid out");
    assert!(b.width <= 220.0, "{b:?}");
    // The first item's row is tinted while selected.
    let tint = pixel(&m.app, 30.0, 22.0);
    m.app.click_at(b.center().x, b.center().y);
    settle(&mut m.app);
    assert_eq!(open.get_untracked(), 1);
    assert!(differs(tint, pixel(&m.app, 30.0, 22.0)));
    m.app.key("Shift+Tab");
    m.app.key("Enter");
    assert_eq!(
        open.get_untracked(),
        0,
        "keyboard activates the focused row"
    );
    m.app.assert_idle_after_settling();
}

#[test]
fn empty_states_and_shortcuts_show_their_parts() {
    let m = mount(|_| {
        let view = column()
            .width(300.0)
            .child(
                empty_state(icons::INBOX, "No messages")
                    .description("New messages show up here.")
                    .action(button("Refresh")),
            )
            .child(kbd("Ctrl+Shift+P"));
        ((), view)
    });
    let app = m.app;
    for shown in ["No messages", "New messages show up here.", "Refresh"] {
        assert!(app.find(shown).is_some(), "{shown}");
    }
    let caps: Vec<_> = ["Ctrl", "Shift", "P"]
        .iter()
        .map(|k| {
            let id = app.find(*k).expect("cap");
            app.ui().bounds(id).expect("laid out")
        })
        .collect();
    assert!(caps[0].right() < caps[1].x && caps[1].right() < caps[2].x);
}

#[test]
fn an_empty_shadow_list_takes_a_widgets_own_shadow_away() {
    use mara_ui::prelude::*;
    let shadows = |flat: bool| {
        let m = mount(move |_| {
            let card = card().width(120.0).height(60.0);
            let card = if flat {
                card.shadow(Shadows::default())
            } else {
                card
            };
            ((), card.into_element())
        });
        let ops = m.app.scene().ops();
        ops.iter()
            .filter(|op| matches!(op, mara_scene::Op::Shadow(_)))
            .count()
    };
    assert!(shadows(false) > 0, "a card casts one");
    assert_eq!(shadows(true), 0);
}
