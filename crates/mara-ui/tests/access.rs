//! The accessibility snapshot and the actions it offers.

mod common;

use common::Harness;
use mara_types::{Key, Modifiers, SharedStr};
use mara_ui::prelude::*;
use mara_ui::{AccessAction, AccessNode, AccessRole, AccessTree, NodeId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn named<'a>(tree: &'a AccessTree, test_id: &str) -> &'a AccessNode {
    tree.iter()
        .find(|n| n.test_id.as_deref() == Some(test_id))
        .unwrap_or_else(|| panic!("no node {test_id}"))
}

fn id(ui: &Harness, test_id: &str) -> NodeId {
    named(&ui.ui.access_tree(), test_id).id
}

fn perform(ui: &mut Harness, node: &str, action: AccessAction) -> bool {
    let node = id(ui, node);
    let done = ui.ui.perform_access_action(node, action);
    ui.frame();
    done
}

#[test]
fn the_snapshot_names_roles_values_states_and_bounds() {
    let ui = Harness::new(|_| {
        column()
            .child(
                row()
                    .test_id("add")
                    .role(Role::Button)
                    .size(40.0)
                    .on_click(|| {})
                    .child(text("Add "))
                    .child(text("item")),
            )
            // A group is not called after its contents.
            .child(row().test_id("group").role(Role::Group).child("inside"))
            .child(
                row()
                    .test_id("volume")
                    .role(Role::Slider)
                    .aria_label("Volume")
                    .aria_value("30")
                    .disabled(true)
                    .size(20.0),
            )
            .child(row().test_id("gone").visible(false).size(10.0))
    });
    let tree = ui.ui.access_tree();

    let root = tree.root().expect("window");
    assert_eq!(root.role, AccessRole::Window);
    assert_eq!(root.parent, None);
    // Parents come before children, and links agree both ways.
    for (index, node) in tree.iter().enumerate().skip(1) {
        let parent = tree.get(node.parent.expect("parent")).expect("listed");
        assert!(parent.children.contains(&node.id));
        assert!(tree.iter().position(|n| n.id == parent.id) < Some(index));
    }

    let add = named(&tree, "add");
    assert_eq!(add.role, AccessRole::Widget(Role::Button));
    assert_eq!(add.name.as_str(), "Add item");
    assert_eq!(add.bounds, ui.bounds("add"));
    assert!(add.state.focusable && !add.state.focused);
    assert_eq!(add.actions, [AccessAction::Click, AccessAction::Focus]);
    let words: Vec<&str> = add
        .children
        .iter()
        .filter_map(|&c| tree.get(c))
        .filter(|n| n.role == AccessRole::Text)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(words, ["Add ", "item"]);

    assert_eq!(named(&tree, "group").name.as_str(), "");

    let volume = named(&tree, "volume");
    assert_eq!(volume.name.as_str(), "Volume");
    assert_eq!(volume.value.as_deref(), Some("30"));
    assert!(volume.state.disabled && volume.actions.is_empty());

    let gone = named(&tree, "gone");
    assert!(gone.state.hidden && gone.actions.is_empty() && !gone.state.focusable);
}

#[test]
fn a_secret_never_shows_its_value_or_text() {
    let mut ui = Harness::new(|_| {
        column()
            .child(
                column()
                    .test_id("password")
                    .role(Role::TextInput)
                    .aria_label("Password")
                    .aria_value("hunter2")
                    .aria_secret(true)
                    .child(text("hunter2").test_id("echo"))
                    .child(
                        row()
                            .role(Role::Button)
                            .test_id("inner")
                            .child(text("hunter2")),
                    ),
            )
            .child(
                row()
                    .role(Role::Button)
                    .test_id("outer")
                    .child("Show ")
                    .child(column().aria_secret(true).child("hunter2")),
            )
    });
    let tree = ui.ui.access_tree();
    let password = named(&tree, "password");
    assert!(password.state.protected);
    assert_eq!(password.name.as_str(), "Password");
    assert_eq!(password.value, None);
    assert_eq!(named(&tree, "echo").name.as_str(), "");
    assert_eq!(named(&tree, "inner").name.as_str(), "");
    assert_eq!(named(&tree, "outer").name.as_str(), "Show ");
    assert!(!format!("{tree:?}").contains("hunter2"));
    ui.frame();
}

#[test]
fn performing_an_action_does_what_the_user_would() {
    let clicks = Rc::new(Cell::new(0));
    let keys = Rc::new(RefCell::new(Vec::new()));
    let (seen, heard) = (clicks.clone(), keys.clone());
    let mut ui = Harness::sized(
        move |cx| {
            let done = cx.signal(false);
            column()
                .height(100.0)
                .overflow(Overflow::Scroll)
                .test_id("page")
                .child(
                    // As in a checkbox: the box has the role, the row clicks.
                    row()
                        .test_id("row")
                        .on_click(move || {
                            seen.set(seen.get() + 1);
                            done.set(true);
                        })
                        .child(
                            row()
                                .test_id("box")
                                .role(Role::Checkbox)
                                .size(20.0)
                                .aria_value_rx(move || {
                                    SharedStr::from(if done.get() { "checked" } else { "" })
                                }),
                        ),
                )
                .child(row().height(300.0).shrink(0.0))
                .child(
                    row()
                        .test_id("slider")
                        .role(Role::Slider)
                        .focusable(true)
                        .height(20.0)
                        .shrink(0.0)
                        .on_key_down(move |e| {
                            if let Some(key) = e.key() {
                                heard.borrow_mut().push(key.key.clone());
                            }
                        }),
                )
        },
        200.0,
        100.0,
    );
    assert!(perform(&mut ui, "box", AccessAction::Click));
    assert_eq!(clicks.get(), 1);
    assert_eq!(
        named(&ui.ui.access_tree(), "box").value.as_deref(),
        Some("checked")
    );

    assert!(perform(&mut ui, "slider", AccessAction::Increment));
    assert!(perform(&mut ui, "slider", AccessAction::Decrement));
    assert_eq!(*keys.borrow(), [Key::ArrowUp, Key::ArrowDown]);

    assert!(perform(&mut ui, "slider", AccessAction::Focus));
    let tree = ui.ui.access_tree();
    let slider = named(&tree, "slider");
    assert!(slider.state.focused);
    assert_eq!(tree.focus(), Some(slider.id));
    ui.advance(1000);
    ui.frame();
    let scroll = named(&ui.ui.access_tree(), "page").scroll.expect("scrolls");
    assert_eq!(scroll.offset, scroll.max, "brought into view");

    assert!(!perform(&mut ui, "page", AccessAction::ScrollDown));
    assert!(perform(&mut ui, "page", AccessAction::ScrollUp));
    ui.advance(1000);
    ui.frame();
    let up = named(&ui.ui.access_tree(), "page").scroll.expect("scrolls");
    assert!(up.offset.y < scroll.offset.y);
}

#[test]
fn what_cannot_be_used_offers_and_does_nothing() {
    let clicks = Rc::new(Cell::new(0));
    let seen = clicks.clone();
    let disabled = Cell::new(None);
    let open = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let off = cx.signal(false);
        let dialog = cx.signal(false);
        disabled.set(Some(off));
        open.set(Some(dialog));
        column()
            .child(
                row()
                    .size(40.0)
                    .test_id("button")
                    .disabled_rx(off)
                    .on_click(move || seen.set(seen.get() + 1)),
            )
            .child(overlay(dialog, Overlay::dialog(), |_| {
                row().size(40.0).test_id("ok").on_click(|| {})
            }))
    });
    let (off, dialog) = (disabled.get().unwrap(), open.get().unwrap());
    let button = id(&ui, "button");

    off.set(true);
    ui.frame();
    assert!(!ui.ui.perform_access_action(button, AccessAction::Click));
    off.set(false);

    // The change is applied before judging, without a frame in between.
    assert!(ui.ui.perform_access_action(button, AccessAction::Click));
    assert_eq!(clicks.get(), 1);

    dialog.set(true);
    ui.frame();
    let tree = ui.ui.access_tree();
    assert!(named(&tree, "button").actions.is_empty(), "behind a dialog");
    assert!(named(&tree, "ok").actions.contains(&AccessAction::Click));
    assert!(tree.iter().any(|n| n.state.modal));
    assert!(!ui.ui.perform_access_action(button, AccessAction::Click));
    assert_eq!(clicks.get(), 1);

    assert!(
        !ui.ui
            .perform_access_action(NodeId::from_u64(u64::MAX), AccessAction::Click)
    );
    assert_eq!(NodeId::from_u64(button.as_u64()), button);
}

#[test]
fn the_changed_flag_follows_what_the_snapshot_shows() {
    let handle = Cell::new(None);
    let mut ui = Harness::new(|cx| {
        let label = cx.signal(SharedStr::from("before"));
        handle.set(Some(label));
        column()
            .child(row().test_id("button").size(20.0).aria_label_rx(label))
            .child(row().test_id("other").size(20.0).focusable(true))
    });
    let label = handle.get().expect("signal");
    assert!(ui.ui.access_changed(), "never read");
    let _ = ui.ui.access_tree();
    assert!(!ui.ui.access_changed());
    ui.frame();
    assert!(!ui.ui.access_changed(), "an idle frame changes nothing");

    // A label alone paints nothing, yet the snapshot differs.
    label.set("after".into());
    ui.frame();
    assert!(ui.ui.access_changed());
    assert_eq!(named(&ui.ui.access_tree(), "button").name.as_str(), "after");

    ui.key(Key::Tab, Modifiers::NONE);
    assert!(ui.ui.access_changed(), "focus moved");
}
