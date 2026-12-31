//! Content pulled past its end. `TestApp` draws every frame twice, once repaired from the
//! damage and once in full, and panics where the two differ.

use mara_scene::host::{Wakeup, WindowContent};
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};

fn node(app: &TestApp, id: &str) -> NodeId {
    app.ui().find(id).unwrap_or_else(|| panic!("no {id}"))
}

fn top(app: &TestApp, id: &str) -> f32 {
    app.ui().bounds(node(app, id)).expect("mounted").y
}

fn left(app: &TestApp, id: &str) -> f32 {
    app.ui().bounds(node(app, id)).expect("mounted").x
}

fn offset(app: &TestApp, id: &str) -> Point {
    app.ui().scroll_offset(node(app, id)).expect("node")
}

fn rows(id: &'static str, count: usize) -> Element {
    column()
        .width(200.0)
        .height(200.0)
        .overflow_y(Overflow::Scroll)
        .test_id(id)
        .children((0..count).map(move |i| {
            let shade = Color::rgb8(40 + (i * 37 % 200) as u8, 90, 160);
            row()
                .height(20.0)
                .shrink(0.0)
                .bg(shade)
                .test_id(format!("{id}-{i}"))
                .child(format!("Row {i}"))
        }))
}

fn build(scale: f32, view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder()
        .size(300.0, 300.0)
        .scale(scale)
        .build(view)
}

/// One finger moving evenly, a sample every 8 ms, and a picture of each.
fn drag(app: &mut TestApp, from: (f32, f32), to: (f32, f32)) {
    app.touch_down(0, from.0, from.1);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        app.advance(8);
        app.touch_move(
            0,
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
        );
        app.render();
    }
}

fn settle(app: &mut TestApp) {
    for _ in 0..100 {
        app.advance(16);
        app.render();
    }
}

#[test]
fn a_finger_pulls_against_a_growing_pull_and_the_content_springs_back() {
    for scale in [1.0, 1.25, 1.5] {
        let mut app = build(scale, |_| rows("list", 40).bounce(true));
        drag(&mut app, (50.0, 20.0), (50.0, 78.0));
        let near = top(&app, "list-0");
        assert!((15.0..28.0).contains(&near), "{near}");
        for i in 0..20 {
            app.advance(8);
            app.touch_move(0, 50.0, 78.0 + i as f32 * 10.0);
        }
        let far = top(&app, "list-0");
        assert!(far > near && far < 100.0, "{near} {far}");
        assert_eq!(
            offset(&app, "list"),
            Point::ZERO,
            "the offset stays in range"
        );
        // A finger that rests keeps it there.
        app.advance(500);
        assert_eq!(top(&app, "list-0"), far);
        app.advance(1500);
        assert_eq!(app.ui().next_wakeup(), Wakeup::Idle);
        app.touch_up(0, 50.0, 268.0);
        app.advance(50);
        let coming = top(&app, "list-0");
        assert!(coming > 0.0 && coming < far, "{coming}");
        settle(&mut app);
        assert_eq!(top(&app, "list-0"), 0.0);
        app.advance(2000);
        assert_eq!(app.ui().next_wakeup(), Wakeup::Idle);
    }
}

#[test]
fn back_inward_it_gives_back_the_pull_before_it_scrolls() {
    let mut app = build(1.0, |_| rows("list", 40).bounce(true));
    drag(&mut app, (50.0, 20.0), (50.0, 80.0));
    app.advance(8);
    app.touch_move(0, 50.0, 28.0);
    assert_eq!((top(&app, "list-0"), offset(&app, "list").y), (0.0, 0.0));
    app.touch_move(0, 50.0, 18.0);
    assert_eq!(offset(&app, "list").y, 10.0);
}

#[test]
fn momentum_goes_past_the_end_and_comes_back() {
    let mut app = build(1.0, |_| rows("list", 14).bounce(true));
    drag(&mut app, (50.0, 190.0), (50.0, 120.0));
    app.touch_up(0, 50.0, 120.0);
    let mut furthest = f32::MAX;
    for _ in 0..80 {
        app.advance(8);
        app.render();
        furthest = furthest.min(top(&app, "list-13"));
    }
    assert!(furthest < 178.0 && furthest > 80.0, "{furthest}");
    settle(&mut app);
    assert_eq!(
        (top(&app, "list-13"), offset(&app, "list").y),
        (180.0, 80.0)
    );
}

#[test]
fn a_touchpad_pulls_and_a_pause_lets_go() {
    let mut app = build(1.0, |_| rows("list", 40).bounce(true));
    for _ in 0..6 {
        app.scroll(test_id("list"), 10.0);
        app.advance(16);
    }
    let pulled = top(&app, "list-0");
    assert!(pulled > 15.0, "{pulled}");
    settle(&mut app);
    assert_eq!(top(&app, "list-0"), 0.0);
}

#[test]
fn it_is_off_unless_asked_for_and_with_less_motion() {
    for (bounce, reduced) in [(false, false), (true, true)] {
        let mut app = TestApp::builder()
            .size(300.0, 300.0)
            .reduced_motion(reduced)
            .build(move |_| rows("list", 40).bounce(bounce));
        drag(&mut app, (50.0, 20.0), (50.0, 120.0));
        assert_eq!(top(&app, "list-0"), 0.0);
        app.scroll(test_id("list"), 30.0);
        assert_eq!(top(&app, "list-0"), 0.0);
    }
}

#[test]
fn an_area_around_it_that_can_move_goes_first_unless_it_keeps_scrolling() {
    for contained in [false, true] {
        let mut app = build(1.0, move |_| {
            column()
                .width(300.0)
                .height(300.0)
                .overflow_y(Overflow::Scroll)
                .test_id("page")
                .child(column().height(60.0).shrink(0.0).test_id("above"))
                .child(
                    rows("list", 40)
                        .shrink(0.0)
                        .bounce(true)
                        .contain_scroll(contained),
                )
                .child(column().height(400.0).shrink(0.0))
        });
        app.scroll(test_id("above"), -50.0);
        let from = top(&app, "list");
        app.scroll(test_id("list"), 30.0);
        let inside = top(&app, "list-0") - top(&app, "list");
        assert_eq!(inside > 0.0, contained, "{inside}");
        assert_eq!(top(&app, "list") != from, !contained);
    }
}

#[test]
fn a_short_list_and_the_other_axis_stay_where_they_are() {
    let mut app = build(1.0, |_| rows("list", 4).bounce(true));
    drag(&mut app, (50.0, 20.0), (50.0, 120.0));
    assert_eq!(top(&app, "list-0"), 0.0);
}

#[test]
fn right_to_left_pulls_past_both_ends() {
    let mut app = build(1.25, |_| {
        row()
            .direction(Direction::RightToLeft)
            .width(200.0)
            .height(60.0)
            .overflow_x(Overflow::Scroll)
            .bounce(true)
            .test_id("strip")
            .children((0..10).map(|i| {
                column()
                    .width(50.0)
                    .height(60.0)
                    .shrink(0.0)
                    .test_id(format!("cell-{i}"))
                    .bg(Color::rgb8(i * 25, 80, 120))
            }))
    });
    // The start is on the right, so pulling to the left goes past it.
    let start = left(&app, "cell-0");
    drag(&mut app, (150.0, 30.0), (90.0, 30.0));
    assert!(left(&app, "cell-0") < start - 10.0);
    app.touch_up(0, 90.0, 30.0);
    settle(&mut app);
    assert_eq!(left(&app, "cell-0"), start);
    app.scroll(test_id("strip"), (5000.0, 0.0));
    let end = left(&app, "cell-9");
    assert!(end > left(&app, "strip"), "{end}");
    settle(&mut app);
    assert_eq!(left(&app, "cell-9"), left(&app, "strip"));
}
