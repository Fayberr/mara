//! Sticky elements: where they are held, what they lie above, and that
//! everything which asks for their place gets the held one. `TestApp` checks
//! on every frame that the partly updated picture equals a full one.

use mara_reactive::Scope;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{AccessNode, BoundsRef};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

const RED: u32 = 0xd12f2f;
const GREEN: u32 = 0x2f9e44;
const BLUE: u32 = 0x1c5fd1;
const HEADERS: [u32; 3] = [RED, GREEN, BLUE];
const EDGE: u32 = 0x555566;

fn rgb(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app
        .find(test_id(id))
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()));
    app.ui().bounds(node).expect("bounds")
}

fn scroll_to(app: &mut TestApp, id: &str, x: f32, y: f32) {
    let node = app.find(test_id(id)).expect("scroll area");
    app.ui_mut().set_scroll_offset(node, Point::new(x, y));
    app.settle();
}

fn close(a: f32, b: f32, scale: f32) -> bool {
    // Whole device pixels, so a box may sit up to one of them off.
    (a - b).abs() <= 1.01 / scale
}

/// Three sections of a 30 high header and ten 20 high rows, in a 200 by 200
/// area with a border of 2.
fn sections(clicks: Rc<RefCell<Vec<String>>>) -> impl Fn(Scope) -> Element {
    move |_| {
        let mut area = column()
            .width(200.0)
            .height(200.0)
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .border(2.0, Color::hex(EDGE))
            .test_id("area");
        for (s, color) in HEADERS.into_iter().enumerate() {
            let log = clicks.clone();
            let mut section = column().shrink(0.0).test_id(format!("s{s}")).child(
                row()
                    .height(30.0)
                    .shrink(0.0)
                    .sticky_top(0.0)
                    .bg(Color::hex(color))
                    .hover(|h| h.bg(Color::BLACK))
                    .test_id(format!("h{s}"))
                    .role(Role::Button)
                    .on_click(move || log.borrow_mut().push(format!("h{s}"))),
            );
            for n in 0..10 {
                let log = clicks.clone();
                section = section.child(
                    row()
                        .height(20.0)
                        .shrink(0.0)
                        .test_id(format!("r{s}-{n}"))
                        .on_click(move || log.borrow_mut().push(format!("r{s}-{n}")))
                        .child(text(format!("row {n}"))),
                );
            }
            area = area.child(section);
        }
        column().child(area)
    }
}

fn three(scale: f32) -> (TestApp, Rc<RefCell<Vec<String>>>) {
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let app = TestApp::builder()
        .size(240.0, 240.0)
        .scale(scale)
        .build(sections(clicks.clone()));
    (app, clicks)
}

/// The color just inside the top border.
fn top_pixel(app: &mut TestApp, scale: f32) -> [u8; 3] {
    let inside = (2.0_f32 * scale).floor().max(1.0) as u32;
    app.render().rgb_at((100.0 * scale) as u32, inside)
}

#[test]
fn a_header_is_held_until_the_end_of_its_section_pushes_it_out() {
    for scale in SCALES {
        let (mut app, _) = three(scale);
        assert!(close(bounds(&app, "h0").y, 2.0, scale));
        assert!(close(bounds(&app, "h1").y, 232.0, scale));
        let mut held = None;
        // Every section is 230 high. Odd steps land between device pixels.
        let mut offset = 0.0;
        while offset <= 470.0 {
            scroll_to(&mut app, "area", 0.0, offset);
            let h0 = bounds(&app, "h0");
            if offset <= 199.0 {
                // The same pixel at every offset: no jitter.
                assert_eq!(*held.get_or_insert(h0), h0, "scale {scale} at {offset}");
                assert!(close(h0.y, 2.0, scale));
            } else if offset <= 228.0 {
                let end = bounds(&app, "s0").bottom();
                assert!(
                    (h0.bottom() - end).abs() < 1e-3,
                    "scale {scale} at {offset}: {h0:?} parts from its section ending at {end}"
                );
                assert!(close(h0.y, 2.0 + 200.0 - offset, scale));
            }
            // Some header always covers the top, so no row ever shows above one.
            let top = top_pixel(&mut app, scale);
            assert!(
                HEADERS.map(rgb).contains(&top),
                "scale {scale} at {offset}: {top:?} at the top"
            );
            offset += 3.7;
        }
        assert!(close(bounds(&app, "h2").y, 2.0, scale), "scale {scale}");
    }
}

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
        assert!(!app.ui().is_hovered(header), "it was pushed out above there");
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
fn every_edge_holds_and_a_table_corner_stays_in_its_corner() {
    for scale in SCALES {
        let mut app = TestApp::builder()
            .size(200.0, 200.0)
            .scale(scale)
            .build(|_| {
                // A table of 10 by 20 cells of 50 by 20, with its heads and a
                // totals row and column.
                let cell = |id: String| {
                    row()
                        .width(50.0)
                        .height(20.0)
                        .shrink(0.0)
                        .bg(Color::WHITE)
                        .test_id(id)
                };
                let line = |r: usize| {
                    let mut line = row().shrink(0.0).width(500.0);
                    for c in 0..10 {
                        let mut one = cell(format!("c{r}-{c}"));
                        if c == 0 {
                            one = one.sticky_left(0.0);
                        }
                        if c == 9 {
                            one = one.sticky_right(0.0);
                        }
                        line = line.child(one);
                    }
                    line
                };
                let mut table = column().shrink(0.0).width(500.0);
                for r in 0..20 {
                    let mut line = line(r);
                    if r == 0 {
                        line = line.sticky_top(0.0).z_index(1);
                    }
                    if r == 19 {
                        line = line.sticky_bottom(0.0).z_index(1);
                    }
                    table = table.child(line);
                }
                column()
                    .width(160.0)
                    .height(120.0)
                    .overflow(Overflow::Scroll)
                    .test_id("area")
                    .child(table)
            });
        for (x, y) in [(0.0, 0.0), (37.0, 53.0), (170.0, 131.0), (340.0, 280.0)] {
            scroll_to(&mut app, "area", x, y);
            for (id, left, top) in [
                ("c0-0", 0.0, 0.0),
                ("c0-9", 110.0, 0.0),
                ("c19-0", 0.0, 100.0),
                ("c19-9", 110.0, 100.0),
            ] {
                let at = bounds(&app, id);
                assert!(
                    close(at.x, left, scale) && close(at.y, top, scale),
                    "scale {scale}, offset {x} {y}: {id} at {at:?}"
                );
            }
        }
        // A cell in the middle of the first column moves down, not sideways.
        scroll_to(&mut app, "area", 100.0, 40.0);
        let side = bounds(&app, "c4-0");
        assert!(close(side.x, 0.0, scale) && close(side.y, 40.0, scale), "{side:?}");
    }
}

#[test]
fn a_footer_pushed_down_by_an_auto_margin_is_still_held() {
    let mut app = TestApp::builder().size(200.0, 200.0).build(|_| {
        column()
            .height(100.0)
            .overflow(Overflow::Scroll)
            .test_id("area")
            .child(
                column()
                    .shrink(0.0)
                    .height(300.0)
                    .child(
                        row()
                            .margin_top(auto())
                            .margin_bottom(6.0)
                            .height(20.0)
                            .shrink(0.0)
                            .sticky_bottom(4.0)
                            .test_id("foot"),
                    ),
            )
    });
    assert_eq!(bounds(&app, "foot").y, 100.0 - 4.0 - 20.0);
    scroll_to(&mut app, "area", 0.0, 200.0);
    assert_eq!(bounds(&app, "foot").y, 74.0);
}

#[test]
fn margins_keep_their_distance_from_the_parent() {
    let mut app = TestApp::builder().size(200.0, 200.0).build(|_| {
        column()
            .height(100.0)
            .overflow(Overflow::Scroll)
            .test_id("area")
            .child(
                column()
                    .shrink(0.0)
                    .padding((5.0, 0.0))
                    .test_id("wrap")
                    .child(row().height(20.0).margin_y(7.0).sticky_top(0.0).test_id("h"))
                    .child(row().height(100.0)),
            )
            .child(row().height(200.0).shrink(0.0))
    });
    let wrap = bounds(&app, "wrap");
    scroll_to(&mut app, "area", 0.0, 130.0);
    let h = bounds(&app, "h");
    // Padding 5 and margin 7 stay between it and the end of the box.
    assert_eq!(h.bottom(), wrap.height - 130.0 - 5.0 - 7.0);
}

#[test]
fn without_a_scrolling_ancestor_nothing_happens() {
    let on = Rc::new(Cell::new(None));
    let out = on.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let inset = cx.signal(30.0_f32);
        out.set(Some(inset));
        column()
            .child(row().height(20.0).sticky_top(50.0).test_id("plain"))
            .child(
                column()
                    .height(100.0)
                    .overflow(Overflow::Hidden)
                    .child(row().height(20.0).sticky_top_rx(inset).test_id("hidden"))
                    .child(row().height(100.0).shrink(0.0)),
            )
    });
    assert_eq!(bounds(&app, "plain").y, 0.0);
    // Hidden overflow is a scroll container, as in CSS.
    assert_eq!(bounds(&app, "hidden").y, 50.0);
    let inset = on.get().expect("mounted");
    inset.set(f32::NAN);
    app.settle();
    assert_eq!(bounds(&app, "hidden").y, 20.0);
    inset.set(10.0);
    app.settle();
    assert_eq!(bounds(&app, "hidden").y, 30.0);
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
fn a_sticky_scrolling_area_holds_its_own_header_and_nests_in_another() {
    for scale in SCALES {
        let mut app = TestApp::builder()
            .size(200.0, 200.0)
            .scale(scale)
            .build(|_| {
                let inner = column()
                    .height(80.0)
                    .shrink(0.0)
                    .overflow(Overflow::Scroll)
                    .sticky_top(24.0)
                    .bg(Color::WHITE)
                    .test_id("inner")
                    .child(
                        row()
                            .height(16.0)
                            .shrink(0.0)
                            .sticky_top(0.0)
                            .bg(Color::hex(GREEN))
                            .test_id("inner-head"),
                    )
                    .child(row().height(300.0).shrink(0.0));
                column()
                    .height(150.0)
                    .overflow(Overflow::Scroll)
                    .test_id("outer")
                    .child(
                        column()
                            .shrink(0.0)
                            .child(
                                row()
                                    .height(24.0)
                                    .shrink(0.0)
                                    .sticky_top(0.0)
                                    .bg(Color::hex(RED))
                                    .test_id("outer-head")
                                    // Sticky inside sticky, in the same area.
                                    .child(
                                        row()
                                            .size(10.0)
                                            .sticky_left(0.0)
                                            .sticky_top(2.0)
                                            .test_id("mark"),
                                    ),
                            )
                            .child(row().height(40.0).shrink(0.0))
                            .child(inner)
                            .child(row().height(400.0).shrink(0.0)),
                    )
            });
        for (outer, inner) in [(0.0, 0.0), (100.0, 0.0), (100.0, 57.0), (260.0, 120.0)] {
            scroll_to(&mut app, "outer", 0.0, outer);
            scroll_to(&mut app, "inner", 0.0, inner);
            let area = bounds(&app, "inner");
            let head = bounds(&app, "inner-head");
            assert!(close(area.y, (64.0 - outer).max(24.0), scale), "{area:?}");
            assert!(close(head.y, area.y, scale), "scale {scale}: {head:?} {area:?}");
            assert!(close(bounds(&app, "mark").y, 2.0_f32.max(-outer), scale));
        }
    }
}

#[test]
fn a_sticky_element_in_a_row_of_a_virtual_list_stays_in_that_row() {
    for scale in SCALES {
        let mut app = TestApp::builder()
            .size(200.0, 200.0)
            .scale(scale)
            .build(|cx| {
                let items = cx.signal((0..500u32).collect::<Vec<_>>());
                virtual_list(
                    items,
                    100.0,
                    |n| *n,
                    |_, n| {
                        let n = n.get_untracked();
                        column()
                            .height(100.0)
                            // The row itself has nowhere to go.
                            .sticky_top(0.0)
                            .test_id(format!("row{n}"))
                            .child(
                                row()
                                    .height(20.0)
                                    .sticky_top(0.0)
                                    .bg(Color::hex(HEADERS[n as usize % 3]))
                                    .test_id(format!("head{n}")),
                            )
                    },
                )
                .height(200.0)
                .test_id("list")
            });
        for offset in [0.0, 30.0, 79.0, 90.0, 1234.0, 20_030.0] {
            scroll_to(&mut app, "list", 0.0, offset);
            let first = (offset / 100.0) as u32;
            let row = bounds(&app, &format!("row{first}"));
            let head = bounds(&app, &format!("head{first}"));
            assert!(close(row.y, -(offset % 100.0), scale), "{row:?}");
            let held = 0.0_f32.min(row.bottom() - 20.0).max(row.y);
            assert!(close(head.y, held, scale), "scale {scale} at {offset}: {head:?}");
        }
    }
}

#[test]
fn resizing_and_changing_content_keep_it_held() {
    let rows = Rc::new(Cell::new(None));
    let out = rows.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let above = cx.signal(vec![0_u32]);
        out.set(Some(above));
        column()
            .full()
            .overflow(Overflow::Scroll)
            .scrollbar(false)
            .test_id("area")
            .child(
                column()
                    .shrink(0.0)
                    .child(each(
                        above,
                        |n| *n,
                        |_, _| row().height(50.0).shrink(0.0),
                    ))
                    .child(
                        row()
                            .height(20.0)
                            .shrink(0.0)
                            .sticky_top(0.0)
                            .sticky_bottom(0.0)
                            .bg(Color::hex(RED))
                            .test_id("h"),
                    )
                    .child(row().height(500.0).shrink(0.0).bg(Color::hex(BLUE))),
            )
    });
    let above = rows.get().expect("mounted");
    scroll_to(&mut app, "area", 0.0, 80.0);
    assert_eq!(bounds(&app, "h").y, 0.0);
    // Content arriving above moves its own place below the view: held at the
    // bottom edge now.
    above.set((0..20).collect());
    app.settle();
    assert_eq!(bounds(&app, "h").y, 180.0);
    app.resize(200.0, 120.0);
    app.settle();
    assert_eq!(bounds(&app, "h").y, 100.0);
    above.set(Vec::new());
    app.settle();
    assert_eq!(bounds(&app, "h").y, 0.0);
    app.set_scale(1.5);
    app.settle();
    assert_eq!(bounds(&app, "h").y, 0.0);
    assert_eq!(app.render().rgb_at(50, 0), rgb(RED));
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
                        .child(
                            row()
                                .height(20.0)
                                .shrink(0.0)
                                .sticky_top(0.0)
                                .test_id("h"),
                        )
                        .child(row().height(900.0).shrink(0.0)),
                )
        });
    handle.get().expect("mounted").scroll_to(Point::new(0.0, 600.0));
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

/// Painting skips what is out of view by what it remembered of it. That must
/// hold for elements that are somewhere else at every offset.
#[test]
fn what_is_skipped_as_out_of_view_is_what_a_fresh_walk_leaves_out() {
    for scale in SCALES {
        let mut app = TestApp::builder()
            .size(200.0, 160.0)
            .scale(scale)
            .build(|_| {
                let bar = |color: u32| {
                    row()
                        .height(14.0)
                        .shrink(0.0)
                        .bg(Color::hex(color))
                        // Reaches far out of its own box.
                        .shadow(Shadow::new(0.0, 6.0, 4.0, Color::BLACK))
                };
                let mut content = column().shrink(0.0).width(300.0);
                for n in 0..24 {
                    let section = column()
                        .shrink(0.0)
                        .margin_bottom(7.0)
                        .child(bar(HEADERS[n % 3]).sticky_top(0.0))
                        .child(
                            // Wrappers between the area and the element.
                            column().shrink(0.0).child(
                                column()
                                    .shrink(0.0)
                                    .child(row().height(90.0).shrink(0.0))
                                    .child(
                                        row().shrink(0.0).child(
                                            bar(EDGE).width(40.0).sticky_left(3.0).child(
                                                bar(GREEN).width(8.0).sticky_left(20.0),
                                            ),
                                        ),
                                    )
                                    .child(row().height(40.0).shrink(0.0)),
                            ),
                        )
                        .child(bar(0x999999).sticky_bottom(0.0));
                    content = content.child(column().shrink(0.0).child(section));
                }
                column()
                    .height(160.0)
                    .width(200.0)
                    .overflow(Overflow::Scroll)
                    .test_id("area")
                    .child(content)
            });
        let max = {
            let area = app.find(test_id("area")).expect("area");
            app.ui().scroll_max(area).expect("max")
        };
        let mut at = 0.0_f32;
        for step in 0..60 {
            // Small steps and jumps, forward and back.
            at = if step % 7 == 6 {
                (at + 1271.0) % max.y
            } else {
                (at + if step % 3 == 2 { -9.0 } else { 23.0 }).clamp(0.0, max.y)
            };
            scroll_to(&mut app, "area", (step % 5) as f32 * 13.0, at);
            let kept = app.render().clone();
            let now = app.now();
            app.ui_mut().repaint_from_scratch(now);
            assert!(
                *app.render() == kept,
                "scale {scale}, step {step} at {at}: something was left out"
            );
        }
    }
}

#[test]
fn a_child_of_the_scrolling_element_is_held_through_all_of_its_content() {
    for scale in SCALES {
        let mut app = TestApp::builder()
            .size(200.0, 200.0)
            .scale(scale)
            .build(|_| {
                let bar = |id: &str| row().height(20.0).shrink(0.0).test_id(id.to_owned());
                column()
                    .height(100.0)
                    .padding((6.0, 0.0))
                    .overflow(Overflow::Scroll)
                    .test_id("area")
                    .child(row().height(40.0).shrink(0.0))
                    .child(bar("head").sticky_top(0.0))
                    .children((0..30).map(|_| row().height(20.0).shrink(0.0)))
                    .child(bar("foot").sticky_bottom(0.0))
            });
        // Padding is scrolled past: the distance counts from the border.
        assert!(close(bounds(&app, "head").y, 46.0, scale));
        assert!(close(bounds(&app, "foot").bottom(), 100.0, scale));
        for offset in [46.0, 47.3, 300.0, 601.0, 9999.0] {
            scroll_to(&mut app, "area", 0.0, offset);
            let head = bounds(&app, "head");
            assert!(close(head.y, 0.0, scale), "scale {scale} at {offset}: {head:?}");
        }
        // At the very end the footer is back where layout has it.
        assert!(close(bounds(&app, "foot").bottom(), 94.0, scale));
    }
}
