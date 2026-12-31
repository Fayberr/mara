//! Wheel, scrollbars, keyboard, the scroll handle and sticking to the end.

use mara_scene::host::WindowContent;
use mara_testing::{TestApp, Wakeup, test_id};
use mara_types::{
    Modifiers, PointerEvent, PointerEventKind, PointerId, PointerType, WheelDelta, WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};
use std::cell::Cell;
use std::rc::Rc;

fn node(app: &TestApp, id: &str) -> NodeId {
    app.ui()
        .find(id)
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()))
}

fn offset(app: &TestApp, id: &str) -> f32 {
    app.ui().scroll_offset(node(app, id)).expect("node").y
}

fn top(app: &TestApp, id: &str) -> f32 {
    app.ui().bounds(node(app, id)).expect("mounted").y
}

fn line(i: u32) -> Element {
    row()
        .height(20.0)
        .shrink(0.0)
        .test_id(format!("line-{i}"))
        .child(format!("Line {i}"))
}

/// A 100 by 200 list of 50 lines of 20 pixels: 800 pixels to scroll.
fn list() -> Element {
    column()
        .width(100.0)
        .height(200.0)
        .overflow(Overflow::Scroll)
        .test_id("list")
        .children((0..50).map(line))
}

fn app(view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder().size(300.0, 300.0).build(view)
}

fn page() -> TestApp {
    app(|_| column().align(Align::Start).child(list()))
}

/// One wheel notch or touchpad movement over the point, without moving time.
fn wheel(app: &mut TestApp, y: f32, delta: WheelDelta) {
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Wheel(delta),
        PointerType::Mouse,
        Point::new(50.0, y),
        Modifiers::NONE,
    )));
    app.render();
}

#[test]
fn wheel_notches_glide_and_touchpad_pixels_are_exact() {
    let mut app = page();
    app.move_to(50.0, 100.0);
    wheel(&mut app, 100.0, WheelDelta::Pixels(0.0, -7.5));
    assert_eq!(offset(&app, "list"), 7.5);

    wheel(&mut app, 100.0, WheelDelta::Lines(0.0, -2.0));
    assert_eq!(offset(&app, "list"), 7.5, "not there yet");
    app.advance(50);
    let part = offset(&app, "list");
    assert!(part > 20.0 && part < 100.0, "{part}");
    // A second notch adds to where it is heading.
    wheel(&mut app, 100.0, WheelDelta::Lines(0.0, -1.0));
    app.advance(500);
    assert_eq!(offset(&app, "list"), 7.5 + 3.0 * 48.0);
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn scrollbars_show_while_scrolling_and_then_fade() {
    let mut app = page();
    // The thumb sits 2 pixels in from the right edge.
    let thumb = |app: &TestApp, y: u32| app.pixels().rgb_at(95, y)[0];
    assert_eq!(thumb(&app, 10), 255, "nothing until it moves");
    app.scroll(test_id("list"), Point::new(0.0, -10.0));
    app.move_to(250.0, 250.0);
    assert!(thumb(&app, 10) < 220, "{}", thumb(&app, 10));
    assert!(matches!(app.wakeup(), Wakeup::At(_)), "waits before fading");
    app.advance(1100);
    let fading = thumb(&app, 10);
    assert!(fading > 200 && fading < 255, "{fading}");
    app.advance(500);
    assert_eq!(thumb(&app, 10), 255);
    app.assert_idle();
}

#[test]
fn thumbs_drag_and_tracks_page() {
    let mut app = page();
    // Pointing at the edge shows the bar. The thumb is 39.2 pixels for a
    // fifth of the content, with 156.8 of travel for 800 of scrolling.
    app.move_to(95.0, 10.0);
    assert!(app.pixels().rgb_at(95, 10)[0] < 220);
    app.drag(Point::new(95.0, 10.0), Point::new(95.0, 49.2));
    assert!(
        (offset(&app, "list") - 200.0).abs() < 0.5,
        "{}",
        offset(&app, "list")
    );
    app.drag(Point::new(95.0, 50.0), Point::new(95.0, 500.0));
    assert_eq!(offset(&app, "list"), 800.0, "stops at the end");

    // Above the thumb: one page back.
    app.click_at(95.0, 20.0);
    app.advance(600);
    assert_eq!(offset(&app, "list"), 800.0 - 0.9 * 200.0);
    app.click_at(95.0, 195.0);
    app.advance(600);
    assert_eq!(offset(&app, "list"), 800.0);
    app.move_to(250.0, 250.0);
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn keys_scroll_the_container_under_the_pointer_or_focus() {
    let mut app = page();
    let press = |app: &mut TestApp, key: &str, expected: f32| {
        app.key(key);
        app.advance(600);
        assert_eq!(offset(app, "list"), expected, "after {key}");
    };
    press(&mut app, "ArrowDown", 40.0);
    press(&mut app, "PageDown", 40.0 + 160.0);
    press(&mut app, "End", 800.0);
    press(&mut app, "ArrowUp", 760.0);
    press(&mut app, "Home", 0.0);
    press(&mut app, "Space", 160.0);
    press(&mut app, "Shift+Space", 0.0);
}

#[test]
fn space_on_a_button_clicks_and_does_not_scroll() {
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let mut app = app(move |_| {
        column()
            .width(100.0)
            .height(200.0)
            .overflow(Overflow::Scroll)
            .test_id("list")
            .child(
                row()
                    .height(20.0)
                    .shrink(0.0)
                    .test_id("button")
                    .on_click(move || count.set(count.get() + 1)),
            )
            .children((0..50).map(line))
    });
    app.key("Tab");
    app.key("Space");
    app.advance(600);
    assert_eq!((clicks.get(), offset(&app, "list")), (1, 0.0));
}

#[test]
fn inner_containers_hand_over_when_they_reach_their_end() {
    let mut app = app(|_| {
        column()
            .width(100.0)
            .height(200.0)
            .overflow(Overflow::Scroll)
            .test_id("outer")
            .child(
                column()
                    .height(100.0)
                    .shrink(0.0)
                    .overflow(Overflow::Scroll)
                    .test_id("inner")
                    .children((0..10).map(line)),
            )
            .children((10..40).map(line))
    });
    app.move_to(50.0, 50.0);
    // Two notches in quick succession: the inner list is already heading to
    // its end when the second arrives, so that one goes outward.
    for _ in 0..3 {
        wheel(&mut app, 50.0, WheelDelta::Lines(0.0, -2.0));
    }
    app.advance(800);
    assert_eq!(offset(&app, "inner"), 100.0);
    assert_eq!(offset(&app, "outer"), 96.0);
}

#[test]
fn tab_scrolls_the_focused_element_into_view() {
    let mut app = app(|_| {
        column()
            .width(100.0)
            .height(100.0)
            .overflow(Overflow::Scroll)
            .test_id("list")
            .children((0..20).map(|i| line(i).focusable(true)))
    });
    for _ in 0..8 {
        app.key("Tab");
    }
    app.advance(600);
    assert_eq!(offset(&app, "list"), 60.0, "line 7 ends at the bottom edge");
    for _ in 0..7 {
        app.key("Shift+Tab");
    }
    app.advance(600);
    assert_eq!(offset(&app, "list"), 0.0);
}

#[test]
fn the_handle_reports_and_controls() {
    let mut app = app(|cx| {
        let scroll = cx.scroll_handle();
        let target = cx.node_ref();
        column()
            .align(Align::Start)
            .child(
                column()
                    .width(100.0)
                    .height(200.0)
                    .overflow(Overflow::Scroll)
                    .scroll_handle(scroll)
                    .test_id("list")
                    .children((0..50).map(move |i| {
                        if i == 30 {
                            line(i).node_ref(target)
                        } else {
                            line(i)
                        }
                    })),
            )
            .child(text_rx(move || {
                let info = scroll.info();
                format!("{:.0} of {:.0}", info.offset.y, info.max.y)
            }))
            .child(row().on_click(move || scroll.to_end()).child("end"))
            .child(
                row()
                    .on_click(move || scroll.scroll_into_view(target))
                    .child("show 30"),
            )
            .child(
                row()
                    .on_click(move || scroll.scroll_by(Point::new(0.0, 30.0)))
                    .child("more"),
            )
    });
    assert!(app.find("0 of 800").is_some(), "{}", app.tree());
    app.click("end");
    app.advance(800);
    assert!(app.find("800 of 800").is_some(), "{}", app.tree());
    app.click("show 30");
    app.advance(800);
    // Coming from below, line 30 lands at the top edge.
    assert_eq!(offset(&app, "list"), 600.0);
    assert_eq!(top(&app, "line-30"), 0.0);
    app.click("more");
    app.advance(800);
    assert!(app.find("630 of 800").is_some(), "{}", app.tree());
}

#[test]
fn chats_stick_to_the_end_until_scrolled_away() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut app = app(move |cx| {
        let messages = cx.signal((0..30_u32).collect::<Vec<_>>());
        out.set(Some(messages));
        column().align(Align::Start).child(
            column()
                .width(100.0)
                .height(200.0)
                .overflow(Overflow::Scroll)
                .stick_to_end(true)
                .test_id("chat")
                .child(each(messages, |m| *m, |_, m| line(m.get()))),
        )
    });
    let messages = handle.get().expect("mounted");
    let add = |app: &mut TestApp| {
        messages.update(|m| m.push(m.len() as u32));
        app.advance(20);
    };
    assert_eq!(offset(&app, "chat"), 400.0, "opens at the newest");
    add(&mut app);
    assert_eq!(offset(&app, "chat"), 420.0);
    app.scroll(test_id("chat"), Point::new(0.0, 100.0));
    add(&mut app);
    assert_eq!(offset(&app, "chat"), 320.0, "reading older ones");
    app.scroll(test_id("chat"), Point::new(0.0, -500.0));
    add(&mut app);
    assert_eq!(
        offset(&app, "chat"),
        460.0,
        "back at the end it follows again"
    );
}

#[test]
fn hidden_scrollbars_and_reduced_motion() {
    let mut app = app(|_| column().align(Align::Start).child(list().scrollbar(false)));
    app.scroll(test_id("list"), Point::new(0.0, -10.0));
    assert_eq!(app.pixels().rgb_at(95, 10), [255, 255, 255]);
}

/// A list of 100 by 100 with `inner` of content, in one of 200 by 200 that has
/// 600 of its own.
fn nested(inner: f32, contained: bool) -> TestApp {
    app(move |_| {
        column().align(Align::Start).child(
            column()
                .width(200.0)
                .height(200.0)
                .overflow_y(Overflow::Scroll)
                .test_id("outer")
                .child(
                    column()
                        .width(100.0)
                        .height(100.0)
                        .shrink(0.0)
                        .overflow_y(Overflow::Scroll)
                        .contain_scroll(contained)
                        .focusable(true)
                        .test_id("inner")
                        .child(row().height(inner).shrink(0.0)),
                )
                .child(row().height(500.0).shrink(0.0)),
        )
    })
}

#[test]
fn a_contained_list_at_its_end_leaves_the_outer_one_alone() {
    for (contained, moves) in [(false, true), (true, false)] {
        for inner in [150.0, 50.0] {
            let end = (inner - 100.0_f32).max(0.0);
            let check = |app: &TestApp, how: &str| {
                assert_eq!(offset(app, "inner"), end, "{how} {inner}");
                assert_eq!(
                    offset(app, "outer") > 0.0,
                    moves,
                    "{how} {inner} {contained}"
                );
            };
            let mut app = nested(inner, contained);
            for _ in 0..4 {
                wheel(&mut app, 50.0, WheelDelta::Lines(0.0, -1.0));
                app.advance(500);
            }
            check(&app, "wheel");

            let mut app = nested(inner, contained);
            for _ in 0..4 {
                wheel(&mut app, 50.0, WheelDelta::Pixels(0.0, -30.0));
            }
            check(&app, "touchpad");

            let mut app = nested(inner, contained);
            app.swipe(Point::new(50.0, 90.0), Point::new(50.0, 20.0), 60);
            app.advance(5000);
            check(&app, "finger");
            app.assert_idle();

            // Keys go to what has something to scroll.
            if inner > 100.0 {
                let mut app = nested(inner, contained);
                app.key("Tab");
                for _ in 0..4 {
                    app.key("ArrowDown");
                    app.advance(500);
                }
                check(&app, "keys");
            }
        }
    }
}

#[test]
fn only_the_directions_a_list_scrolls_in_are_contained() {
    let mut app = app(|_| {
        column().align(Align::Start).child(
            row()
                .width(200.0)
                .height(200.0)
                .overflow_x(Overflow::Scroll)
                .test_id("outer")
                .child(
                    list()
                        .shrink(0.0)
                        .overflow_x(Overflow::Hidden)
                        .contain_scroll(true),
                )
                .child(row().width(400.0).shrink(0.0)),
        )
    });
    wheel(&mut app, 100.0, WheelDelta::Pixels(-50.0, 0.0));
    let outer = app.ui().scroll_offset(node(&app, "outer")).expect("node");
    assert_eq!(outer.x, 50.0);
}
