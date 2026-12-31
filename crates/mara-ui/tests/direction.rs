//! Right to left: inheritance, scrolling, input and overlays. The test app
//! compares every partial repaint with a full one.

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const RTL: Direction = Direction::RightToLeft;

fn build(scale: f32, view: impl FnOnce(Scope) -> Element) -> TestApp {
    TestApp::builder()
        .size(200.0, 200.0)
        .scale(scale)
        .build(view)
}

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app.ui().find(id).unwrap_or_else(|| panic!("no {id}"));
    app.ui().bounds(node).expect("mounted")
}

fn offset(app: &TestApp, id: &str) -> Point {
    let node = app.ui().find(id).expect("scroller");
    app.ui().scroll_offset(node).expect("node")
}

fn tile(id: &'static str) -> Element {
    row().size(20.0).shrink(0.0).test_id(id)
}

#[test]
fn a_direction_set_later_or_on_a_signal_turns_every_start_around() {
    let mut turn = None;
    let mut app = build(1.0, |cx| {
        let direction = cx.signal(Direction::LeftToRight);
        turn = Some(direction);
        row()
            .padding_start(30.0)
            .child(tile("a").margin_end(5.0))
            .child(tile("b"))
            .child(
                row()
                    .direction(Direction::LeftToRight)
                    .child(tile("c"))
                    .child(tile("d")),
            )
            .child(tile("e").absolute().end(3.0))
            .child(tile("f").absolute().left(3.0))
            // After the setters that depend on it.
            .direction_rx(direction)
    });
    let x = |app: &TestApp, id| bounds(app, id).x;
    let left: Vec<f32> = ["a", "b", "e", "f"].map(|id| x(&app, id)).to_vec();
    assert_eq!(left, [30.0, 55.0, 177.0, 3.0]);
    turn.expect("built").set(RTL);
    app.settle();
    let right: Vec<f32> = ["a", "b", "e", "f"].map(|id| x(&app, id)).to_vec();
    assert_eq!(right, [150.0, 125.0, 3.0, 3.0]);
    assert!(x(&app, "c") < x(&app, "d"), "an island keeps its own");
    turn.expect("built").set(Direction::LeftToRight);
    app.settle();
    assert_eq!(x(&app, "a"), 30.0);
}

#[test]
fn an_element_goes_by_the_first_letter_inside_and_follows_new_text() {
    let mut words = None;
    let mut app = build(1.0, |cx| {
        let content = cx.signal("12:30".to_string());
        words = Some(content);
        column().direction(RTL).child(
            row()
                .direction(Direction::ByText)
                .test_id("message")
                .child(tile("icon"))
                .child(text_rx(content)),
        )
    });
    let words = words.expect("built");
    let icon = |app: &TestApp| bounds(app, "icon").x;
    assert_eq!(
        icon(&app),
        180.0,
        "digits leave the direction of the parent"
    );
    words.set("Hello".into());
    app.settle();
    assert_eq!(icon(&app), 0.0);
    words.set("\u{5e9}\u{5dc}\u{5d5}\u{5dd} Mara".into());
    app.settle();
    assert_eq!(icon(&app), 180.0);
    app.assert_idle();
}

#[test]
fn scrolling_starts_right_counts_from_there_and_follows_wheel_keys_and_handles() {
    for scale in [1.0, 1.25] {
        let mut handle = None;
        let mut app = build(scale, |cx| {
            let scroll = cx.scroll_handle();
            handle = Some(scroll);
            column().align(Align::Start).direction(RTL).child(
                row()
                    .width(100.0)
                    .height(40.0)
                    .overflow_x(Overflow::Scroll)
                    .scroll_handle(scroll)
                    .focusable(true)
                    .test_id("list")
                    .child(tile("first"))
                    .child(row().width(260.0).height(20.0).shrink(0.0))
                    .child(tile("last")),
            )
        });
        let handle = handle.expect("built");
        assert_eq!(bounds(&app, "first").right(), 200.0);
        assert!(handle.info().at_start() && !handle.info().at_end());
        // Content moves right to show what is on the left.
        app.scroll(test_id("list"), Point::new(30.0, 0.0));
        app.settle();
        assert_eq!(offset(&app, "list").x, 30.0);
        assert_eq!(bounds(&app, "first").right(), 230.0);
        app.scroll(test_id("list"), Point::new(-500.0, 0.0));
        app.settle();
        assert_eq!(offset(&app, "list").x, 0.0);
        app.click(test_id("list"));
        app.key("ArrowLeft");
        app.settle();
        assert_eq!(offset(&app, "list").x, 40.0);
        app.key("ArrowRight");
        app.settle();
        assert_eq!(offset(&app, "list").x, 0.0);
        handle.scroll_by(Point::new(25.0, 0.0));
        app.settle();
        assert_eq!(handle.offset().x, 25.0);
        handle.to_end();
        app.settle();
        assert_eq!(handle.offset().x, 200.0);
        assert!(handle.info().at_end());
        assert_eq!(bounds(&app, "last").x, 100.0);
        handle.jump_to(Point::new(10.0, 0.0));
        app.settle();
        assert_eq!(handle.offset().x, 10.0);
        // The thumb goes left for more: it is 24 wide of a room of 96.
        handle.to_start();
        app.settle();
        app.drag(Point::new(180.0, 36.0), Point::new(156.0, 36.0));
        app.settle();
        let dragged = handle.offset().x;
        assert!((60.0..90.0).contains(&dragged), "{dragged}");
    }
}

#[test]
fn the_vertical_bar_and_its_room_are_on_the_left() {
    for scale in [1.0, 1.25] {
        let mut app = build(scale, |_| {
            column().align(Align::Start).direction(RTL).child(
                column()
                    .size(100.0)
                    .overflow_y(Overflow::Scroll)
                    .scrollbar_gutter(true)
                    .scrollbar_style(ScrollbarStyle::new().always(true))
                    .test_id("list")
                    .child(row().height(300.0).shrink(0.0).test_id("fill")),
            )
        });
        let fill = bounds(&app, "fill");
        assert_eq!((fill.x, fill.right()), (112.0, 200.0));
        app.drag(Point::new(105.0, 10.0), Point::new(105.0, 40.0));
        app.settle();
        assert!(offset(&app, "list").y > 60.0);
    }
}

#[test]
fn rows_of_a_virtual_list_start_on_the_right_and_scroll_sideways() {
    let mut app = build(1.0, |cx| {
        let items = cx.signal((0..500_u32).collect::<Vec<_>>());
        column().direction(RTL).align(Align::Start).child(
            virtual_list(
                items,
                20.0,
                |n| *n,
                |_, n| {
                    let n = n.get();
                    row()
                        .height(20.0)
                        .width(150.0 + n as f32)
                        .test_id(format!("row{n}"))
                        .child(tile("start").test_id(format!("start{n}")))
                },
            )
            .size(100.0)
            .overflow_x(Overflow::Scroll)
            .test_id("list"),
        )
    });
    assert_eq!(bounds(&app, "row0").right(), 200.0);
    assert_eq!(bounds(&app, "start3").right(), 200.0);
    app.scroll(test_id("list"), Point::new(1000.0, 0.0));
    app.settle();
    let far = offset(&app, "list").x;
    assert!((50.0..70.0).contains(&far), "{far}");
    app.scroll(test_id("list"), Point::new(0.0, -2000.0));
    app.settle();
    assert_eq!(bounds(&app, "row100").y, 0.0);
}

#[test]
fn overlays_go_the_way_of_what_they_open_from() {
    let mut turn = None;
    let mut app = build(1.0, |cx| {
        let direction = cx.signal(RTL);
        turn = Some(direction);
        let (open, all) = (cx.signal(true), cx.signal(true));
        column()
            .direction_rx(direction)
            .align(Align::Center)
            .child(
                row().width(60.0).height(20.0).child(overlay(
                    open,
                    Overlay::popover()
                        .placement(Placement::BottomStart)
                        .take_focus(false),
                    |_| row().width(40.0).child(tile("menu")),
                )),
            )
            .child(overlay(all, Overlay::layer(), |_| {
                row().width(200.0).child(tile("toast"))
            }))
    });
    // The anchor is from 70 to 130.
    assert_eq!(bounds(&app, "menu").right(), 130.0);
    assert_eq!(bounds(&app, "toast").right(), 200.0);
    turn.expect("built").set(Direction::LeftToRight);
    app.settle();
    assert_eq!(bounds(&app, "menu").x, 70.0);
    assert_eq!(bounds(&app, "toast").x, 0.0);
}

#[test]
fn focus_and_hits_follow_the_code_and_handlers_know_the_side() {
    let seen: Rc<Cell<Option<(bool, f32)>>> = Rc::default();
    let out = seen.clone();
    let mut app = build(1.0, |_| {
        row()
            .direction(RTL)
            .child(tile("one").focusable(true).on_click_event(move |e| {
                out.set(Some((e.is_rtl(), e.local_position().x)));
            }))
            .child(tile("two").focusable(true))
    });
    app.key("Tab");
    assert_eq!(app.ui().focused(), app.ui().find("one"));
    app.key("Tab");
    assert_eq!(app.ui().focused(), app.ui().find("two"));
    app.click_at(185.0, 5.0);
    assert_eq!(seen.get(), Some((true, 5.0)));
}

#[test]
fn a_style_for_right_to_left_only_applies_there() {
    let app = build(1.0, |_| {
        let arrow = |id| tile(id).in_rtl(|s| s.width(40.0));
        column()
            .align(Align::Start)
            .child(arrow("left"))
            .child(arrow("right").direction(RTL))
    });
    assert_eq!(bounds(&app, "left").width, 20.0);
    assert_eq!(bounds(&app, "right").width, 40.0);
}

#[test]
fn text_in_right_to_left_is_selected_where_it_is_seen() {
    let mut app = build(1.0, |_| {
        column()
            .direction(RTL)
            .selectable()
            .child(text("abc def").test_id("t"))
    });
    let words = bounds(&app, "t");
    assert_eq!(words.right(), 200.0);
    app.drag(Point::new(120.0, 8.0), Point::new(199.0, 8.0));
    app.key("Ctrl+C");
    assert_eq!(app.clipboard(), Some("abc def"));
}

#[test]
fn a_window_turns_around_while_it_runs() {
    let mut app = build(1.0, |_| {
        row()
            .on_click(|| mara_ui::set_direction(RTL))
            .child(tile("a"))
            .child(tile("b"))
    });
    assert_eq!(bounds(&app, "a").x, 0.0);
    app.click(test_id("a"));
    app.settle();
    assert_eq!(bounds(&app, "a").x, 180.0);
    app.assert_idle();
}

#[test]
fn a_point_overlay_can_read_like_its_opener_in_a_mixed_window() {
    let mut app = build(1.0, |cx| {
        let source = cx.node_ref();
        column().child(
            row()
                .direction(RTL)
                .node_ref(source)
                .size(40.0)
                .test_id("opener")
                .on_click(move || {
                    cx.overlay(
                        Overlay::at(Point::new(140.0, 60.0)).direction_from(source),
                        |_| row().child(tile("first")).child(tile("last")),
                    );
                }),
        )
    });
    app.click(test_id("opener"));
    app.settle();
    let first = bounds(&app, "first");
    let last = bounds(&app, "last");
    assert_eq!(first.right(), 140.0);
    assert_eq!(first.x, last.right());
}

#[test]
fn inline_translation_moves_towards_the_reading_end() {
    let mut app = build(1.0, |_| {
        stack()
            .bg(Color::WHITE)
            .child(
                row()
                    .absolute()
                    .left(80.0)
                    .top(20.0)
                    .size(20.0)
                    .bg(Color::BLACK)
                    .translate_inline(30.0),
            )
            .child(
                row()
                    .direction(RTL)
                    .absolute()
                    .left(80.0)
                    .top(80.0)
                    .size(20.0)
                    .bg(Color::BLACK)
                    .translate_inline(30.0),
            )
    });
    let pixels = app.render();
    assert_eq!(pixels.rgb_at(120, 30), [0, 0, 0]);
    assert_eq!(pixels.rgb_at(60, 90), [0, 0, 0]);
    assert_eq!(pixels.rgb_at(90, 90), [255, 255, 255]);
}
