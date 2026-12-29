//! Fingers, pens and touchpads, with synthetic events. No test here says how a
//! real finger on real glass feels.

use mara_scene::host::WindowContent;
use mara_testing::{TestApp, test_id};
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WheelDelta,
    WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Count = Rc<Cell<u32>>;

fn node(app: &TestApp, id: &str) -> NodeId {
    app.ui()
        .find(id)
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()))
}

fn offset(app: &TestApp, id: &str) -> Point {
    app.ui().scroll_offset(node(app, id)).expect("node")
}

fn bounds(app: &TestApp, id: &str) -> Rect {
    app.ui().bounds(node(app, id)).expect("mounted")
}

fn red(app: &mut TestApp, id: &str) -> bool {
    let b = bounds(app, id);
    let at = app.render().rgb_at(b.x as u32 + 2, b.y as u32 + 2);
    at == [255, 0, 0]
}

fn build(view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder().size(300.0, 300.0).build(view)
}

/// A 100 by 200 list of 50 rows of 20 pixels, which count their clicks.
fn list(clicks: Count) -> TestApp {
    build(move |_| {
        column().align(Align::Start).child(
            column()
                .width(100.0)
                .height(200.0)
                .overflow(Overflow::Scroll)
                .test_id("list")
                .children((0..50).map(|i| {
                    let clicks = clicks.clone();
                    row()
                        .height(20.0)
                        .shrink(0.0)
                        .test_id(format!("line-{i}"))
                        .on_click(move || clicks.set(clicks.get() + 1))
                        .child(format!("Line {i}"))
                })),
        )
    })
}

/// One finger moving evenly, a sample every 8 ms.
fn drag(app: &mut TestApp, from: (f32, f32), to: (f32, f32), steps: u32) {
    app.touch_down(0, from.0, from.1);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        app.advance(8);
        app.touch_move(
            0,
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
        );
    }
}

fn button(clicks: Count) -> Element {
    row()
        .width(80.0)
        .height(40.0)
        .test_id("button")
        .hover(|s| s.bg(Color::rgb8(0, 0, 255)))
        .active(|s| s.bg(Color::rgb8(255, 0, 0)))
        .on_click(move || clicks.set(clicks.get() + 1))
}

#[test]
fn a_tap_clicks_once_and_leaves_nothing_hovered() {
    let clicks = Count::default();
    let c = clicks.clone();
    let mut app = build(move |_| column().align(Align::Start).child(button(c)));
    app.tap(test_id("button"));
    assert_eq!(clicks.get(), 1);
    app.advance(500);
    let at = app.render().rgb_at(2, 2);
    assert_eq!(
        at,
        [255, 255, 255],
        "neither hovered nor pressed after a tap"
    );
    app.assert_idle();
}

#[test]
fn a_press_looks_pressed_until_the_finger_lifts() {
    let mut app = build(|_| column().align(Align::Start).child(button(Count::default())));
    app.touch_down(0, 10.0, 10.0);
    assert!(red(&mut app, "button"));
    app.touch_cancel(0, 10.0, 10.0);
    assert!(!red(&mut app, "button"));
}

#[test]
fn what_the_system_cancels_does_not_click() {
    let clicks = Count::default();
    let c = clicks.clone();
    let mut app = build(move |_| column().align(Align::Start).child(button(c)));
    app.touch_down(0, 10.0, 10.0);
    app.touch_cancel(0, 10.0, 10.0);
    app.touch_up(0, 10.0, 10.0);
    assert_eq!(clicks.get(), 0);
    app.advance(1000);
    app.assert_idle();
}

#[test]
fn a_drag_keeps_the_content_under_the_finger_and_does_not_click() {
    let clicks = Count::default();
    let mut app = list(clicks.clone());
    app.touch_down(0, 50.0, 150.0);
    app.advance(8);
    app.touch_move(0, 50.0, 145.0);
    assert_eq!(offset(&app, "list").y, 0.0, "a wobble is not a scroll");
    app.touch_move(0, 50.0, 110.0);
    // 40 down, less the 8 it took to tell a drag from a tap.
    assert_eq!(offset(&app, "list").y, 32.0);
    app.touch_move(0, 50.0, 90.0);
    assert_eq!(offset(&app, "list").y, 52.0);
    // And back with it.
    app.touch_move(0, 50.0, 120.0);
    assert_eq!(offset(&app, "list").y, 22.0);
    // A finger that rests before it lifts leaves the list where it is.
    app.advance(200);
    app.touch_up(0, 50.0, 120.0);
    app.advance(1000);
    assert_eq!(offset(&app, "list").y, 22.0);
    assert_eq!(clicks.get(), 0);
}

#[test]
fn a_scrolling_finger_does_not_flash_what_it_lands_on() {
    let mut app = build(|_| {
        column().align(Align::Start).child(
            column()
                .height(100.0)
                .width(100.0)
                .overflow(Overflow::Scroll)
                .child(button(Count::default()).shrink(0.0))
                .child(column().height(300.0).shrink(0.0)),
        )
    });
    app.touch_down(0, 10.0, 30.0);
    assert!(!red(&mut app, "button"), "not yet: it may scroll");
    app.advance(120);
    assert!(red(&mut app, "button"), "held still, so it is a press");
    app.touch_move(0, 10.0, 5.0);
    assert!(!red(&mut app, "button"), "it scrolls after all");
    app.touch_up(0, 10.0, 5.0);
}

#[test]
fn a_flick_glides_on_slows_down_and_stops() {
    let mut app = list(Count::default());
    drag(&mut app, (50.0, 190.0), (50.0, 110.0), 5);
    app.touch_up(0, 50.0, 110.0);
    let released = offset(&app, "list").y;
    assert_eq!(released, 72.0);
    app.advance(100);
    let first = offset(&app, "list").y - released;
    app.advance(100);
    let second = offset(&app, "list").y - released - first;
    assert!(first > 100.0, "2000 px/s carries on: {first}");
    assert!(second > 20.0 && second < first, "{first} then {second}");
    app.advance(3000);
    let rest = offset(&app, "list").y;
    app.advance(500);
    assert_eq!(offset(&app, "list").y, rest);
    app.assert_idle();
}

#[test]
fn a_fling_goes_as_far_at_any_frame_rate() {
    let run = |frame: u64| {
        let mut app = list(Count::default());
        drag(&mut app, (50.0, 190.0), (50.0, 150.0), 5);
        app.touch_up(0, 50.0, 150.0);
        for _ in 0..(400 / frame) {
            app.advance(frame);
        }
        offset(&app, "list").y
    };
    let (slow, fast) = (run(50), run(5));
    assert!(slow > 100.0 && slow < 700.0, "{slow}");
    assert!((slow - fast).abs() < 0.5, "{slow} against {fast}");
}

#[test]
fn a_fling_stops_cleanly_at_the_end() {
    let mut app = list(Count::default());
    app.swipe(Point::new(50.0, 190.0), Point::new(50.0, 10.0), 40);
    app.advance(2000);
    assert_eq!(offset(&app, "list").y, 800.0);
    app.assert_idle();
}

#[test]
fn touching_a_fling_stops_it_without_clicking() {
    let clicks = Count::default();
    let mut app = list(clicks.clone());
    drag(&mut app, (50.0, 190.0), (50.0, 110.0), 5);
    app.touch_up(0, 50.0, 110.0);
    app.advance(50);
    app.touch_down(0, 50.0, 100.0);
    let caught = offset(&app, "list").y;
    app.advance(200);
    app.touch_up(0, 50.0, 100.0);
    app.advance(500);
    assert_eq!(offset(&app, "list").y, caught);
    assert_eq!(clicks.get(), 0);
    // The next tap is an ordinary one.
    app.tap(Point::new(50.0, 100.0));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_long_press_opens_the_context_menu_and_does_not_click() {
    let (clicks, menus) = (Count::default(), Count::default());
    let (c, m) = (clicks.clone(), menus.clone());
    let mut app = build(move |_| {
        column()
            .align(Align::Start)
            .child(button(c).on_pointer_down(move |e| {
                if e.button() == Some(PointerButton::Secondary) {
                    e.stop_propagation();
                    m.set(m.get() + 1);
                }
            }))
    });
    app.touch_down(0, 10.0, 10.0);
    app.advance(400);
    assert_eq!(menus.get(), 0, "not yet");
    app.advance(150);
    assert_eq!(menus.get(), 1);
    app.touch_up(0, 10.0, 10.0);
    assert_eq!(clicks.get(), 0);
}

#[test]
fn a_long_press_handler_comes_before_the_context_menu() {
    let (held, menus) = (Count::default(), Count::default());
    let (h, m) = (held.clone(), menus.clone());
    let mut app = build(move |_| {
        column().align(Align::Start).child(
            button(Count::default())
                .on_long_press(move |_| h.set(h.get() + 1))
                .on_pointer_down(move |e| {
                    if e.button() == Some(PointerButton::Secondary) {
                        m.set(m.get() + 1);
                    }
                }),
        )
    });
    app.long_press(test_id("button"));
    assert_eq!((held.get(), menus.get()), (1, 0));
}

#[test]
fn a_finger_that_moves_is_no_long_press() {
    let held = Count::default();
    let h = held.clone();
    let mut app = build(move |_| {
        column()
            .align(Align::Start)
            .child(button(Count::default()).on_long_press(move |_| h.set(h.get() + 1)))
    });
    app.touch_down(0, 10.0, 10.0);
    app.touch_move(0, 30.0, 10.0);
    app.advance(800);
    app.touch_up(0, 30.0, 10.0);
    assert_eq!(held.get(), 0);
}

#[test]
fn a_long_press_on_text_selects_the_word_and_a_drag_scrolls_past_it() {
    let mut app = build(|_| {
        column().selectable().align(Align::Start).child(
            column()
                .width(200.0)
                .height(60.0)
                .overflow(Overflow::Scroll)
                .test_id("page")
                .child(text("hello wide world").test_id("words"))
                .children((0..20).map(|i| text(format!("line {i}")))),
        )
    });
    let words = bounds(&app, "words");
    app.long_press(Point::new(words.x + 5.0, words.y + 8.0));
    assert_eq!(app.ui_mut().selected_text().unwrap_or_default(), "hello");

    drag(&mut app, (40.0, 50.0), (40.0, 10.0), 4);
    app.advance(200);
    app.touch_up(0, 40.0, 10.0);
    assert_eq!(offset(&app, "page").y, 32.0, "scrolled, not selected");
    assert_eq!(app.ui_mut().selected_text().unwrap_or_default(), "hello");
}

/// A 200 square that both axes can scroll, with a box inside it.
fn pad(inner: impl FnOnce() -> Element) -> TestApp {
    build(move |_| {
        column().align(Align::Start).child(
            column()
                .width(200.0)
                .height(200.0)
                .overflow(Overflow::Scroll)
                .align(Align::Start)
                .test_id("pad")
                .child(
                    column()
                        .width(600.0)
                        .height(600.0)
                        .shrink(0.0)
                        .align(Align::Start)
                        .child(inner()),
                ),
        )
    })
}

#[test]
fn a_captured_finger_stays_unless_its_element_shares_it() {
    let moves = Rc::new(RefCell::new((0, 0)));
    let make = |action: Option<TouchAction>, moves: Rc<RefCell<(u32, u32)>>| {
        move || {
            let cancel = moves.clone();
            let mut handle = column()
                .width(200.0)
                .height(200.0)
                .test_id("handle")
                .on_pointer_down(|e| e.capture_pointer())
                .on_pointer_move(move |_| moves.borrow_mut().0 += 1)
                .on_pointer_cancel(move |_| cancel.borrow_mut().1 += 1);
            if let Some(action) = action {
                handle = handle.touch_action(action);
            }
            handle
        }
    };

    let mut app = pad(make(None, moves.clone()));
    drag(&mut app, (100.0, 150.0), (100.0, 50.0), 4);
    app.touch_up(0, 100.0, 50.0);
    assert_eq!(offset(&app, "pad").y, 0.0);
    assert_eq!(*moves.borrow(), (4, 0));

    moves.replace((0, 0));
    let mut app = pad(make(Some(TouchAction::PanY), moves.clone()));
    drag(&mut app, (100.0, 150.0), (100.0, 50.0), 4);
    app.touch_up(0, 100.0, 50.0);
    assert!(offset(&app, "pad").y > 0.0, "up and down scrolls the page");
    assert_eq!(moves.borrow().1, 1, "and the element is told");

    moves.replace((0, 0));
    let mut app = pad(make(Some(TouchAction::PanY), moves.clone()));
    drag(&mut app, (150.0, 100.0), (50.0, 100.0), 4);
    app.touch_up(0, 50.0, 100.0);
    assert_eq!(offset(&app, "pad"), Point::ZERO);
    assert_eq!(*moves.borrow(), (4, 0), "sideways is the element's");
}

#[test]
fn a_mostly_straight_drag_stays_on_its_axis() {
    let mut app = pad(column);
    drag(&mut app, (150.0, 150.0), (130.0, 70.0), 8);
    app.advance(200);
    app.touch_up(0, 130.0, 70.0);
    let at = offset(&app, "pad");
    assert_eq!(at.x, 0.0, "locked upright: {at:?}");
    assert!(at.y > 60.0);

    // A slanted one moves both.
    let mut app = pad(column);
    drag(&mut app, (150.0, 150.0), (90.0, 90.0), 8);
    app.advance(200);
    app.touch_up(0, 90.0, 90.0);
    let at = offset(&app, "pad");
    assert!(at.x > 40.0 && (at.x - at.y).abs() < 0.01, "{at:?}");
}

fn zoomable(zoom: Rc<Cell<f32>>) -> Element {
    column()
        .width(200.0)
        .height(200.0)
        .test_id("zoom")
        .on_pinch(move |e| zoom.set(zoom.get() * e.pinch_scale()))
}

#[test]
fn two_fingers_pinch_what_listens() {
    let zoom = Rc::new(Cell::new(1.0));
    let z = zoom.clone();
    let mut app = build(move |_| column().align(Align::Start).child(zoomable(z)));
    app.touch_down(0, 80.0, 100.0);
    app.touch_down(1, 120.0, 100.0);
    for i in 1..=4 {
        app.touch_move(0, 80.0 - 5.0 * i as f32, 100.0);
        app.touch_move(1, 120.0 + 5.0 * i as f32, 100.0);
    }
    assert!((zoom.get() - 2.0).abs() < 0.001, "{}", zoom.get());
    app.touch_up(1, 140.0, 100.0);
    app.touch_up(0, 60.0, 100.0);
    app.advance(1000);
    app.assert_idle();
}

#[test]
fn two_fingers_scroll_where_nothing_zooms() {
    let clicks = Count::default();
    let mut app = list(clicks.clone());
    app.touch_down(0, 30.0, 150.0);
    app.touch_down(1, 70.0, 150.0);
    app.touch_move(0, 30.0, 110.0);
    app.touch_move(1, 70.0, 110.0);
    assert_eq!(offset(&app, "list").y, 40.0);
    app.touch_up(1, 70.0, 110.0);
    // The finger that stays goes on scrolling and never clicks.
    app.touch_move(0, 30.0, 80.0);
    assert!(offset(&app, "list").y > 40.0);
    app.advance(200);
    app.touch_up(0, 30.0, 80.0);
    assert_eq!(clicks.get(), 0);
}

fn wheel(app: &mut TestApp, delta: WheelDelta, modifiers: Modifiers) {
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Wheel(delta),
        PointerType::Mouse,
        Point::new(100.0, 100.0),
        modifiers,
    )));
    app.render();
}

#[test]
fn ctrl_wheel_pinches_only_what_listens() {
    let control = Modifiers {
        control: true,
        ..Modifiers::NONE
    };
    let zoom = Rc::new(Cell::new(1.0));
    let z = zoom.clone();
    let mut app = build(move |_| column().align(Align::Start).child(zoomable(z)));
    wheel(&mut app, WheelDelta::Lines(0.0, 1.0), control);
    assert!((zoom.get() - 1.1).abs() < 0.001, "{}", zoom.get());

    let mut app = pad(column);
    wheel(&mut app, WheelDelta::Pixels(0.0, -20.0), control);
    assert_eq!(offset(&app, "pad").y, 20.0);
}

#[test]
fn a_touchpad_is_followed_exactly_and_holds_its_axis() {
    let mut app = pad(column);
    app.move_to(100.0, 100.0);
    // Mostly upright, with the sideways noise a hand makes.
    wheel(&mut app, WheelDelta::Pixels(-1.0, -10.0), Modifiers::NONE);
    wheel(&mut app, WheelDelta::Pixels(-2.0, -10.0), Modifiers::NONE);
    assert_eq!(offset(&app, "pad"), Point::new(0.0, 20.0));
    // Parts of a notch, as Windows sends them, do not glide either.
    app.advance(500);
    wheel(&mut app, WheelDelta::Lines(0.0, -0.25), Modifiers::NONE);
    assert_eq!(offset(&app, "pad").y, 32.0);
    app.advance(500);
    assert_eq!(
        offset(&app, "pad").y,
        32.0,
        "the system brings the momentum"
    );
    // A new, slanted movement goes both ways at once.
    wheel(&mut app, WheelDelta::Pixels(-10.0, -10.0), Modifiers::NONE);
    assert_eq!(offset(&app, "pad"), Point::new(10.0, 42.0));
}

#[test]
fn a_small_control_is_reached_from_beside_by_a_finger_only() {
    let clicks = Count::default();
    let c = clicks.clone();
    let mut app = build(move |_| {
        column().align(Align::Start).padding(40.0).child(
            column()
                .width(16.0)
                .height(16.0)
                .on_click(move || c.set(c.get() + 1)),
        )
    });
    app.click_at(62.0, 48.0);
    assert_eq!(clicks.get(), 0);
    app.tap(Point::new(62.0, 48.0));
    assert_eq!(clicks.get(), 1);
    // Not from anywhere.
    app.tap(Point::new(120.0, 48.0));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_pen_hovers_in_the_air_and_scrolls_on_the_glass() {
    let mut app = list(Count::default());
    let pen = |app: &mut TestApp, kind, y: f32| {
        let mut event = PointerEvent::new(
            PointerId(7),
            kind,
            PointerType::Pen,
            Point::new(50.0, y),
            Modifiers::NONE,
        );
        event.pressure = Some(0.5);
        app.ui_mut().handle(WindowEvent::Pointer(event));
        app.render();
    };
    pen(&mut app, PointerEventKind::Move, 150.0);
    assert_eq!(offset(&app, "list").y, 0.0);
    pen(
        &mut app,
        PointerEventKind::Down(PointerButton::Primary),
        150.0,
    );
    pen(&mut app, PointerEventKind::Move, 100.0);
    pen(
        &mut app,
        PointerEventKind::Up(PointerButton::Primary),
        100.0,
    );
    assert_eq!(offset(&app, "list").y, 42.0);
}

/// Reordering lists: a swipe scrolls, a long press picks the row up.
#[test]
fn a_row_picked_up_by_long_press_is_dragged_without_scrolling() {
    let moves = Count::default();
    let m = moves.clone();
    let mut app = pad(move || {
        column()
            .width(200.0)
            .height(200.0)
            .on_long_press(|e| e.capture_pointer())
            .on_pointer_move(move |_| m.set(m.get() + 1))
    });
    app.touch_down(0, 100.0, 150.0);
    app.advance(600);
    for i in 1..=4 {
        app.touch_move(0, 100.0, 150.0 - 25.0 * i as f32);
    }
    app.touch_up(0, 100.0, 50.0);
    assert_eq!(offset(&app, "pad"), Point::ZERO);
    assert_eq!(moves.get(), 4);
}

/// UI zoom driven by a pinch changes the pixels under the fingers as they
/// move.
#[test]
fn a_pinch_can_zoom_the_whole_interface() {
    let zoom = Rc::new(Cell::new(1.0_f32));
    let z = zoom.clone();
    let mut app = build(move |_| {
        column().width(300.0).height(300.0).on_pinch(move |e| {
            z.set(z.get() * e.pinch_scale());
            mara_ui::set_zoom(z.get());
        })
    });
    app.touch_down(0, 80.0, 100.0);
    app.touch_down(1, 120.0, 100.0);
    for i in 1..=4 {
        app.touch_move(0, 80.0 - 5.0 * i as f32, 100.0);
        app.touch_move(1, 120.0 + 5.0 * i as f32, 100.0);
    }
    // The fingers went from 40 to 80 apart.
    assert!((zoom.get() - 2.0).abs() < 0.001, "{}", zoom.get());
    assert_eq!(app.ui().zoom(), zoom.get());
}
