//! `scroll_into_view` and keyboard focus bring an element out from under what
//! is held at the edges of the view.

#[path = "common/sticky.rs"]
mod shared;

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use shared::*;
use std::cell::Cell;
use std::rc::Rc;

const ROW: u32 = 0xe8a33d;
const ALL: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

fn block(height: f32) -> Element {
    row().height(height).shrink(0.0)
}

fn offset(app: &TestApp, id: &str) -> Point {
    let node = app.find(test_id(id)).expect("area");
    app.ui().scroll_offset(node).expect("offset")
}

/// Every pixel of the row's left half shows its color, with as many rows of
/// pixels as its height is worth.
fn shows_all(app: &mut TestApp, id: &str, scale: f32) {
    let at = bounds(app, id);
    let pixels = app.render();
    let x = ((at.x + 3.0) * scale) as u32;
    let (from, to) = ((at.y - 3.0) * scale, (at.bottom() + 3.0) * scale);
    let seen = (from.max(0.0) as u32..to as u32)
        .filter(|&y| y < pixels.height && pixels.rgb_at(x, y) == rgb(ROW))
        .count() as f32;
    assert!(
        seen >= (at.height * scale).floor(),
        "scale {scale}: {seen} rows of {id} at {at:?} show"
    );
}

/// Elements of the given heights stacked at the top and at the bottom of a 200
/// high area, with 30 rows between them.
fn stacked(
    scale: f32,
    tops: &'static [f32],
    bottoms: &'static [f32],
) -> (TestApp, ScrollHandle, Vec<NodeRef>) {
    let out = Rc::new(Cell::new(None));
    let set = out.clone();
    let app = TestApp::builder()
        .size(240.0, 240.0)
        .scale(scale)
        .build(move |cx| {
            let scroll = cx.scroll_handle();
            let refs: Vec<NodeRef> = (0..30).map(|_| cx.node_ref()).collect();
            let mut area = column()
                .width(200.0)
                .height(200.0)
                .overflow(Overflow::Scroll)
                .scrollbar(false)
                .scroll_handle(scroll)
                .test_id("area");
            let mut at = 0.0;
            for &height in tops {
                area = area.child(block(height).sticky_top(at).bg(Color::hex(RED)));
                at += height;
            }
            for (n, &node) in refs.iter().enumerate() {
                area = area.child(
                    block(20.0)
                        .bg(Color::hex(ROW))
                        .margin_y(1.0)
                        .node_ref(node)
                        .focusable(true)
                        .test_id(format!("r{n}")),
                );
            }
            let mut at: f32 = bottoms.iter().sum();
            for &height in bottoms {
                at -= height;
                area = area.child(block(height).sticky_bottom(at).bg(Color::hex(BLUE)));
            }
            set.set(Some((scroll, refs)));
            column().child(area)
        });
    let (scroll, refs) = out.take().expect("mounted");
    (app, scroll, refs)
}

#[test]
fn a_row_ends_up_between_what_is_held_above_and_below() {
    for scale in ALL {
        for (tops, bottoms) in [
            (&[30.0][..], &[][..]),
            (&[], &[30.0]),
            (&[30.0, 25.0], &[21.0]),
            (
                &[9.0, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0],
                &[9.0, 9.0, 9.0, 9.0, 9.0],
            ),
        ] {
            let (mut app, scroll, refs) = stacked(scale, tops, bottoms);
            for n in [15, 3, 20, 14, 29, 0, 12] {
                scroll.scroll_into_view(refs[n]);
                app.settle();
                shows_all(&mut app, &format!("r{n}"), scale);
            }
        }
    }
}

#[test]
fn it_scrolls_no_further_than_needed_and_not_at_all_for_a_row_that_shows() {
    let (mut app, scroll, refs) = stacked(1.0, &[30.0], &[20.0]);
    scroll_to(&mut app, "area", 0.0, 300.0);
    scroll.scroll_into_view(refs[5]);
    app.settle();
    assert_eq!(bounds(&app, "r5").y, 30.0);
    let before = offset(&app, "area");
    scroll.scroll_into_view(refs[6]);
    app.settle();
    assert_eq!(offset(&app, "area"), before);
    scroll.scroll_into_view(refs[20]);
    app.settle();
    assert_eq!(bounds(&app, "r20").bottom(), 180.0);
}

#[test]
fn tab_goes_around_what_is_held() {
    for scale in ALL {
        let (mut app, _, _) = stacked(scale, &[30.0, 20.0], &[30.0]);
        for n in 0..20 {
            app.key("Tab");
            app.settle();
            shows_all(&mut app, &format!("r{n}"), scale);
        }
        for n in (0..19).rev() {
            app.key("Shift+Tab");
            app.settle();
            shows_all(&mut app, &format!("r{n}"), scale);
        }
    }
}

#[test]
fn the_header_of_the_section_it_ends_up_in_counts() {
    for scale in ALL {
        for (s, n) in [(0, 9), (1, 0), (1, 9), (0, 0)] {
            let node = Rc::new(Cell::new(None));
            let out = node.clone();
            let mut app = TestApp::builder()
                .size(240.0, 240.0)
                .scale(scale)
                .build(move |cx| {
                    let scroll = cx.scroll_handle();
                    let target = cx.node_ref();
                    out.set(Some((scroll, target)));
                    let mut area = column()
                        .width(200.0)
                        .height(150.0)
                        .overflow(Overflow::Scroll)
                        .scroll_handle(scroll)
                        .test_id("area");
                    for section in 0..3 {
                        let mut part = column()
                            .shrink(0.0)
                            .child(block(30.0).sticky_top(0.0).bg(Color::hex(RED)));
                        for row in 0..10 {
                            let mut item = block(20.0);
                            if (section, row) == (s, n) {
                                item = item.bg(Color::hex(ROW)).node_ref(target).test_id("row");
                            }
                            part = part.child(item);
                        }
                        area = area.child(part);
                    }
                    column().child(area)
                });
            let (scroll, target) = node.get().expect("mounted");
            for from in [10_000.0, 0.0] {
                scroll_to(&mut app, "area", 0.0, from);
                scroll.scroll_into_view(target);
                app.settle();
                shows_all(&mut app, "row", scale);
            }
        }
    }
}

/// A table with a header row and a first column that both stay.
#[test]
fn a_cell_clears_the_header_row_and_the_first_column() {
    let refs = Rc::new(Cell::new(None));
    let out = refs.clone();
    let mut app = TestApp::builder().size(240.0, 240.0).build(move |cx| {
        let scroll = cx.scroll_handle();
        let (cell, first) = (cx.node_ref(), cx.node_ref());
        out.set(Some((scroll, cell, first)));
        let mut area = column()
            .width(200.0)
            .height(150.0)
            .overflow(Overflow::Scroll)
            .scroll_handle(scroll)
            .test_id("area");
        for r in 0..20 {
            let mut line = row().width(800.0).shrink(0.0);
            if r == 0 {
                line = line.sticky_top(0.0).bg(Color::hex(RED));
            }
            for c in 0..10 {
                let mut item = row().width(80.0).height(25.0).shrink(0.0);
                if c == 0 {
                    item = item.sticky_left(0.0).bg(Color::hex(BLUE));
                }
                if (r, c) == (5, 3) {
                    item = item.node_ref(cell).test_id("cell");
                }
                if (r, c) == (5, 0) {
                    item = item.node_ref(first).test_id("first");
                }
                line = line.child(item);
            }
            area = area.child(line);
        }
        column().child(area)
    });
    let (scroll, cell, first) = refs.get().expect("mounted");
    scroll_to(&mut app, "area", 600.0, 350.0);
    scroll.scroll_into_view(cell);
    app.settle();
    let at = bounds(&app, "cell");
    assert_eq!((at.x, at.y), (80.0, 25.0));
    // A cell of the held column is beside nothing, yet still below the header.
    scroll_to(&mut app, "area", 600.0, 350.0);
    scroll.scroll_into_view(first);
    app.settle();
    let at = bounds(&app, "first");
    assert_eq!((at.x, at.y), (0.0, 25.0));
    assert_eq!(offset(&app, "area").x, 600.0);
}

#[test]
fn nested_areas_each_clear_their_own_header() {
    for scale in ALL {
        let mut app = TestApp::builder()
            .size(240.0, 240.0)
            .scale(scale)
            .build(move |_| {
                let mut inner = column()
                    .height(120.0)
                    .shrink(0.0)
                    .overflow(Overflow::Scroll)
                    .test_id("inner")
                    .child(block(25.0).sticky_top(0.0).bg(Color::hex(BLUE)));
                for n in 0..20 {
                    inner = inner.child(
                        block(20.0)
                            .bg(Color::hex(ROW))
                            .margin_y(1.0)
                            .focusable(true)
                            .test_id(format!("r{n}")),
                    );
                }
                let outer = column()
                    .width(200.0)
                    .height(100.0)
                    .overflow(Overflow::Scroll)
                    .test_id("outer")
                    .child(block(30.0).sticky_top(0.0).bg(Color::hex(RED)))
                    .child(block(90.0))
                    .child(inner)
                    .child(block(300.0));
                column().child(outer)
            });
        for n in 0..20 {
            app.key("Tab");
            app.settle();
            shows_all(&mut app, &format!("r{n}"), scale);
        }
        scroll_to(&mut app, "outer", 0.0, 400.0);
        for n in (0..19).rev() {
            app.key("Shift+Tab");
            app.settle();
            shows_all(&mut app, &format!("r{n}"), scale);
        }
    }
}

#[test]
fn a_part_of_a_tall_row_of_a_virtual_list_clears_the_header_of_its_row() {
    for scale in ALL {
        let mut app = TestApp::builder()
            .size(240.0, 240.0)
            .scale(scale)
            .build(move |cx| {
                let items = cx.signal((0..50).collect::<Vec<u32>>());
                virtual_list(
                    items,
                    270.0,
                    |n: &u32| *n,
                    move |_, item| {
                        let n = item.get_untracked();
                        let mut group = column()
                            .shrink(0.0)
                            .child(block(30.0).sticky_top(0.0).bg(Color::hex(RED)));
                        for part in 0..12 {
                            group = group.child(
                                block(20.0)
                                    .bg(Color::hex(ROW))
                                    .margin_y(1.0)
                                    .focusable(true)
                                    .test_id(format!("p{n}-{part}")),
                            );
                        }
                        group
                    },
                )
                .height(200.0)
                .width(200.0)
                .test_id("list")
            });
        for step in 0..30 {
            app.key("Tab");
            app.settle();
            shows_all(&mut app, &format!("p{}-{}", step / 12, step % 12), scale);
        }
        for step in (0..29).rev() {
            app.key("Shift+Tab");
            app.settle();
            shows_all(&mut app, &format!("p{}-{}", step / 12, step % 12), scale);
        }
    }
}

#[test]
fn a_header_that_fills_the_view_does_not_push_the_row_out_of_it() {
    let (mut app, scroll, refs) = stacked(1.0, &[250.0], &[]);
    scroll.scroll_into_view(refs[10]);
    app.settle();
    let at = bounds(&app, "r10");
    assert!(at.y >= 0.0 && at.bottom() <= 200.0, "{at:?}");
}
