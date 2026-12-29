//! Headless tests for the lazy, incremental accessibility bridge used by AccessKit.

use mara_scene::host::{AccessActionRequest, AccessNodeAction, AccessNodeRole, WindowContent};
use mara_types::{Point, Size, WindowEvent};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::time::Instant;

fn config(w: f32, h: f32) -> UiConfig {
    UiConfig {
        size: Size::new(w, h),
        system_fonts: false,
        ..UiConfig::default()
    }
}

#[test]
fn zoom_republishes_fixed_bounds_to_the_accessibility_adapter() {
    let scope = Cell::new(None);
    let mut ui = Ui::new(
        |cx| {
            scope.set(Some(cx));
            row()
                .size(100.0)
                .role(Role::Button)
                .aria_label("Zoom target")
        },
        config(300.0, 300.0),
    );
    ui.frame(Instant::now());
    ui.set_access_active(true);
    let initial = ui.take_access_update(true).expect("access tree");
    let button = initial
        .nodes
        .iter()
        .find(|node| node.name.as_str() == "Zoom target")
        .expect("button");

    mara_reactive::with_owner(scope.get().expect("mounted"), || mara_ui::set_zoom(2.0));
    ui.frame(Instant::now());
    let update = ui.take_access_update(false).expect("bounds changed");
    let zoomed = update
        .nodes
        .iter()
        .find(|node| node.id == button.id)
        .expect("button bounds changed");
    assert_eq!(zoomed.bounds.width, 2.0 * button.bounds.width);
    assert_eq!(zoomed.bounds.height, 2.0 * button.bounds.height);
    assert!(ui.take_access_update(false).is_none());
}

#[test]
fn inactive_bridge_builds_nothing_and_deactivation_clears_cache() {
    let mut ui = Ui::new(
        |cx| {
            let count = cx.signal(0);
            column()
                .child(text_rx(move || format!("Count: {}", count.get())))
                .child(
                    row()
                        .role(Role::Button)
                        .test_id("btn")
                        .on_click(move || count.update(|c| *c += 1))
                        .child("Add"),
                )
        },
        config(320.0, 200.0),
    );
    let _ = ui.frame(Instant::now());
    assert!(ui.take_access_update(false).is_none());
    assert!(ui.take_access_update(true).is_none());

    ui.set_access_active(true);
    let full = ui.take_access_update(true).expect("initial full tree");
    assert!(full.nodes.len() >= 3);

    // No UI changes -> incremental update is empty.
    assert!(ui.take_access_update(false).is_none());

    // Clicking button changes only the text node (not the whole tree).
    let btn = full
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::Button)
        .expect("button node")
        .id;
    assert!(WindowContent::perform_access_action(
        &mut ui,
        AccessActionRequest::Click(btn),
    ));
    let _ = ui.frame(Instant::now());
    let inc = ui.take_access_update(false).expect("incremental update");
    assert!(
        inc.nodes.len() < full.nodes.len(),
        "expected incremental update ({}) < full ({})",
        inc.nodes.len(),
        full.nodes.len()
    );
    assert!(inc.nodes.iter().any(|n| n.name.as_str() == "Count: 1"));

    // Deactivating drops cached state and stops updates.
    ui.set_access_active(false);
    assert!(ui.take_access_update(true).is_none());
    ui.set_access_active(true);
    let after = ui
        .take_access_update(false)
        .expect("rebuilt after reactivate");
    assert_eq!(after.nodes.len(), full.nodes.len());
}

#[test]
fn password_subtree_never_leaves_the_bridge() {
    let mut ui = Ui::new(
        |_cx| {
            column().child(
                row()
                    .role(Role::TextInput)
                    .aria_label("Password")
                    .aria_secret(true)
                    .aria_value("super-secret")
                    .aria_selection(Some((2, 5)))
                    .child(text("inner-secret-leak")),
            )
        },
        config(320.0, 120.0),
    );
    let _ = ui.frame(Instant::now());
    ui.set_access_active(true);
    let update = ui.take_access_update(true).expect("full tree");
    for node in &update.nodes {
        assert_ne!(node.name.as_str(), "inner-secret-leak");
        assert_ne!(node.value.as_deref(), Some("super-secret"));
        if node.state.protected {
            assert!(node.value.is_none());
            assert!(node.text_selection.is_none());
            assert!(node.children.is_empty());
        }
    }
}

#[test]
fn virtual_list_reports_positions_and_scrolls_to_unmounted_row() {
    let items: Vec<u32> = (0..500).collect();
    let mut ui = Ui::new(
        move |_cx| {
            column().width(300.0).height(200.0).child(
                virtual_list(
                    move || items.clone(),
                    30.0,
                    |&i| i,
                    |_cx, item| {
                        row()
                            .role(Role::ListItem)
                            .height(30.0)
                            .child(text_rx(move || format!("Row {}", item.get())))
                    },
                )
                .height(200.0)
                .min_height(0.0),
            )
        },
        config(300.0, 200.0),
    );
    let _ = ui.frame(Instant::now());
    ui.set_access_active(true);
    let full = ui.take_access_update(true).expect("full tree");

    let list = full
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::List)
        .expect("virtual list node");
    assert_eq!(list.size_of_set, Some(500));
    assert!(list.actions.contains(&AccessNodeAction::ScrollToIndex));

    let first_item = full
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::ListItem)
        .expect("first mounted item");
    assert_eq!(first_item.position_in_set, Some(1));
    assert_eq!(first_item.size_of_set, Some(500));

    // Jump straight to unmounted row #300.
    assert!(WindowContent::perform_access_action(
        &mut ui,
        AccessActionRequest::ScrollToIndex {
            target: list.id,
            index: 300,
        },
    ));
    let _ = ui.frame(Instant::now());
    let after = ui.take_access_update(false).expect("scrolled update");
    assert!(
        after
            .nodes
            .iter()
            .any(|n| n.role == AccessNodeRole::ListItem && n.position_in_set == Some(301)),
        "expected row #301 to be mounted and reported after ScrollToIndex(300)"
    );
}

#[test]
fn set_value_updates_text_input_and_status_role_exposes_toast() {
    let mut ui = Ui::new(
        |cx| {
            let value = cx.signal(String::new());
            let shown = cx.signal(String::new());
            let set_v = value;
            column()
                .child(
                    row()
                        .role(Role::TextInput)
                        .focusable(true)
                        .aria_label("Greeting")
                        .aria_value_rx(move || value.get())
                        .on_key_down(move |e| {
                            if let Some(k) = e.key()
                                && let Some(t) = &k.text
                            {
                                set_v.set(t.to_string());
                                shown.set(t.to_string());
                            }
                        }),
                )
                .child(
                    row()
                        .role(Role::Status)
                        .aria_label("Notification")
                        .aria_value_rx(move || shown.get()),
                )
        },
        config(320.0, 200.0),
    );
    let _ = ui.frame(Instant::now());
    ui.set_access_active(true);
    let full = ui.take_access_update(true).expect("full tree");
    let input = full
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::TextInput)
        .expect("input node");
    assert!(input.actions.contains(&AccessNodeAction::SetValue));
    assert!(WindowContent::perform_access_action(
        &mut ui,
        AccessActionRequest::SetValue {
            target: input.id,
            value: "Hello AT".into(),
        },
    ));
    let _ = ui.frame(Instant::now());
    let inc = ui.take_access_update(false).expect("updated tree");
    let status = inc
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::Status)
        .expect("status node");
    assert_eq!(status.value.as_deref(), Some("Hello AT"));
    let _ = (WindowEvent::Focused(true), Point::ZERO);
}

#[test]
fn landmarks_and_trees_are_named_as_such_and_a_tree_item_by_its_text() {
    let mut ui = Ui::new(
        |_| {
            column()
                .child(row().role(Role::Navigation).aria_label("Places"))
                .child(row().role(Role::Main))
                .child(row().role(Role::Search))
                .child(
                    column()
                        .role(Role::Tree)
                        .child(row().role(Role::TreeItem).child("Boards")),
                )
                .child(column().role(Role::Log))
        },
        config(320.0, 200.0),
    );
    let _ = ui.frame(Instant::now());
    ui.set_access_active(true);
    let full = ui.take_access_update(true).expect("full tree");
    for role in [
        AccessNodeRole::Navigation,
        AccessNodeRole::Main,
        AccessNodeRole::Search,
        AccessNodeRole::Tree,
        AccessNodeRole::Log,
    ] {
        assert!(full.nodes.iter().any(|n| n.role == role), "{role:?}");
    }
    let item = full
        .nodes
        .iter()
        .find(|n| n.role == AccessNodeRole::TreeItem)
        .expect("an item");
    assert_eq!(item.name.as_str(), "Boards");
}
