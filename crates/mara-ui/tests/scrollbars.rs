//! How scrollbars look, when they show and the room kept free for them. The
//! test app compares every partial repaint with a full one.

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{Point, Rect};

const THUMB: [u8; 3] = [0, 0, 255];
const HOVER: [u8; 3] = [255, 0, 0];
const TRACK: [u8; 3] = [200, 200, 0];
const FILL: [u8; 3] = [0, 128, 0];

fn color([r, g, b]: [u8; 3]) -> Color {
    Color::rgb8(r, g, b)
}

fn build(scale: f32, view: impl FnOnce(Scope) -> Element) -> TestApp {
    let mut app = TestApp::builder()
        .size(200.0, 200.0)
        .scale(scale)
        .build(view);
    app.move_to(190.0, 190.0);
    app
}

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app.ui().find(id).unwrap_or_else(|| panic!("no {id}"));
    app.ui().bounds(node).expect("mounted")
}

fn offset(app: &TestApp) -> Point {
    let node = app.ui().find("list").expect("list");
    app.ui().scroll_offset(node).expect("node")
}

fn square() -> ScrollbarStyle {
    ScrollbarStyle::new()
        .thickness(6.0)
        .inset(2.0)
        .radius(0.0)
        .color(color(THUMB))
        .hover_color(color(HOVER))
        .track(color(TRACK))
        .always(true)
}

/// 100 by 100, with 400 of content that fills its width.
fn list(style: ScrollbarStyle) -> Element {
    column()
        .width(100.0)
        .height(100.0)
        .overflow_y(Overflow::Scroll)
        .scrollbar_style(style)
        .test_id("list")
        .child(
            row()
                .height(400.0)
                .shrink(0.0)
                .bg(color(FILL))
                .test_id("fill"),
        )
}

fn aside(child: Element) -> Element {
    column().align(Align::Start).child(child)
}

#[test]
fn a_bar_that_always_shows_has_its_own_look_and_wakes_nothing() {
    let mut app = build(1.0, |_| aside(list(square())));
    app.assert_idle();
    // The strip is 10 wide, the thumb 6 with 2 around it, and 24 long: a
    // quarter of 96.
    let at = |app: &TestApp, x, y| app.pixels().rgb_at(x, y);
    assert_eq!(at(&app, 89, 50), FILL);
    assert_eq!(at(&app, 90, 50), TRACK);
    assert_eq!(at(&app, 91, 3), TRACK);
    assert_eq!(at(&app, 92, 2), THUMB);
    assert_eq!(at(&app, 97, 25), THUMB);
    assert_eq!(at(&app, 97, 26), TRACK);
    assert_eq!(at(&app, 98, 3), TRACK);
    app.scroll(test_id("list"), -300.0);
    app.move_to(190.0, 190.0);
    app.render();
    assert_eq!(at(&app, 94, 97), THUMB, "at the end");
    assert_eq!(at(&app, 94, 73), TRACK);
    app.assert_idle();
    app.move_to(95.0, 90.0);
    assert_eq!(at(&app, 94, 90), HOVER);
    app.move_to(190.0, 190.0);
    assert_eq!(at(&app, 94, 90), THUMB);
    app.assert_idle();
}

#[test]
fn a_styled_bar_still_comes_and_goes_and_can_be_dragged() {
    let mut app = build(1.0, |_| aside(list(square().always(false))));
    let at = |app: &TestApp| app.pixels().rgb_at(94, 10);
    assert_eq!(at(&app), FILL);
    app.scroll(test_id("list"), -4.0);
    app.move_to(190.0, 190.0);
    assert_eq!(at(&app), THUMB);
    app.advance(2000);
    assert_eq!(at(&app), FILL);
    app.assert_idle();
    // 72 of travel for 300 of scrolling.
    app.move_to(94.0, 10.0);
    app.drag(Point::new(94.0, 10.0), Point::new(94.0, 34.0));
    assert!((offset(&app).y - 104.0).abs() < 0.5, "{:?}", offset(&app));
}

#[test]
fn kept_room_is_there_before_and_after_content_needs_a_bar() {
    let mut height = None;
    let mut app = build(1.0, |cx| {
        let tall = cx.signal(50.0_f32);
        height = Some(tall);
        aside(
            column()
                .width(100.0)
                .height(100.0)
                .border(1.0, Color::BLACK)
                .overflow_y(Overflow::Scroll)
                .scrollbar_style(square())
                .scrollbar_gutter(true)
                .test_id("list")
                .child(row().height_rx(tall).shrink(0.0).test_id("fill"))
                .child(row().absolute().right(0.0).size(5.0).test_id("corner")),
        )
    });
    // 100 less two borders and the strip of 10.
    assert_eq!(bounds(&app, "fill").width, 88.0);
    assert_eq!(bounds(&app, "corner").right(), 89.0);
    height.expect("built").set(400.0);
    app.render();
    assert_eq!(bounds(&app, "fill").width, 88.0);
    assert_eq!(app.pixels().rgb_at(94, 5), THUMB);
    app.scroll(test_id("list"), -1000.0);
    app.settle();
    assert_eq!(offset(&app).y, 400.0 - 98.0, "to the end, not beyond");
}

#[test]
fn content_ends_where_the_kept_room_starts() {
    for scale in [1.0, 1.25, 1.5] {
        let mut app = build(scale, |_| {
            aside(
                column()
                    .width(100.0)
                    .height(100.0)
                    .border(1.0, Color::BLACK)
                    .overflow(Overflow::Scroll)
                    // 11 is no whole number of pixels at 1.25.
                    .scrollbar_style(square().thickness(7.0))
                    .scrollbar_gutter(true)
                    .test_id("list")
                    .child(row().width(300.0).height(300.0).shrink(0.0).bg(color(FILL))),
            )
        });
        for shift in [0.0, 13.0, 1000.0] {
            app.scroll(test_id("list"), Point::new(-shift, 0.0));
            app.scroll(test_id("list"), Point::new(0.0, -shift));
            app.move_to(190.0, 190.0);
            app.settle();
            let line = |along: bool| -> Vec<[u8; 3]> {
                let mid = (50.0 * scale) as u32;
                let mut seen: Vec<[u8; 3]> = (0..(100.0 * scale) as u32)
                    .map(|i| match along {
                        true => app.pixels().rgb_at(i, mid),
                        false => app.pixels().rgb_at(mid, i),
                    })
                    .collect();
                seen.dedup();
                seen.retain(|c| *c != THUMB);
                seen.dedup();
                seen
            };
            // Border, content, strip, border, with nothing in between.
            let whole = [[0; 3], FILL, TRACK, [0; 3]];
            assert_eq!(line(true), whole, "{scale} {shift}");
            assert_eq!(line(false), whole, "{scale} {shift}");
        }
        app.assert_idle();
    }
}

#[test]
fn what_sticks_or_is_revealed_stays_beside_the_kept_room() {
    let mut app = build(1.0, |_| {
        aside(
            column()
                .width(100.0)
                .height(100.0)
                .overflow(Overflow::Scroll)
                .scrollbar_style(square())
                .scrollbar_gutter(true)
                .test_id("list")
                .child(
                    row()
                        .width(300.0)
                        .height(300.0)
                        .shrink(0.0)
                        .align(Align::Start)
                        .child(row().width(250.0))
                        .child(row().size(20.0).sticky_right(0.0).test_id("held"))
                        .child(row().size(20.0).focusable(true).test_id("far")),
                ),
        )
    });
    assert_eq!(bounds(&app, "held").right(), 90.0);
    app.key("Tab");
    app.advance(600);
    assert_eq!(bounds(&app, "far").right(), 90.0);
}

#[test]
fn a_virtual_list_keeps_the_room_beside_its_rows() {
    let mut app = build(1.0, |cx| {
        let rows = cx.signal((0..1000_u32).collect::<Vec<_>>());
        aside(
            virtual_list(
                rows,
                20.0,
                |i| *i,
                |_, i| {
                    let i = i.get_untracked();
                    row()
                        .height(20.0)
                        .bg(color(FILL))
                        .test_id(format!("row-{i}"))
                },
            )
            .width(100.0)
            .height(100.0)
            .border(2.0, Color::BLACK)
            .scrollbar_style(square())
            .scrollbar_gutter(true)
            .test_id("list"),
        )
    });
    assert_eq!(bounds(&app, "row-0").width, 86.0);
    app.key("End");
    app.advance(1000);
    assert_eq!(bounds(&app, "row-999").bottom(), 98.0);
    app.scroll(test_id("list"), -1000.0);
    app.settle();
    assert_eq!(bounds(&app, "row-999").bottom(), 98.0);
}

#[test]
fn two_bars_do_not_meet_in_the_corner() {
    let app = build(1.0, |_| {
        aside(
            list(square())
                .overflow(Overflow::Scroll)
                .child(row().width(400.0).height(1.0).shrink(0.0)),
        )
    });
    let at = |x, y| app.pixels().rgb_at(x, y);
    assert_eq!((at(94, 95), at(95, 88)), (TRACK, TRACK));
    assert_eq!(at(5, 95), THUMB);
}

#[test]
fn a_strip_stays_inside_round_corners() {
    let app = build(1.0, |_| aside(list(square()).radius(30.0)));
    assert_eq!(app.pixels().rgb_at(99, 0), [255; 3]);
    assert_eq!(app.pixels().rgb_at(95, 4), [255; 3]);
    assert_eq!(app.pixels().rgb_at(99, 50), TRACK);
}

#[test]
fn the_look_can_change_and_be_switched_off() {
    let mut signals = None;
    let mut app = build(1.0, |cx| {
        let (thick, shown) = (cx.signal(6.0_f32), cx.signal(true));
        signals = Some((thick, shown));
        aside(
            list(square())
                .scrollbar_style_rx(move || square().thickness(thick.get()))
                .scrollbar_gutter(true)
                .scrollbar_rx(shown),
        )
    });
    let (thick, shown) = signals.expect("built");
    assert_eq!(bounds(&app, "fill").width, 90.0);
    thick.set(16.0);
    app.render();
    assert_eq!(bounds(&app, "fill").width, 80.0);
    assert_eq!(app.pixels().rgb_at(83, 10), THUMB);
    shown.set(false);
    app.render();
    assert_eq!(bounds(&app, "fill").width, 100.0, "no bar needs no room");
    app.assert_idle();
}
