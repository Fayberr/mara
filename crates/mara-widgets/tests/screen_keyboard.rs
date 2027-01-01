//! Fields and dialogs while a keyboard on the screen covers the bottom of the window.

use mara_reactive::{Scope, Signal};
use mara_testing::{Rect, TestApp, test_id};
use mara_types::{Insets, WindowEvent};
use mara_ui::prelude::*;
use mara_ui::{Overlay, keyboard_area, overlay, safe_area, set_zoom};
use mara_widgets::{text_area, text_input};
use std::cell::Cell;
use std::rc::Rc;

const LINES: usize = 12;

fn form(cx: Scope, pad: bool) -> Element {
    let list = column()
        .test_id("list")
        .grow(1.0)
        .basis(0.0)
        .overflow(Overflow::Scroll)
        .children((0..LINES).map(|i| {
            let line: Signal<String> = cx.signal(format!("Line {i}"));
            text_input(line)
                .test_id(format!("line {i}"))
                .height(32.0)
                .shrink(0.0)
        }));
    let window = column().full().child(list);
    if pad {
        window.padding_rx(safe_area)
    } else {
        window
    }
}

fn place(app: &TestApp, id: &str) -> Rect {
    let node = app.find(test_id(id)).expect("mounted");
    app.ui().bounds(node).expect("its place")
}

#[test]
fn a_field_under_the_keyboard_scrolls_above_it() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(300.0, 300.0)
            .scale(scale)
            .build(|cx| form(cx, true));
        app.click(test_id("line 7"));
        assert_eq!(place(&app, "line 7").y, 7.0 * 32.0);
        app.screen_keyboard(140.0);
        app.advance(400);
        let field = place(&app, "line 7");
        assert!(field.bottom() <= 160.0, "under the keyboard: {field:?}");
        assert!(field.y > 100.0, "no further than needed: {field:?}");
        assert_eq!(place(&app, "list").height, 160.0, "the list ends above it");

        app.screen_keyboard(0.0);
        app.advance(400);
        assert_eq!(place(&app, "list").height, 300.0);
        app.advance(11_000); // the caret rests
        app.assert_idle();
    }
}

#[test]
fn the_last_field_has_room_only_with_the_padding() {
    for (pad, above) in [(true, true), (false, false)] {
        let mut app = TestApp::builder()
            .size(300.0, 300.0)
            .build(|cx| form(cx, pad));
        app.scroll(test_id("list"), (0.0, -1000.0));
        app.advance(400);
        let last = format!("line {}", LINES - 1);
        app.click(test_id(&last));
        app.screen_keyboard(140.0);
        app.advance(400);
        let field = place(&app, &last);
        assert_eq!(field.bottom() <= 160.0, above, "{field:?}");
    }
}

#[test]
fn nothing_moves_without_a_field_or_for_one_that_shows() {
    let mut app = TestApp::builder()
        .size(300.0, 300.0)
        .build(|cx| form(cx, true));
    app.screen_keyboard(140.0);
    app.advance(400);
    assert_eq!(place(&app, "line 0").y, 0.0, "nobody writes");
    app.screen_keyboard(0.0);
    app.click(test_id("line 1"));
    app.screen_keyboard(140.0);
    app.advance(400);
    assert_eq!(place(&app, "line 1").y, 32.0);
    // Going on with Tab stays above it too.
    for _ in 0..5 {
        app.key("Tab");
    }
    app.advance(400);
    assert!(place(&app, "line 6").bottom() <= 160.0);
}

#[test]
fn of_a_tall_field_the_line_being_written_shows() {
    let mut app = TestApp::builder().size(300.0, 300.0).build(|cx| {
        let long: String = (0..14).map(|i| format!("Line {i}\n")).collect();
        let text = cx.signal(long);
        column().full().padding_rx(safe_area).child(
            column()
                .grow(1.0)
                .basis(0.0)
                .overflow(Overflow::Scroll)
                .child(text_area(text).rows(15, 15).test_id("area").shrink(0.0)),
        )
    });
    app.click_at(20.0, 20.0);
    app.key("Ctrl+End");
    app.screen_keyboard(140.0);
    app.advance(400);
    let area = place(&app, "area");
    assert!(area.y < -60.0, "its end shows: {area:?} {}", app.tree());
}

#[test]
fn a_dialog_is_centered_in_what_is_left() {
    let mut app = TestApp::builder().size(300.0, 300.0).build(|cx| {
        let open = cx.signal(true);
        let name = cx.signal(String::new());
        column()
            .full()
            .bg(Color::WHITE)
            .child(overlay(open, Overlay::dialog(), move |_| {
                column()
                    .test_id("dialog")
                    .size(100.0)
                    .bg(Color::WHITE)
                    .child(text_input(name))
            }))
    });
    assert_eq!(place(&app, "dialog").y, 100.0);
    app.screen_keyboard(140.0);
    app.advance(400);
    assert_eq!(place(&app, "dialog").y, 30.0);
    let behind = app.render().rgb_at(150, 290);
    assert!(behind[0] < 200, "the page stays dimmed down to the edge");
    app.screen_keyboard(0.0);
    app.advance(400);
    assert_eq!(place(&app, "dialog").y, 100.0);
}

#[test]
fn code_sees_what_is_covered_also_zoomed() {
    let seen = Rc::new(Cell::new(None));
    let record = seen.clone();
    let mut app = TestApp::builder().size(300.0, 200.0).build(move |_| {
        effect(move || record.set(keyboard_area()));
        column()
            .full()
            .padding_rx(safe_area)
            .child(row().test_id("zoom").size(20.0).on_click(|| set_zoom(2.0)))
            .child(row().test_id("rest").grow(1.0))
    });
    app.window_event(WindowEvent::SafeAreaChanged(Insets::new(
        24.0, 0.0, 16.0, 10.0,
    )));
    app.advance(400);
    assert_eq!(place(&app, "rest"), Rect::new(10.0, 44.0, 290.0, 140.0));
    app.screen_keyboard(80.0);
    app.advance(400);
    assert_eq!(seen.get(), Some(Rect::new(0.0, 120.0, 300.0, 80.0)));
    assert_eq!(place(&app, "rest"), Rect::new(10.0, 44.0, 290.0, 76.0));
    app.click(test_id("zoom"));
    app.advance(400);
    assert_eq!(seen.get(), Some(Rect::new(0.0, 60.0, 150.0, 40.0)));
    assert_eq!(place(&app, "rest"), Rect::new(5.0, 32.0, 145.0, 28.0));
}
