//! Split areas: layout, dragging, keys, collapsing, sizes and accessibility.

mod common;

use common::{Settled, mount_with, mouse};
use mara_reactive::Signal;
use mara_testing::{Damage, Role, TestApp, role, role_name, test_id};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{AccessAction, Element, IntoElement, Overflow, Rect, Styled, column, row, text};
use mara_widgets::{PaneSize, pane, split_column, split_row};

use PaneSize::{Px, Share};

#[derive(Clone, Copy)]
struct State {
    sizes: Signal<Vec<PaneSize>>,
    closed: Signal<bool>,
}

fn filled(id: &'static str) -> Element {
    column().test_id(id).child(text(id))
}

/// A sidebar of 100 px that can close, then two equal shares, 402 px wide.
fn three(cx: mara_reactive::Scope) -> (State, Element) {
    let sizes = cx.signal(vec![Px(100.0), Share(1.0), Share(1.0)]);
    let closed = cx.signal(false);
    let view = split_row()
        .height(120.0)
        .pane(
            pane(filled("files"))
                .size(100.0)
                .min(60.0)
                .max(160.0)
                .collapsible(closed)
                .label("files"),
        )
        .pane(pane(filled("edit")).min(50.0).label("editor"))
        .pane(pane(filled("view")).min(50.0))
        .sizes(sizes);
    (State { sizes, closed }, view.into_element())
}

fn app(scale: f32) -> common::Mounted<State> {
    mount_with(TestApp::builder().size(442.0, 160.0).scale(scale), three)
}

fn rect(app: &TestApp, id: &'static str) -> Rect {
    let node = app.find(test_id(id)).expect("pane content");
    app.ui().bounds(node).expect("laid out")
}

/// The widths of the three panes; a closed one cannot be found at all.
fn widths(app: &TestApp) -> [f32; 3] {
    ["files", "edit", "view"].map(|id| match app.find(test_id(id)) {
        Some(node) => app.ui().bounds(node).map_or(0.0, |r| r.width),
        None => 0.0,
    })
}

fn grip(app: &TestApp, index: usize) -> Rect {
    let id = app.find_all(role(Role::Separator))[index];
    app.ui().bounds(id).expect("laid out")
}

/// Drags the divider `index` by `delta` logical pixels.
fn drag(app: &mut TestApp, index: usize, delta: f32) {
    let r = grip(app, index);
    let (x, y) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
    app.drag((x, y), (x + delta, y));
}

#[test]
fn panes_fill_the_split_with_a_line_between_them() {
    let m = app(1.0);
    assert_eq!(widths(&m.app), [100.0, 150.0, 150.0]);
    let (files, edit, view) = (
        rect(&m.app, "files"),
        rect(&m.app, "edit"),
        rect(&m.app, "view"),
    );
    assert_eq!(edit.x, files.right() + 1.0);
    assert_eq!(view.x, edit.right() + 1.0);
    assert_eq!(view.right(), 422.0);
    assert_eq!(files.height, 120.0);
    // The line is one pixel; what takes the pointer reaches over both sides.
    assert_eq!(grip(&m.app, 0).width, 8.0);
}

#[test]
fn the_line_follows_a_change_of_scale() {
    let mut m = app(1.0);
    m.app.set_scale(1.25);
    let (files, edit) = (rect(&m.app, "files"), rect(&m.app, "edit"));
    assert!(
        (edit.x - files.right() - 0.8).abs() < 0.001,
        "{files:?} {edit:?}"
    );
}

#[test]
fn a_pane_out_of_view_keeps_its_share() {
    let mut m = mount_with(TestApp::builder().size(240.0, 160.0), |cx| {
        let sizes = cx.signal(Vec::new());
        let closed = cx.signal(false);
        let wide = split_row()
            .width(600.0)
            .height(100.0)
            .shrink(0.0)
            .sizes(sizes)
            .pane(pane(filled("one")))
            .pane(pane(filled("two")))
            .pane(pane(filled("three")));
        let scroller = row().overflow_x(Overflow::Scroll).child(wide);
        (
            State { sizes, closed },
            column().child(scroller).into_element(),
        )
    });
    m.app.key("Tab");
    m.app.key("Right");
    let stored = m.state.sizes.get();
    // The second and third panes were never on screen; both still share alike.
    let [Share(first), Share(second), Share(third)] = stored[..] else {
        panic!("{stored:?}");
    };
    let each = 598.0 / 3.0;
    assert!((first - each - 10.0).abs() < 0.01, "{stored:?}");
    assert!((second - each + 10.0).abs() < 0.01, "{stored:?}");
    assert!((third - each).abs() < 0.01, "{stored:?}");
}

#[test]
fn dragging_moves_one_divider_and_keeps_the_limits() {
    let mut m = app(1.0);
    drag(&mut m.app, 0, 40.0);
    assert_eq!(widths(&m.app), [140.0, 110.0, 150.0]);
    assert_eq!(m.state.sizes.get()[0], Px(140.0));
    // The maximum of the sidebar, then the minimum of the editor.
    drag(&mut m.app, 0, 300.0);
    assert_eq!(widths(&m.app), [160.0, 90.0, 150.0]);
    drag(&mut m.app, 1, -300.0);
    assert_eq!(widths(&m.app), [160.0, 50.0, 190.0]);
    m.app.assert_idle_after_settling();
}

#[test]
fn a_drag_past_half_the_minimum_closes_and_dragging_back_opens() {
    let mut m = app(1.0);
    let r = grip(&m.app, 0);
    let (x, y) = (r.x + 4.0, r.y + 60.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        x,
        y,
    );
    mouse(&mut m.app, PointerEventKind::Move, x - 75.0, y);
    m.app.render();
    assert!(m.state.closed.get());
    assert_eq!(widths(&m.app), [0.0, 250.0, 150.0]);
    mouse(&mut m.app, PointerEventKind::Move, x - 20.0, y);
    m.app.render();
    assert!(!m.state.closed.get());
    assert_eq!(widths(&m.app), [80.0, 170.0, 150.0]);
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        x - 20.0,
        y,
    );
}

#[test]
fn keys_move_the_focused_divider_and_close_the_pane() {
    let mut m = app(1.0);
    m.app.key("Tab");
    m.app.key("Right");
    assert_eq!(widths(&m.app), [110.0, 140.0, 150.0]);
    m.app.key("Shift+Right");
    assert_eq!(widths(&m.app), [160.0, 90.0, 150.0]);
    m.app.key("Home");
    assert_eq!(widths(&m.app)[0], 60.0);
    m.app.key("End");
    assert_eq!(widths(&m.app)[0], 160.0);
    m.app.key("Enter");
    assert!(m.state.closed.get());
    // The room goes to the pane across the divider, and to it alone.
    assert_eq!(widths(&m.app), [0.0, 250.0, 150.0]);
    // Toward the closed pane opens it at the size it had.
    m.app.key("Right");
    assert!(!m.state.closed.get());
    assert_eq!(widths(&m.app), [160.0, 90.0, 150.0]);
    // Tab goes on to the next divider.
    m.app.key("Tab");
    m.app.key("Left");
    assert_eq!(widths(&m.app), [160.0, 80.0, 160.0]);
}

#[test]
fn the_app_closes_and_opens_a_pane_to_the_same_layout() {
    let mut m = app(1.0);
    drag(&mut m.app, 1, 30.0);
    let before = widths(&m.app);
    m.state.closed.set(true);
    m.app.render();
    assert_eq!(widths(&m.app), [0.0, before[0] + before[1], before[2]]);
    m.state.closed.set(false);
    m.app.render();
    assert_eq!(widths(&m.app), before);
}

#[test]
fn escape_takes_back_a_drag() {
    let mut m = app(1.0);
    let r = grip(&m.app, 0);
    let (x, y) = (r.x + 4.0, r.y + 60.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        x,
        y,
    );
    mouse(&mut m.app, PointerEventKind::Move, x + 30.0, y);
    m.app.render();
    assert_eq!(widths(&m.app)[0], 130.0);
    m.app.key("Escape");
    assert_eq!(widths(&m.app), [100.0, 150.0, 150.0]);
    mouse(&mut m.app, PointerEventKind::Move, x + 50.0, y);
    m.app.render();
    assert_eq!(widths(&m.app)[0], 100.0);
}

#[test]
fn a_double_click_puts_the_declared_sizes_back() {
    let mut m = app(1.0);
    drag(&mut m.app, 0, 40.0);
    drag(&mut m.app, 1, 30.0);
    m.state.closed.set(true);
    m.app.render();
    m.app
        .double_click(role_name(Role::Separator, "Resize editor"));
    assert!(!m.state.closed.get());
    assert_eq!(widths(&m.app), [100.0, 150.0, 150.0]);
    assert_eq!(m.state.sizes.get(), [Px(100.0), Share(1.0), Share(1.0)]);
}

#[test]
fn the_app_sets_sizes_and_the_window_gives_shares_the_rest() {
    let mut m = app(1.0);
    m.state.sizes.set(vec![Px(120.0), Share(3.0), Share(1.0)]);
    m.app.render();
    assert_eq!(widths(&m.app), [120.0, 210.0, 70.0]);
    m.app.resize(642.0, 160.0);
    assert_eq!(widths(&m.app), [120.0, 360.0, 120.0]);
    // Entries that are missing or unreadable fall back to the declared size.
    m.state.sizes.set(vec![Px(f32::NAN)]);
    m.app.render();
    assert_eq!(widths(&m.app), [100.0, 250.0, 250.0]);
}

#[test]
fn a_screen_reader_finds_each_divider_and_its_value() {
    let mut m = app(1.0);
    m.app.key("Tab");
    let id = m
        .app
        .find(role_name(Role::Separator, "Resize files"))
        .expect("named divider");
    let tree = m.app.ui().access_tree();
    assert_eq!(tree.focus(), Some(id));
    let node = tree.get(id).expect("accessible divider");
    assert_eq!(node.value.as_deref(), Some("100"));
    assert!(node.actions.contains(&AccessAction::Increment));
    assert!(
        m.app
            .ui_mut()
            .perform_access_action(id, AccessAction::Increment)
    );
    m.app.render();
    assert_eq!(widths(&m.app)[0], 110.0);
    let value = |app: &TestApp| app.ui().access_tree().get(id).and_then(|n| n.value.clone());
    assert_eq!(value(&m.app).as_deref(), Some("110"));
    m.state.closed.set(true);
    m.app.render();
    assert_eq!(value(&m.app).as_deref(), Some("collapsed"));
    // A closed pane's content is not there to be read.
    assert!(m.app.find(test_id("files")).is_none());
    let tree = m.app.ui().access_tree();
    assert!(
        tree.iter()
            .filter(|n| n.name.as_str() == "files")
            .all(|n| n.state.hidden)
    );
}

#[test]
fn hovering_a_divider_repaints_only_around_it() {
    let mut m = app(1.0);
    let r = grip(&m.app, 0);
    m.app.move_to(r.x + 4.0, r.y + 20.0);
    m.app.settle();
    m.app.move_to(10.0, 10.0);
    // Every partial frame is checked against a full repaint by the test app.
    let Damage::Rects(rects) = m.app.last_damage() else {
        panic!("{:?}", m.app.last_damage());
    };
    assert!(rects.iter().all(|r| r.width <= 16), "{rects:?}");
}

/// A column split inside the second pane of a row split.
fn nested(cx: mara_reactive::Scope) -> (State, Element) {
    let sizes = cx.signal(Vec::new());
    let closed = cx.signal(false);
    let inner = split_column()
        .pane(pane(filled("top")).size(50.0))
        .pane(pane(filled("bottom")));
    let view = split_row()
        .height(201.0)
        .sizes(sizes)
        .pane(pane(filled("side")).size(100.0))
        .pane(pane(inner).collapsible(closed));
    (State { sizes, closed }, view.into_element())
}

#[test]
fn splits_nest_and_move_on_their_own_axis() {
    let mut m = mount_with(TestApp::builder().size(401.0, 241.0), nested);
    assert_eq!(rect(&m.app, "top"), Rect::new(121.0, 20.0, 260.0, 50.0));
    assert_eq!(rect(&m.app, "bottom"), Rect::new(121.0, 71.0, 260.0, 150.0));
    // The inner divider: Down moves it down, the value reports the pane below.
    let dividers = m.app.find_all(role(Role::Separator));
    let inner = dividers[1];
    let bounds = m.app.ui().bounds(inner).expect("laid out");
    assert_eq!((bounds.width, bounds.height), (260.0, 8.0));
    m.app.click_at(bounds.x + 30.0, bounds.y + 4.0);
    m.app.key("Down");
    assert_eq!(rect(&m.app, "top").height, 60.0);
    assert_eq!(rect(&m.app, "side").width, 100.0);
    let value = m
        .app
        .ui()
        .access_tree()
        .get(inner)
        .and_then(|n| n.value.clone());
    assert_eq!(value.as_deref(), Some("140"));
    m.app.drag(
        (bounds.x + 30.0, bounds.y + 14.0),
        (bounds.x + 30.0, bounds.y + 34.0),
    );
    assert_eq!(rect(&m.app, "top").height, 80.0);
}

#[test]
fn at_scale_125_nothing_else_moves_and_no_gap_opens() {
    let mut m = app(1.25);
    drag(&mut m.app, 0, 0.8);
    let start = rect(&m.app, "view");
    let r = grip(&m.app, 0);
    let (x, y) = (r.x + r.width / 2.0, r.y + 40.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        x,
        y,
    );
    let physical = |v: f32| v * 1.25;
    let whole = |v: f32| (physical(v) - physical(v).round()).abs() < 0.01;
    // Every physical pixel there and back, and between them.
    for step in (-30..30).chain((-30..30).rev()) {
        mouse(&mut m.app, PointerEventKind::Move, x + step as f32 * 0.4, y);
        m.app.render();
        let (files, edit, view) = (
            rect(&m.app, "files"),
            rect(&m.app, "edit"),
            rect(&m.app, "view"),
        );
        assert!(
            (view.x - start.x).abs() < 0.001,
            "{step}: {view:?} {start:?}"
        );
        assert!((view.width - start.width).abs() < 0.001, "{step}");
        assert!((edit.x - files.right() - 0.8).abs() < 0.001, "{step}");
        assert!((view.x - edit.right() - 0.8).abs() < 0.001, "{step}");
        assert!(
            whole(files.right()) && whole(edit.x),
            "{step}: {files:?} {edit:?}"
        );
    }
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        x,
        y,
    );
}

#[test]
fn rtl_divider_follows_physical_drag_and_arrow_in_either_direction() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(442.0, 160.0), move |cx| {
            let (state, view) = three(cx);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (state, view.direction(dir))
        });
        let first = rect(&m.app, "files");
        let second = rect(&m.app, "edit");
        assert_eq!(first.x > second.x, rtl);
        let x = grip(&m.app, 0).center().x;
        drag(&mut m.app, 0, 20.0);
        assert_eq!(grip(&m.app, 0).center().x, x + 20.0);
        assert_eq!(widths(&m.app)[0], if rtl { 80.0 } else { 120.0 });
        m.app.key("Left");
        assert_eq!(grip(&m.app, 0).center().x, x + 10.0);
    }
}
