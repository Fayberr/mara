//! Everything that asks where a sticky element is gets the held place: clicks,
//! hover, focus, the accessibility tree, the app, `scroll_into_view` and
//! overlays. And it is painted above what scrolls beneath it.

#[path = "common/sticky.rs"]
mod shared;

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{AccessNode, BoundsRef};
use shared::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[test]
fn clicks_and_hover_go_to_the_held_header_and_not_to_the_row_beneath() {
    for scale in SCALES {
        let (mut app, clicks) = three(scale);
        scroll_to(&mut app, "area", 0.0, 95.0);
        app.click_at(100.0, 10.0);
        app.click_at(100.0, 40.0);
        assert_eq!(clicks.borrow().len(), 2);
        assert_eq!(clicks.borrow()[0], "h0");
        assert!(clicks.borrow()[1].starts_with("r0-"), "{clicks:?}");
        app.move_to(100.0, 10.0);
        app.settle();
        let header = app.find(test_id("h0")).expect("header");
        assert!(app.ui().is_hovered(header));
        assert_eq!(top_pixel(&mut app, scale), [0, 0, 0], "scale {scale}");
        // Scrolling on moves the header's end past the pointer.
        app.move_to(100.0, 100.0);
        scroll_to(&mut app, "area", 0.0, 225.0);
        app.move_to(100.0, 20.0);
        app.settle();
        assert!(
            !app.ui().is_hovered(header),
            "it was pushed out above there"
        );
    }
}

#[test]
fn a_clicked_held_header_takes_the_focus_and_shows_it_there() {
    let (mut app, _) = three(1.0);
    scroll_to(&mut app, "area", 0.0, 95.0);
    app.click_at(100.0, 10.0);
    let header = app.find(test_id("h0")).expect("header");
    assert_eq!(app.ui().focused(), Some(header));
    // Focus moving to it does not scroll: it is in view where it is.
    let area = app.find(test_id("area")).expect("area");
    assert_eq!(app.ui().scroll_offset(area).expect("offset").y, 95.0);
}

#[test]
fn the_accessibility_tree_and_the_app_are_told_the_held_place() {
    for scale in SCALES {
        let place = BoundsRef::default();
        let seen = place.clone();
        let mut app = TestApp::builder()
            .size(200.0, 200.0)
            .scale(scale)
            .build(move |_| {
                column()
                    .height(100.0)
                    .overflow(Overflow::Scroll)
                    .test_id("area")
                    .child(
                        column()
                            .shrink(0.0)
                            .child(
                                row()
                                    .height(20.0)
                                    .sticky_top(8.0)
                                    .test_id("head")
                                    .role(Role::Heading)
                                    .bounds_into(&seen)
                                    .child(text("Title")),
                            )
                            .child(row().height(400.0)),
                    )
            });
        scroll_to(&mut app, "area", 0.0, 150.0);
        let shown = bounds(&app, "head");
        assert!(close(shown.y, 8.0, scale), "scale {scale}: {shown:?}");
        assert_eq!(place.get(), Some(shown));
        let tree = app.ui().access_tree();
        let named = |test: &str| -> AccessNode {
            tree.iter()
                .find(|n| n.test_id.as_deref() == Some(test))
                .expect("node")
                .clone()
        };
        assert_eq!(named("head").bounds, shown);
        let title = tree
            .iter()
            .find(|n| n.name.as_str() == "Title" && n.role == mara_ui::AccessRole::Text)
            .expect("text");
        assert!(title.bounds.y >= shown.y && title.bounds.bottom() <= shown.bottom());
    }
}

#[test]
fn it_is_above_what_scrolls_beneath_and_below_what_lies_over_the_area() {
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let log = clicks.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |_| {
        let note = |name: &'static str| {
            let log = log.clone();
            move || log.borrow_mut().push(name)
        };
        stack()
            .child(
                column()
                    .width(200.0)
                    .height(100.0)
                    .overflow(Overflow::Scroll)
                    .scrollbar(false)
                    .test_id("area")
                    .child(
                        row()
                            .height(30.0)
                            .shrink(0.0)
                            .sticky_top(0.0)
                            .bg(Color::hex(RED))
                            .on_click(note("header")),
                    )
                    // Later in the tree, moved and even faded: all beneath.
                    .child(
                        row()
                            .height(60.0)
                            .shrink(0.0)
                            .translate(0.0, 0.0)
                            .opacity(0.9)
                            .bg(Color::hex(GREEN))
                            .on_click(note("moved")),
                    )
                    .child(row().height(300.0).shrink(0.0).bg(Color::hex(BLUE))),
            )
            .child(
                row()
                    .absolute()
                    .top(0.0)
                    .left(150.0)
                    .size(40.0)
                    .bg(Color::BLACK)
                    .on_click(note("button")),
            )
    });
    scroll_to(&mut app, "area", 0.0, 40.0);
    assert_eq!(app.render().rgb_at(20, 10), rgb(RED));
    assert_eq!(app.render().rgb_at(170, 10), [0, 0, 0]);
    app.click_at(20.0, 10.0);
    app.click_at(170.0, 10.0);
    assert_eq!(*clicks.borrow(), ["header", "button"]);
}

#[test]
fn scroll_into_view_finds_a_held_element_where_it_is() {
    let place = Rc::new(Cell::new(None));
    let out = place.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let scroll = cx.scroll_handle();
        let head = cx.node_ref();
        let far = cx.node_ref();
        out.set(Some((scroll, head, far)));
        column()
            .height(100.0)
            .overflow(Overflow::Scroll)
            .scroll_handle(scroll)
            .test_id("area")
            .child(
                column()
                    .shrink(0.0)
                    .test_id("first")
                    .child(
                        row()
                            .height(20.0)
                            .shrink(0.0)
                            .sticky_top(0.0)
                            .node_ref(head)
                            .test_id("head"),
                    )
                    .child(row().height(200.0).shrink(0.0))
                    .child(row().height(20.0).shrink(0.0).node_ref(far).test_id("far")),
            )
            .child(row().height(400.0).shrink(0.0))
    });
    let (scroll, head, far) = place.get().expect("mounted");
    let offset = |app: &TestApp| {
        let area = app.find(test_id("area")).expect("area");
        app.ui().scroll_offset(area).expect("offset").y
    };
    scroll_to(&mut app, "area", 0.0, 90.0);
    scroll.scroll_into_view(head);
    app.settle();
    assert_eq!(offset(&app), 90.0, "it is in view where it is held");
    // Pushed out above the view: scrolled back just enough.
    scroll_to(&mut app, "area", 0.0, 300.0);
    assert!(bounds(&app, "head").y < 0.0);
    scroll.scroll_into_view(head);
    app.settle();
    assert_eq!(bounds(&app, "head").y, 0.0);
    assert!(offset(&app) < 300.0);
    // An ordinary element is revealed as ever.
    scroll_to(&mut app, "area", 0.0, 0.0);
    scroll.scroll_into_view(far);
    app.settle();
    assert_eq!(bounds(&app, "far").bottom(), 100.0);
}

#[test]
fn it_stays_held_through_an_animated_scroll() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut app = TestApp::builder()
        .size(240.0, 240.0)
        .scale(1.25)
        .build(move |cx| {
            let scroll = cx.scroll_handle();
            out.set(Some(scroll));
            column()
                .height(100.0)
                .overflow(Overflow::Scroll)
                .scroll_handle(scroll)
                .test_id("area")
                .child(
                    column()
                        .shrink(0.0)
                        .child(row().height(20.0).shrink(0.0).sticky_top(0.0).test_id("h"))
                        .child(row().height(900.0).shrink(0.0)),
                )
        });
    handle
        .get()
        .expect("mounted")
        .scroll_to(Point::new(0.0, 600.0));
    let area = app.find(test_id("area")).expect("area");
    let mut seen = 0;
    for _ in 0..40 {
        app.advance(16);
        let offset = app.ui().scroll_offset(area).expect("offset").y;
        assert_eq!(bounds(&app, "h").y, 0.0, "at {offset}");
        seen += u32::from(offset > 0.0 && offset < 600.0);
    }
    assert!(seen > 3, "it glided");
}

#[test]
fn an_overlay_anchored_to_it_follows_the_held_place() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let anchor = cx.node_ref();
        let open = cx.signal(false);
        out.set(Some(open));
        column()
            .child(
                column()
                    .height(100.0)
                    .width(200.0)
                    .overflow(Overflow::Scroll)
                    .test_id("area")
                    .child(
                        column()
                            .shrink(0.0)
                            .child(
                                row()
                                    .height(20.0)
                                    .shrink(0.0)
                                    .sticky_top(0.0)
                                    .node_ref(anchor)
                                    .test_id("h"),
                            )
                            .child(row().height(900.0).shrink(0.0)),
                    ),
            )
            .child(overlay(
                open,
                Overlay::popover().anchor(anchor).gap(0.0),
                |_| row().size(30.0).test_id("pop"),
            ))
    });
    handle.get().expect("mounted").set(true);
    app.settle();
    let before = bounds(&app, "pop");
    scroll_to(&mut app, "area", 0.0, 300.0);
    assert_eq!(bounds(&app, "pop"), before);
}
