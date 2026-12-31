//! Scroll containers that come to rest on their items. The test app compares
//! every partial repaint with a full one.

use mara_scene::host::WindowContent;
use mara_testing::{TestApp, test_id};
use mara_types::{
    Modifiers, PointerEvent, PointerEventKind, PointerId, PointerType, WheelDelta, WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};

fn node(app: &TestApp, id: &str) -> NodeId {
    app.ui()
        .find(id)
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()))
}

fn at(app: &TestApp) -> f32 {
    app.ui().scroll_offset(node(app, "list")).expect("node").y
}

fn top(app: &TestApp, id: &str) -> f32 {
    app.ui().bounds(node(app, id)).expect("mounted").y
}

fn build(view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder().size(300.0, 300.0).build(view)
}

fn item(i: usize, height: f32, align: SnapAlign) -> Element {
    row()
        .height(height)
        .shrink(0.0)
        .bg(Color::hex([0xb74546, 0x2f6091, 0x55834d][i % 3]))
        .test_id(format!("item-{i}"))
        .snap_to(align)
}

/// A 100 by 200 list, by default of ten items of 150: 1300 to scroll.
fn list(snap: Snap, align: SnapAlign) -> Element {
    frame(snap).children((0..10).map(move |i| item(i, 150.0, align)))
}

fn frame(snap: Snap) -> Element {
    column()
        .width(100.0)
        .height(200.0)
        .overflow_y(Overflow::Scroll)
        .scroll_snap(snap)
        .test_id("list")
}

fn page(snap: Snap, align: SnapAlign) -> TestApp {
    let mut app = build(move |_| column().align(Align::Start).child(list(snap, align)));
    app.move_to(50.0, 100.0);
    app
}

fn wheel(app: &mut TestApp, delta: WheelDelta) {
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Wheel(delta),
        PointerType::Mouse,
        Point::new(50.0, 100.0),
        Modifiers::NONE,
    )));
    app.render();
}

fn notch(app: &mut TestApp, lines: f32) {
    wheel(app, WheelDelta::Lines(0.0, lines));
}

fn pad(app: &mut TestApp, pixels: f32) {
    wheel(app, WheelDelta::Pixels(0.0, pixels));
}

#[test]
fn a_wheel_notch_goes_to_the_next_item_and_back() {
    for (align, stops) in [
        (SnapAlign::Start, [0.0, 150.0, 300.0]),
        // An item in the middle has 25 of its neighbors on each side.
        (SnapAlign::Center, [0.0, 125.0, 275.0]),
        (SnapAlign::End, [0.0, 100.0, 250.0]),
    ] {
        let mut app = page(Snap::Always, align);
        assert_eq!(at(&app), stops[0], "{align:?}");
        notch(&mut app, -1.0);
        assert_eq!(at(&app), 0.0, "it glides");
        app.advance(500);
        assert_eq!(at(&app), stops[1], "{align:?}");
        // Two notches in a row are two items.
        notch(&mut app, 1.0);
        notch(&mut app, -1.0);
        notch(&mut app, -1.0);
        app.advance(500);
        assert_eq!(at(&app), stops[2], "{align:?}");
        app.advance(2000);
        app.assert_idle();
    }
}

#[test]
fn items_meet_the_view_inside_its_padding() {
    let mut app = build(|_| {
        column().align(Align::Start).child(
            list(Snap::Always, SnapAlign::Start)
                .padding((20.0, 0.0))
                .border(2.0, Color::BLACK),
        )
    });
    app.move_to(50.0, 100.0);
    notch(&mut app, -1.0);
    app.advance(500);
    assert_eq!(top(&app, "item-1"), 22.0);
}

#[test]
fn a_touchpad_moves_freely_and_settles_when_it_stops() {
    let mut app = page(Snap::Always, SnapAlign::Start);
    for _ in 0..9 {
        pad(&mut app, -10.0);
        app.advance(16);
    }
    assert_eq!(at(&app), 90.0, "it follows the fingers");
    app.advance(100);
    assert_eq!(at(&app), 90.0, "they may go on");
    app.advance(600);
    assert_eq!(at(&app), 150.0);
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn near_leaves_the_places_that_are_far_from_items() {
    let mut app = build(|_| {
        column().align(Align::Start).child(
            frame(Snap::Near)
                .child(item(0, 100.0, SnapAlign::Start))
                .child(row().height(600.0).shrink(0.0))
                .child(item(1, 400.0, SnapAlign::Start)),
        )
    });
    app.move_to(50.0, 100.0);
    pad(&mut app, -30.0);
    app.advance(800);
    assert_eq!(at(&app), 0.0, "near the first");
    pad(&mut app, -300.0);
    app.advance(800);
    assert_eq!(at(&app), 300.0, "near none");
    pad(&mut app, -340.0);
    app.advance(800);
    assert_eq!(at(&app), 700.0, "near the second");
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn a_finger_lets_go_onto_an_item() {
    let mut app = page(Snap::Always, SnapAlign::Start);
    // Slowly, with a rest at the end: no momentum.
    app.touch_down(0, 50.0, 190.0);
    app.touch_move(0, 50.0, 182.0);
    app.touch_move(0, 50.0, 82.0);
    app.advance(400);
    let held = at(&app);
    assert!((90.0..=108.0).contains(&held), "held where it is: {held}");
    app.touch_up(0, 50.0, 82.0);
    app.advance(600);
    assert_eq!(at(&app), 150.0);

    // A flick ends on an item and does not turn around on its way.
    app.touch_down(0, 50.0, 190.0);
    for i in 1..=8 {
        app.advance(8);
        app.touch_move(0, 50.0, 190.0 - 15.0 * i as f32);
    }
    app.touch_up(0, 50.0, 70.0);
    let mut last = at(&app);
    for _ in 0..200 {
        app.advance(16);
        assert!(at(&app) >= last - 0.01, "{last} then {}", at(&app));
        last = at(&app);
    }
    assert!(last > 300.0 && last % 150.0 == 0.0, "{last}");
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn keys_and_the_scrollbar_end_on_items() {
    let mut app = page(Snap::Always, SnapAlign::Start);
    let press = |app: &mut TestApp, key: &str, expected: f32| {
        app.key(key);
        app.advance(600);
        assert_eq!(at(app), expected, "after {key}");
    };
    press(&mut app, "ArrowDown", 150.0);
    press(&mut app, "PageDown", 300.0);
    press(&mut app, "End", 1300.0);
    press(&mut app, "ArrowDown", 1300.0);
    press(&mut app, "ArrowUp", 1200.0);
    press(&mut app, "Home", 0.0);

    // The thumb follows the pointer, and settles once it is let go.
    app.move_to(95.0, 10.0);
    let press = |kind| {
        WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            Point::new(95.0, 10.0),
            Modifiers::NONE,
        ))
    };
    let button = mara_types::PointerButton::Primary;
    app.window_event(press(PointerEventKind::Down(button)));
    app.move_to(95.0, 24.0);
    app.advance(1000);
    let held = at(&app);
    assert!(held % 150.0 > 1.0, "between items while held: {held}");
    app.window_event(press(PointerEventKind::Up(button)));
    app.advance(600);
    assert_eq!(at(&app) % 150.0, 0.0);
    assert!((at(&app) - held).abs() <= 75.0);

    // Beside the thumb: about a page.
    let before = at(&app);
    app.click_at(95.0, 190.0);
    app.advance(600);
    assert_eq!(at(&app), before + 150.0);
}

#[test]
fn the_program_scrolls_to_items_too() {
    let mut handle = None;
    let mut app = build(|cx| {
        let scroll = cx.scroll_handle();
        handle = Some(scroll);
        column()
            .align(Align::Start)
            .child(list(Snap::Always, SnapAlign::Start).scroll_handle(scroll))
    });
    let scroll = handle.expect("built");
    scroll.scroll_to(Point::new(0.0, 400.0));
    app.advance(600);
    assert_eq!(at(&app), 450.0, "the nearest");
    scroll.scroll_by(Point::new(0.0, 10.0));
    app.advance(600);
    assert_eq!(at(&app), 600.0, "a step gets on");
    scroll.jump_to(Point::new(0.0, 160.0));
    app.advance(1);
    assert_eq!(at(&app), 150.0, "without a glide");
    scroll.to_end();
    app.advance(600);
    assert_eq!(at(&app), 1300.0);
}

#[test]
fn less_motion_arrives_at_once() {
    let mut app = TestApp::builder()
        .size(300.0, 300.0)
        .reduced_motion(true)
        .build(|_| {
            column()
                .align(Align::Start)
                .child(list(Snap::Always, SnapAlign::Start))
        });
    notch(&mut app, -1.0);
    assert_eq!(at(&app), 150.0);
    app.touch_down(0, 50.0, 190.0);
    for i in 1..=8 {
        app.advance(8);
        app.touch_move(0, 50.0, 190.0 - 15.0 * i as f32);
    }
    app.touch_up(0, 50.0, 70.0);
    app.advance(1);
    assert!(at(&app) > 150.0 && at(&app) % 150.0 == 0.0, "{}", at(&app));
}

#[test]
fn an_item_larger_than_the_view_is_read_to_its_end() {
    let mut app = build(|_| {
        column().align(Align::Start).child(
            frame(Snap::Always)
                .child(item(0, 400.0, SnapAlign::Start))
                .child(item(1, 200.0, SnapAlign::Start)),
        )
    });
    app.move_to(50.0, 100.0);
    pad(&mut app, -120.0);
    app.advance(800);
    assert_eq!(at(&app), 120.0, "inside it, everything can be read");
    pad(&mut app, -100.0);
    app.advance(800);
    assert_eq!(at(&app), 200.0, "its end");
    notch(&mut app, -1.0);
    app.advance(800);
    assert_eq!(at(&app), 400.0);
}

#[test]
fn it_stays_on_its_item_when_sizes_change_and_when_it_goes() {
    let mut signals = None;
    let mut app = build(|cx| {
        let height = cx.signal(150.0_f32);
        let items = cx.signal((0..10_usize).collect::<Vec<_>>());
        signals = Some((height, items));
        column()
            .align(Align::Start)
            .child(frame(Snap::Always).child(each(
                items,
                |i| *i,
                move |_, i| {
                    let i = i.get_untracked();
                    item(i, 150.0, SnapAlign::Start).height_rx(height)
                },
            )))
    });
    let (height, items) = signals.expect("built");
    app.move_to(50.0, 100.0);
    notch(&mut app, -1.0);
    notch(&mut app, -1.0);
    app.advance(500);
    assert_eq!(top(&app, "item-2"), 0.0);
    height.set(180.0);
    app.render();
    assert_eq!((at(&app), top(&app, "item-2")), (360.0, 0.0));
    // One above goes.
    items.update(|items| items.retain(|i| *i != 0));
    app.render();
    assert_eq!((at(&app), top(&app, "item-2")), (180.0, 0.0));
    // The one it rests on goes.
    items.update(|items| items.retain(|i| *i != 2));
    app.advance(800);
    assert_eq!((at(&app), top(&app, "item-3")), (180.0, 0.0));
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn snapping_can_be_switched_and_moved() {
    let mut signals = None;
    let mut app = build(|cx| {
        let snap = cx.signal(None);
        let align = cx.signal(SnapAlign::Start);
        signals = Some((snap, align));
        column().align(Align::Start).child(
            frame(Snap::Always)
                .scroll_snap_rx(snap)
                .children((0..10).map(|i| item(i, 150.0, SnapAlign::Start).snap_to_rx(align))),
        )
    });
    let (snap, align) = signals.expect("built");
    pad(&mut app, -170.0);
    app.advance(800);
    assert_eq!(at(&app), 170.0, "off");
    snap.set(Some(Snap::Always));
    app.advance(800);
    assert_eq!(at(&app), 150.0);
    align.set(SnapAlign::End);
    app.advance(800);
    assert_eq!(at(&app), 100.0, "the same item, at the other end");
    snap.set(None);
    pad(&mut app, -7.0);
    app.advance(800);
    assert_eq!(at(&app), 107.0);
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn an_inner_container_hands_on_steps_that_lead_to_no_item() {
    let mut app = build(|_| {
        column()
            .width(200.0)
            .height(250.0)
            .overflow_y(Overflow::Scroll)
            .test_id("outer")
            .child(frame(Snap::Always).shrink(0.0).children([
                item(0, 200.0, SnapAlign::Start),
                item(1, 200.0, SnapAlign::Start),
            ]))
            .child(row().height(400.0).shrink(0.0))
    });
    app.move_to(50.0, 100.0);
    notch(&mut app, -1.0);
    app.advance(500);
    let outer = |app: &TestApp| app.ui().scroll_offset(node(app, "outer")).expect("node").y;
    assert_eq!((at(&app), outer(&app)), (200.0, 0.0));
    notch(&mut app, -1.0);
    app.advance(500);
    assert_eq!((at(&app), outer(&app)), (200.0, 48.0));
}

/// Rows of 40, 60 and 80, guessed as 50.
fn rows(snap: Snap, align: SnapAlign, count: usize) -> (TestApp, ScrollHandle) {
    let mut handle = None;
    let app = build(|cx| {
        let scroll = cx.scroll_handle();
        handle = Some(scroll);
        let data = cx.signal((0..count).collect::<Vec<_>>());
        column().align(Align::Start).child(
            virtual_list(
                data,
                50.0,
                |i| *i,
                move |_, i| {
                    let i = i.get_untracked();
                    item(i, 40.0 + 20.0 * (i % 3) as f32, align)
                },
            )
            .width(100.0)
            .height(200.0)
            .scroll_snap(snap)
            .scroll_handle(scroll)
            .test_id("list"),
        )
    });
    (app, handle.expect("built"))
}

/// The row whose top edge is at `y`, if there is one.
fn row_at(app: &TestApp, y: f32) -> Option<usize> {
    (0..100_000).find(|i| {
        app.ui()
            .find(&format!("item-{i}"))
            .and_then(|node| app.ui().bounds(node))
            .is_some_and(|b| (b.y - y).abs() < 0.01)
    })
}

#[test]
fn a_virtual_list_snaps_to_rows_it_has_not_measured() {
    let (mut app, scroll) = rows(Snap::Always, SnapAlign::Start, 100);
    app.move_to(50.0, 100.0);
    notch(&mut app, -1.0);
    app.advance(500);
    assert_eq!(row_at(&app, 0.0), Some(1), "40 is nearest to 48");
    for _ in 0..12 {
        notch(&mut app, -3.0);
        app.advance(16);
    }
    app.advance(800);
    let reached = row_at(&app, 0.0);
    assert!(reached.is_some_and(|row| row > 20), "{reached:?}");
    pad(&mut app, -33.0);
    app.advance(900);
    assert!(row_at(&app, 0.0) > reached, "it settles on a later row");

    scroll.scroll_to_index_aligned(60, RowAlign::Center);
    app.advance(900);
    assert_eq!(row_at(&app, 0.0), Some(60), "where its items are aligned");
    scroll.to_end();
    app.advance(900);
    assert_eq!(top(&app, "item-99"), 200.0 - 40.0);
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn a_virtual_list_of_centered_rows_puts_them_in_the_middle() {
    let (mut app, _) = rows(Snap::Always, SnapAlign::Center, 100_000);
    app.move_to(50.0, 100.0);
    for _ in 0..5 {
        pad(&mut app, -91.0);
        app.advance(16);
    }
    app.advance(900);
    let middle = (0..60).find(|i| {
        app.ui()
            .find(&format!("item-{i}"))
            .and_then(|node| app.ui().bounds(node))
            .is_some_and(|b| (b.y + b.height / 2.0 - 100.0).abs() < 0.6)
    });
    assert!(middle.is_some_and(|row| row > 5), "{middle:?}");
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn focus_and_reveal_show_the_element_even_between_items() {
    let mut app = build(|_| {
        column()
            .align(Align::Start)
            .child(frame(Snap::Always).children((0..3).map(|i| {
                item(i, 400.0, SnapAlign::Start).align(Align::End).child(
                    row()
                        .size(20.0)
                        .focusable(true)
                        .test_id(format!("button-{i}")),
                )
            })))
    });
    app.key("Tab");
    app.advance(600);
    let shown = |app: &TestApp, id: &str| (0.0..=180.0).contains(&top(app, id));
    assert!(shown(&app, "button-0"), "{}", top(&app, "button-0"));
    app.key("Tab");
    app.advance(600);
    assert!(shown(&app, "button-1"), "{}", top(&app, "button-1"));
    app.click(test_id("button-1"));
    app.advance(2000);
    app.assert_idle();
}
