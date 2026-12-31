//! Dragging rows to another order: mouse, finger and keyboard.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_testing::{Point, Role, TestApp, role_name, test_id};
use mara_types::{
    CursorIcon, Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    WindowEvent,
};
use mara_ui::{Element, Interactive, IntoElement, Styled, column, row, text, virtual_list};
use mara_widgets::{Move, Reorder, context_menu, menu_item};

#[derive(Clone, Copy)]
struct State {
    order: Signal<Vec<u32>>,
    moves: Signal<Vec<Move<u32>>>,
    clicks: Signal<u32>,
    opened: Signal<u32>,
}

/// Rows 32 high in a list 200 high. Row 0 cannot be moved, and nothing may go
/// above it.
fn list(cx: Scope, count: u32) -> (State, Element) {
    let state = State {
        order: cx.signal((0..count).collect()),
        moves: cx.signal(Vec::new()),
        clicks: cx.signal(0),
        opened: cx.signal(0),
    };
    let reorder = Reorder::new(cx, state.order)
        .can_drag(|&k| k != 0)
        .accepts(|_, before| before != Some(&0))
        .on_move(move |m: Move<u32>| {
            state.order.update(|list| {
                list.retain(|&k| k != m.key);
                let at = m.before.and_then(|b| list.iter().position(|&k| k == b));
                list.insert(at.unwrap_or(list.len()), m.key);
            });
            state.moves.update(|all| all.push(m));
        });
    let rows = reorder.clone();
    let list = virtual_list(
        state.order,
        32.0,
        |&k| k,
        move |cx: Scope, item: Signal<u32>| {
            let k = item.get_untracked();
            let line = row()
                .height(32.0)
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .test_id(format!("row-{k}"))
                .on_click(move || state.clicks.update(|c| *c += 1))
                .child(text(format!("Task {k}")));
            let line = context_menu(line)
                .item(menu_item("Rename").on_select(move || state.opened.set(k)))
                .into_element();
            rows.item(cx, k, line, move |_| text(format!("Lifted {k}")))
        },
    )
    .grow(1.0)
    .min_height(0.0)
    .test_id("list");
    let area = reorder.area(list).height(200.0).width(300.0);
    (state, column().child(area).into_element())
}

fn app(count: u32) -> Mounted<State> {
    mount_with(TestApp::builder().size(340.0, 260.0), move |cx| {
        list(cx, count)
    })
}

fn mouse(app: &mut TestApp, kind: PointerEventKind, at: (f32, f32)) {
    app.window_event(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        kind,
        PointerType::Mouse,
        Point::new(at.0, at.1),
        Modifiers::default(),
    )));
}

const PRESS: PointerEventKind = PointerEventKind::Down(PointerButton::Primary);
const RELEASE: PointerEventKind = PointerEventKind::Up(PointerButton::Primary);

/// The middle of a row.
fn middle(app: &TestApp, key: u32) -> (f32, f32) {
    let id = app.find(test_id(format!("row-{key}"))).expect("row");
    let bounds = app.ui().bounds(id).expect("laid out");
    (bounds.center().x, bounds.center().y)
}

fn order(m: &Mounted<State>) -> Vec<u32> {
    m.state.order.get_untracked()
}

/// The line that marks where the row would land, as its height in the window.
fn marker(m: &Mounted<State>) -> Option<f32> {
    let accent = m.theme.get_untracked().colors.accent.to_premul_bgra8();
    let accent = [(accent >> 16) as u8, (accent >> 8) as u8, accent as u8];
    (0..260).find_map(|y| (!differs(pixel(&m.app, 200.0, y as f32), accent)).then_some(y as f32))
}

#[test]
fn a_dragged_row_shows_where_it_lands_and_moves_there() {
    let mut m = app(5);
    let from = middle(&m.app, 1);
    let to = middle(&m.app, 3);
    mouse(&mut m.app, PointerEventKind::Move, from);
    mouse(&mut m.app, PRESS, from);
    m.app.advance(16);
    assert_eq!(marker(&m), None, "a press alone lifts nothing");
    // The lower part of row 3: it goes right after it.
    let below = (to.0, to.1 + 12.0);
    mouse(&mut m.app, PointerEventKind::Move, (from.0, from.1 + 20.0));
    mouse(&mut m.app, PointerEventKind::Move, below);
    m.app.advance(200);
    let top_of_4 = middle(&m.app, 4).1 - 16.0;
    let line = marker(&m).expect("a marker");
    assert!((line - top_of_4).abs() <= 1.0, "{line} at {top_of_4}");
    assert!(m.app.tree().contains("Lifted 1"), "the preview follows");
    mouse(&mut m.app, RELEASE, below);
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 2, 3, 1, 4]);
    assert_eq!(
        m.state.moves.get_untracked(),
        [Move {
            key: 1,
            before: Some(4)
        }]
    );
    assert_eq!(m.state.clicks.get_untracked(), 0, "a drag does not click");
    assert!(!m.app.tree().contains("Lifted"));
    assert_eq!(marker(&m), None);
    m.app.assert_idle();
}

#[test]
fn a_click_still_clicks_and_a_small_wobble_moves_nothing() {
    let mut m = app(4);
    let at = middle(&m.app, 2);
    mouse(&mut m.app, PointerEventKind::Move, at);
    mouse(&mut m.app, PRESS, at);
    mouse(&mut m.app, PointerEventKind::Move, (at.0 + 3.0, at.1 + 2.0));
    mouse(&mut m.app, RELEASE, (at.0 + 3.0, at.1 + 2.0));
    settle(&mut m.app);
    assert_eq!(m.state.clicks.get_untracked(), 1);
    assert!(m.state.moves.get_untracked().is_empty());
}

#[test]
fn refused_places_are_skipped_and_dropping_back_or_far_away_changes_nothing() {
    let mut m = app(4);
    // Row 0 cannot be picked up, and nothing may land above it.
    m.app.drag(middle(&m.app, 0), middle(&m.app, 3));
    assert!(m.state.moves.get_untracked().is_empty());
    let zero = middle(&m.app, 0);
    m.app.drag(middle(&m.app, 2), (zero.0, zero.1 - 14.0));
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 2, 1, 3], "just below the row that stays");

    // Back onto its own place.
    let at = middle(&m.app, 1);
    m.app.drag(at, (at.0, at.1 + 3.0 * 4.0));
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 2, 1, 3]);

    // Far to the side of the list.
    let from = middle(&m.app, 1);
    m.app.drag(from, (600.0, from.1 + 40.0));
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 2, 1, 3]);
    assert_eq!(m.state.moves.get_untracked().len(), 1);
}

#[test]
fn escape_leaves_the_row_where_it_was() {
    let mut m = app(5);
    let from = middle(&m.app, 1);
    mouse(&mut m.app, PointerEventKind::Move, from);
    mouse(&mut m.app, PRESS, from);
    mouse(&mut m.app, PointerEventKind::Move, (from.0, from.1 + 80.0));
    m.app.advance(100);
    assert!(marker(&m).is_some());
    m.app.key("Escape");
    mouse(&mut m.app, PointerEventKind::Move, (from.0, from.1 + 90.0));
    mouse(&mut m.app, RELEASE, (from.0, from.1 + 90.0));
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 1, 2, 3, 4]);
    assert_eq!(marker(&m), None);
    assert_eq!(m.state.clicks.get_untracked(), 0);
}

#[test]
fn holding_near_the_bottom_scrolls_and_reaches_rows_far_down() {
    let mut m = app(60);
    let from = middle(&m.app, 1);
    mouse(&mut m.app, PointerEventKind::Move, from);
    mouse(&mut m.app, PRESS, from);
    mouse(&mut m.app, PointerEventKind::Move, (from.0, 214.0));
    let list = m.app.find(test_id("list")).expect("list");
    for _ in 0..80 {
        m.app.advance(16);
    }
    let offset = m.app.ui().scroll_offset(list).expect("scrolls").y;
    assert!(offset > 400.0, "scrolled to {offset}");
    assert!(marker(&m).is_some());
    mouse(&mut m.app, RELEASE, (from.0, 214.0));
    settle(&mut m.app);
    let at = order(&m).iter().position(|&k| k == 1).expect("there");
    assert!(at > 12, "row 1 is now at {at}");
    // Edge scrolling ends with the drag.
    m.app.assert_idle();
}

#[test]
fn the_keyboard_picks_up_moves_and_puts_down() {
    let mut m = app(6);
    m.app.click(test_id("row-2"));
    settle(&mut m.app);
    assert_eq!(m.state.clicks.get_untracked(), 1);
    m.app.key("Ctrl+Shift+Space");
    m.app.advance(100);
    assert_eq!(
        m.state.clicks.get_untracked(),
        1,
        "picking up does not click"
    );
    let start = marker(&m).expect("a marker at the row");
    assert!(m.app.tree().contains("Lifted 2"));
    m.app.key("ArrowDown");
    m.app.key("ArrowDown");
    m.app.advance(100);
    let moved = marker(&m).expect("marker");
    assert!(moved > start + 40.0, "{start} to {moved}");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 1, 3, 2, 4, 5]);
    assert!(!m.app.tree().contains("Lifted"));
    // The keyboard is back on the row that moved.
    let focused = m.app.ui().focused().expect("focus");
    assert_eq!(m.app.ui().test_id(focused).as_deref(), Some("row-2"));
    m.app.assert_idle();

    // Escape puts it back.
    m.app.key("Ctrl+Shift+Space");
    m.app.key("ArrowUp");
    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 1, 3, 2, 4, 5]);
    let focused = m.app.ui().focused().expect("focus");
    assert_eq!(m.app.ui().test_id(focused).as_deref(), Some("row-2"));

    // One place at a time, straight away.
    m.app.key("Ctrl+Alt+ArrowUp");
    settle(&mut m.app);
    assert_eq!(order(&m), [0, 1, 2, 3, 4, 5]);
    m.app.key("Ctrl+Alt+ArrowUp");
    m.app.key("Ctrl+Alt+ArrowUp");
    settle(&mut m.app);
    assert_eq!(
        order(&m),
        [0, 2, 1, 3, 4, 5],
        "not above the row that stays"
    );
}

#[test]
fn a_finger_scrolls_the_list_and_drags_only_after_holding() {
    let mut m = app(20);
    let from = middle(&m.app, 3);
    m.app.swipe(from, (from.0, from.1 - 80.0), 100);
    settle(&mut m.app);
    m.app.advance(2000);
    let list = m.app.find(test_id("list")).expect("list");
    assert!(m.app.ui().scroll_offset(list).expect("scrolls").y > 40.0);
    assert!(m.state.moves.get_untracked().is_empty());
    m.app
        .ui_mut()
        .set_scroll_offset(list, mara_testing::Point::new(0.0, 0.0));
    m.app.advance(100);

    let from = middle(&m.app, 2);
    let to = middle(&m.app, 4);
    m.app.touch_down(0, from.0, from.1);
    m.app.advance(600);
    assert!(m.app.tree().contains("Lifted 2"), "held: it lifts");
    m.app.touch_move(0, to.0, to.1 + 12.0);
    m.app.advance(100);
    assert!(marker(&m).is_some());
    m.app.touch_up(0, to.0, to.1 + 12.0);
    settle(&mut m.app);
    assert_eq!(order(&m)[..6], [0, 1, 3, 4, 2, 5]);
    assert!(m.app.find(role_name(Role::MenuItem, "Rename")).is_none());
}

#[test]
fn a_finger_that_holds_and_lets_go_opens_the_context_menu() {
    let mut m = app(6);
    let at = middle(&m.app, 2);
    m.app.long_press(at);
    settle(&mut m.app);
    assert!(m.app.find(role_name(Role::MenuItem, "Rename")).is_some());
    assert!(m.state.moves.get_untracked().is_empty());
    assert!(!m.app.tree().contains("Lifted"));
    m.app.key("Escape");
    settle(&mut m.app);

    // A row that cannot move still gets its menu.
    let at = middle(&m.app, 0);
    m.app.long_press(at);
    settle(&mut m.app);
    assert!(m.app.find(role_name(Role::MenuItem, "Rename")).is_some());
}

#[test]
fn rtl_drag_preview_stays_beside_the_pointer_on_the_reading_end() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(440.0, 260.0), move |cx| {
            let (s, view) = list(cx, 5);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (s, view.direction(dir))
        });
        let from = middle(&m.app, 1);
        let to = middle(&m.app, 3);
        let below = (to.0, to.1 + 12.0);
        mouse(&mut m.app, PRESS, from);
        mouse(&mut m.app, PointerEventKind::Move, below);
        m.app.advance(200);
        let id = m.app.find("Lifted 1").expect("preview label");
        let preview = m.app.ui().bounds(id).expect("preview bounds");
        assert!(
            if rtl {
                preview.right() < below.0
            } else {
                preview.x > below.0
            },
            "{preview:?} versus {below:?}"
        );
        mouse(&mut m.app, RELEASE, below);
        assert_eq!(order(&m), [0, 2, 3, 1, 4]);
    }
}
