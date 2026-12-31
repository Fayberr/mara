//! Sticky elements: where they are held. `TestApp` checks on every frame that
//! the partly updated picture equals a full one.

#[path = "common/sticky.rs"]
mod shared;

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use shared::*;
use std::cell::Cell;
use std::rc::Rc;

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
        assert!(
            close(side.x, 0.0, scale) && close(side.y, 40.0, scale),
            "{side:?}"
        );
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
                column().shrink(0.0).height(300.0).child(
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
                    .child(
                        row()
                            .height(20.0)
                            .margin_y(7.0)
                            .sticky_top(0.0)
                            .test_id("h"),
                    )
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
            assert!(
                close(head.y, area.y, scale),
                "scale {scale}: {head:?} {area:?}"
            );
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
            assert!(
                close(head.y, held, scale),
                "scale {scale} at {offset}: {head:?}"
            );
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
                    .child(each(above, |n| *n, |_, _| row().height(50.0).shrink(0.0)))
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
                                            bar(EDGE)
                                                .width(40.0)
                                                .sticky_left(3.0)
                                                .child(bar(GREEN).width(8.0).sticky_left(20.0)),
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
            assert!(
                close(head.y, 0.0, scale),
                "scale {scale} at {offset}: {head:?}"
            );
        }
        // At the very end the footer is back where layout has it.
        assert!(close(bounds(&app, "foot").bottom(), 94.0, scale));
    }
}

#[test]
fn an_element_that_appears_through_a_list_while_scrolled_is_held_at_once() {
    let shown = Rc::new(Cell::new(None));
    let out = shown.clone();
    let mut app = TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let heads = cx.signal(Vec::<u32>::new());
        out.set(Some(heads));
        column()
            .height(100.0)
            .overflow(Overflow::Scroll)
            .test_id("area")
            // A fragment between the element and the box that holds it.
            .child(each(
                heads,
                |n| *n,
                |_, _| row().height(20.0).shrink(0.0).sticky_top(0.0).test_id("h"),
            ))
            .children((0..30).map(|_| row().height(20.0).shrink(0.0)))
    });
    scroll_to(&mut app, "area", 0.0, 200.0);
    shown.get().expect("mounted").set(vec![1]);
    app.settle();
    assert_eq!(bounds(&app, "h").y, 0.0);
}
