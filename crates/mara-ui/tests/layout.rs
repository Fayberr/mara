//! Layout numbers for flex, grid, absolute, percent, text and scrolling.

mod common;

use common::Harness;
use mara_text::{Constraints, TextStyle, TextSystem};
use mara_types::{Key, Modifiers, WindowEvent};
use mara_ui::prelude::*;
use mara_ui::{Point, Rect};
use std::cell::Cell;
use std::rc::Rc;

fn cell(id: &'static str) -> Element {
    row().test_id(id)
}

fn assert_rect(ui: &Harness, id: &str, expected: (f32, f32, f32, f32)) {
    let r = ui.bounds(id);
    let (x, y, w, h) = expected;
    for (got, want) in [(r.x, x), (r.y, y), (r.width, w), (r.height, h)] {
        assert!(
            (got - want).abs() < 0.01,
            "{id}: {r:?}, wanted {expected:?}"
        );
    }
}

#[test]
fn flex_grows_in_proportion() {
    let ui = Harness::new(|_| {
        row()
            .width(290.0)
            .height(40.0)
            .gap(10.0)
            .child(cell("a").grow(1.0).basis(0.0))
            .child(cell("b").grow(2.0).basis(0.0))
            .child(cell("c").width(60.0))
    });
    assert_rect(&ui, "a", (0.0, 0.0, 70.0, 40.0));
    assert_rect(&ui, "b", (80.0, 0.0, 140.0, 40.0));
    assert_rect(&ui, "c", (230.0, 0.0, 60.0, 40.0));
}

#[test]
fn padding_margin_alignment_and_wrapping() {
    let ui = Harness::new(|_| {
        column()
            .width(200.0)
            .padding((10.0, 20.0))
            .child(cell("stretched").height(10.0))
            .child(cell("centered").size(40.0).align_self(Align::Center))
            .child(cell("pushed").size(10.0).margin_left(auto()))
            .child(
                row()
                    .wrap(true)
                    .gap(10.0)
                    .child(cell("w1").size(70.0))
                    .child(cell("w2").size(70.0))
                    .child(cell("w3").size(70.0)),
            )
    });
    assert_rect(&ui, "stretched", (20.0, 10.0, 160.0, 10.0));
    assert_rect(&ui, "centered", (80.0, 20.0, 40.0, 40.0));
    assert_rect(&ui, "pushed", (170.0, 60.0, 10.0, 10.0));
    assert_rect(&ui, "w2", (100.0, 70.0, 70.0, 70.0));
    assert_rect(&ui, "w3", (20.0, 150.0, 70.0, 70.0));
}

#[test]
fn grid_tracks_and_placement() {
    let ui = Harness::new(|_| {
        grid()
            .width(500.0)
            .grid_columns([100.0.into(), fr(1.0), fr(3.0)])
            .grid_rows([30.0, 40.0])
            .gap(10.0)
            .child(cell("a"))
            .child(cell("b"))
            .child(cell("c"))
            .child(cell("wide").grid_column((2, 4)).grid_row(2))
    });
    assert_rect(&ui, "a", (0.0, 0.0, 100.0, 30.0));
    assert_rect(&ui, "b", (110.0, 0.0, 95.0, 30.0));
    assert_rect(&ui, "c", (215.0, 0.0, 285.0, 30.0));
    assert_rect(&ui, "wide", (110.0, 40.0, 390.0, 40.0));
}

#[test]
fn auto_fill_columns_follow_the_width() {
    let mut ui = Harness::sized(
        |_| {
            grid()
                .grid_columns(Tracks::auto_fill(100.0))
                .align_content(Justify::Start)
                .children((0..4).map(|i| row().height(10.0).test_id(format!("t{i}"))))
        },
        420.0,
        300.0,
    );
    assert_rect(&ui, "t3", (315.0, 0.0, 105.0, 10.0));
    ui.send(WindowEvent::Resized(Size::new(220.0, 300.0)));
    assert_rect(&ui, "t3", (110.0, 10.0, 110.0, 10.0));
}

#[test]
fn absolute_and_percent() {
    let ui = Harness::new(|_| {
        column()
            .width(400.0)
            .height(200.0)
            .test_id("parent")
            .child(cell("half").width(pct(50.0)).height(pct(25.0)))
            .child(cell("corner").absolute().top(10.0).right(20.0).size(30.0))
            .child(cell("fill").absolute().inset(5.0))
            .child(cell("after").height(10.0))
    });
    assert_rect(&ui, "half", (0.0, 0.0, 200.0, 50.0));
    assert_rect(&ui, "corner", (350.0, 10.0, 30.0, 30.0));
    assert_rect(&ui, "fill", (5.0, 5.0, 390.0, 190.0));
    // Absolute siblings take no room.
    assert_rect(&ui, "after", (0.0, 50.0, 400.0, 10.0));
}

#[test]
fn the_root_element_fills_the_window_and_follows_resizes() {
    let mut ui = Harness::new(|_| {
        column()
            .test_id("root")
            .child(cell("top").height(40.0))
            .child(spacer())
            .child(cell("bottom").height(20.0))
    });
    assert_rect(&ui, "root", (0.0, 0.0, 800.0, 600.0));
    assert_rect(&ui, "bottom", (0.0, 580.0, 800.0, 20.0));
    ui.send(WindowEvent::Resized(Size::new(300.0, 200.0)));
    assert_rect(&ui, "bottom", (0.0, 180.0, 300.0, 20.0));
    ui.send(WindowEvent::ScaleFactorChanged(2.0));
    // Logical layout stays, the scene doubles.
    assert_rect(&ui, "bottom", (0.0, 180.0, 300.0, 20.0));
    assert_eq!(ui.ui.scene().size, (600, 400));
}

#[test]
fn stacks_are_as_large_as_their_largest_child() {
    let ui = Harness::new(|_| {
        row().align(Align::Start).child(
            stack()
                .center()
                .test_id("stack")
                .child(cell("big").size(40.0))
                .child(cell("small").size(10.0))
                .child(cell("badge").absolute().top(0.0).right(0.0).size(8.0)),
        )
    });
    assert_rect(&ui, "stack", (0.0, 0.0, 40.0, 40.0));
    assert_rect(&ui, "big", (0.0, 0.0, 40.0, 40.0));
    assert_rect(&ui, "small", (15.0, 15.0, 10.0, 10.0));
    assert_rect(&ui, "badge", (32.0, 0.0, 8.0, 8.0));
}

/// What mara-text itself says about a paragraph in the test fonts.
fn measured(text: &'static str, size: f32, width: Option<f32>) -> (Size, f32) {
    let mut system = TextSystem::with_fonts_only(common::fonts());
    let style = TextStyle {
        size,
        ..TextStyle::default()
    };
    let constraints = Constraints {
        max_width: width,
        scale: 1.0,
    };
    let layout = system.layout(&text.into(), &style, constraints);
    (layout.size(), layout.first_baseline())
}

#[test]
fn text_measures_wraps_and_inherits() {
    let ui = Harness::new(|_| {
        column()
            .font_size(20.0)
            .align(Align::Start)
            .child(text("hello").test_id("one"))
            .child(text("aaaa bbbb cccc").width(80.0).test_id("wrapped"))
            .child(
                text("aaaa bbbb cccc")
                    .width(80.0)
                    .max_lines(2)
                    .test_id("cut"),
            )
            .child(
                text("aaaa bbbb")
                    .text_wrap(false)
                    .width(20.0)
                    .test_id("nowrap"),
            )
            .child(
                row()
                    .align(Align::Baseline)
                    .child(text("x").font_size(40.0).test_id("large"))
                    .child(text("y").test_id("normal")),
            )
    });
    let (hello, _) = measured("hello", 20.0, None);
    let line = hello.height;
    assert!(line > 20.0 && line < 30.0);
    assert_rect(&ui, "one", (0.0, 0.0, hello.width, line));
    assert_rect(&ui, "wrapped", (0.0, line, 80.0, 3.0 * line));
    assert_eq!(ui.bounds("cut").height, 2.0 * line);
    assert_eq!(ui.bounds("nowrap").height, line);
    let drop = ui.bounds("normal").y - ui.bounds("large").y;
    let wanted = measured("x", 40.0, None).1 - measured("y", 20.0, None).1;
    assert!((drop - wanted).abs() < 0.01, "{drop} != {wanted}");
}

#[test]
fn centered_text_does_not_stretch_its_box() {
    let ui = Harness::new(|_| {
        stack()
            .center()
            .text_align(TextAlign::Center)
            .child(row().test_id("box").child("abcd"))
    });
    assert_eq!(ui.bounds("box").width, measured("abcd", 14.0, None).0.width);
}

#[test]
fn aligned_text_is_laid_out_again_at_the_final_width() {
    let first_glyph = |align| {
        let ui = Harness::new(move |_| {
            column()
                .width(200.0)
                .align(Align::Stretch)
                .child(text("ab").text_align(align))
        });
        ui.ui
            .scene()
            .ops()
            .iter()
            .find_map(|op| match op {
                mara_scene::Op::Glyphs(run) => Some(run.glyphs[0].x),
                _ => None,
            })
            .expect("glyphs")
    };
    let width = measured("ab", 14.0, None).0.width;
    assert_eq!(first_glyph(TextAlign::Start), 0.0);
    assert!((first_glyph(TextAlign::Center) - (200.0 - width) / 2.0).abs() <= 1.0);
    assert!((first_glyph(TextAlign::End) - (200.0 - width)).abs() <= 1.0);
}

#[test]
fn inline_elements_take_part_in_the_text() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let wide = cx.signal(false);
        out.set(Some(wide));
        column().align(Align::Start).child(
            rich_text([
                span("ab "),
                inline(
                    row()
                        .height(10.0)
                        .width_rx(move || if wide.get() { 60.0 } else { 30.0 })
                        .test_id("chip"),
                ),
                span(" cd"),
            ])
            .padding(5.0)
            .test_id("text"),
        )
    });
    let before = (ui.bounds("chip"), ui.bounds("text"));
    // After "ab" and one space, which is a few pixels wide.
    let gap = before.0.x - 5.0 - measured("ab", 14.0, None).0.width;
    assert!(gap > 1.0 && gap < 6.0, "{gap} {before:?}");
    assert_eq!((before.0.width, before.0.height), (30.0, 10.0));
    // The box stands on the baseline.
    let baseline = measured("ab", 14.0, None).1;
    assert!(
        (before.0.bottom() - (5.0 + baseline)).abs() <= 1.0,
        "{before:?}"
    );
    handles.get().expect("mounted").set(true);
    ui.frame();
    let after = (ui.bounds("chip"), ui.bounds("text"));
    assert_eq!(after.0.width, 60.0);
    assert!(
        (after.1.width - before.1.width - 30.0).abs() <= 1.0,
        "{before:?} {after:?}"
    );
}

#[test]
fn inline_elements_cut_off_with_the_text_are_not_shown() {
    let ui = Harness::new(|_| {
        column().align(Align::Start).child(
            rich_text([
                span("one two three four five six seven "),
                inline(row().size(10.0).bg(Color::hex(0xff0000))),
            ])
            .width(60.0)
            .max_lines(1)
            .ellipsis(true),
        )
    });
    assert!(common::rect_of(ui.ui.scene(), Color::hex(0xff0000)).is_none());
}

#[test]
fn images_keep_their_proportions() {
    let ui = Harness::new(|_| {
        let pixels = vec![0xff00_ff00_u32; 40 * 20];
        let picture = Image::new(mara_ui::ImageId(1), (40, 20), 0, pixels);
        column()
            .align(Align::Start)
            .child(image(picture.clone()).test_id("natural"))
            .child(image(picture).width(100.0).test_id("scaled"))
    });
    assert_rect(&ui, "natural", (0.0, 0.0, 40.0, 20.0));
    assert_rect(&ui, "scaled", (0.0, 20.0, 100.0, 50.0));
}

#[test]
fn scroll_containers_clamp_and_move_their_content() {
    let mut ui = Harness::new(|_| {
        column()
            .height(100.0)
            .width(100.0)
            .padding(5.0)
            .overflow(Overflow::Scroll)
            .test_id("list")
            .children((0..10).map(|i| row().height(30.0).shrink(0.0).test_id(format!("item{i}"))))
    });
    let list = ui.ui.find("list").expect("list");
    assert_eq!(ui.ui.scroll_max(list), Some(Point::new(0.0, 210.0)));
    ui.ui.set_scroll_offset(list, Point::new(0.0, 1000.0));
    ui.frame();
    assert_eq!(ui.ui.scroll_offset(list), Some(Point::new(0.0, 210.0)));
    assert_eq!(ui.bounds("item9"), Rect::new(5.0, 65.0, 90.0, 30.0));
    assert_eq!(ui.bounds("list").y, 0.0);
}

#[test]
fn a_dense_grid_fills_holes_and_reversed_wrapping_stacks_upward() {
    let view = |dense: bool| {
        Harness::new(move |_| {
            column()
                .width(210.0)
                .child(
                    grid()
                        .grid_columns(4)
                        .grid_auto_rows([20.0])
                        .grid_dense(dense)
                        .child(cell("wide").grid_column(grid_span(3)))
                        .child(cell("pair").grid_column(grid_span(2)))
                        .child(cell("small")),
                )
                .child(
                    row()
                        .wrap(true)
                        // Switched off, it leaves the wrapping as it was.
                        .wrap_reverse(dense)
                        .child(cell("first").width(150.0).height(10.0))
                        .child(cell("second").width(150.0).height(10.0)),
                )
        })
    };
    let ui = view(true);
    assert_rect(&ui, "small", (157.5, 0.0, 52.5, 20.0));
    assert_rect(&ui, "first", (0.0, 50.0, 150.0, 10.0));
    assert_rect(&ui, "second", (0.0, 40.0, 150.0, 10.0));
    let ui = view(false);
    assert_rect(&ui, "small", (105.0, 20.0, 52.5, 20.0));
    assert_rect(&ui, "second", (0.0, 50.0, 150.0, 10.0));
}

#[test]
fn focus_follows_the_code_where_a_dense_grid_moves_items() {
    let mut ui = Harness::new(|_| {
        let stop = |id: &'static str| cell(id).focusable(true);
        grid()
            .width(200.0)
            .grid_columns(4)
            .grid_auto_rows([20.0])
            .grid_dense(true)
            .child(stop("one").grid_column(grid_span(3)))
            .child(stop("two").grid_column(grid_span(2)))
            // Stands before "two", in the hole of the first row.
            .child(stop("three"))
    });
    for id in ["one", "two", "three"] {
        ui.key(Key::Tab, Modifiers::NONE);
        assert_eq!(ui.ui.focused(), ui.ui.find(id), "{id}");
    }
}

#[test]
fn a_grid_row_is_as_high_as_a_padded_text_that_wraps() {
    let height = |padding: f32| {
        let ui = Harness::new(move |_| {
            let long = text("Train to the coast and back").padding(padding);
            column().child(
                grid()
                    .grid_columns([156.0 + 2.0 * padding])
                    .child(long.test_id("long"))
                    .child(cell("next").height(10.0)),
            )
        });
        let (long, next) = (ui.bounds("long"), ui.bounds("next"));
        assert_eq!(long.bottom(), next.y);
        long.height - 2.0 * padding
    };
    let plain = height(0.0);
    assert!(plain > 30.0, "one line only: {plain}");
    // Within the padding there is the same room, so there are the same lines.
    assert_eq!(height(12.0), plain);
}

fn wall(direction: Direction) -> Harness {
    Harness::new(move |_| {
        column().direction(direction).child(
            grid()
                .test_id("wall")
                .masonry(true)
                .width(320.0)
                .grid_columns(3)
                .gap(10.0)
                .child(cell("a").height(50.0))
                .child(cell("b").height(20.0))
                .child(cell("c").height(80.0))
                .child(cell("d").height(30.0))
                .child(cell("wide").height(10.0).grid_column(grid_span(2)))
                .child(cell("e").height(5.0)),
        )
    })
}

#[test]
fn masonry_puts_each_item_into_the_column_that_ends_highest() {
    let ui = wall(Direction::LeftToRight);
    assert_rect(&ui, "a", (0.0, 0.0, 100.0, 50.0));
    assert_rect(&ui, "b", (110.0, 0.0, 100.0, 20.0));
    assert_rect(&ui, "c", (220.0, 0.0, 100.0, 80.0));
    assert_rect(&ui, "d", (110.0, 30.0, 100.0, 30.0));
    // Below the lower one of its two columns.
    assert_rect(&ui, "wide", (0.0, 70.0, 210.0, 10.0));
    // All three end at the same height: it goes on after the last item.
    assert_rect(&ui, "e", (220.0, 90.0, 100.0, 5.0));
    assert_rect(&ui, "wall", (0.0, 0.0, 320.0, 95.0));
    // Dense packing goes back to holes.
    let filled = Harness::new(|_| {
        grid()
            .masonry(true)
            .grid_dense(true)
            .width(210.0)
            .grid_columns(2)
            .child(cell("a").height(50.0))
            .child(cell("b").height(20.0))
            .child(cell("wide").height(10.0).grid_column(grid_span(2)))
            .child(cell("e").height(5.0))
    });
    assert_rect(&filled, "e", (105.0, 20.0, 105.0, 5.0));
}

#[test]
fn masonry_starts_at_the_right_and_can_fill_rows() {
    let ui = wall(Direction::RightToLeft);
    let right = ui.bounds("wall").right();
    assert_rect(&ui, "a", (right - 100.0, 0.0, 100.0, 50.0));
    assert_rect(&ui, "d", (right - 210.0, 30.0, 100.0, 30.0));
    let rows = Harness::new(|_| {
        row().align(Align::Start).child(
            grid()
                .masonry(true)
                .grid_rows([20.0, 20.0])
                .child(cell("a").width(50.0))
                .child(cell("b").width(30.0))
                .child(cell("c").width(40.0)),
        )
    });
    assert_rect(&rows, "c", (30.0, 20.0, 40.0, 20.0));
}

#[test]
fn focus_follows_the_code_in_masonry() {
    let mut ui = Harness::new(|_| {
        grid().masonry(true).grid_columns(2).children(
            [("a", 50.0), ("b", 10.0), ("c", 10.0), ("d", 90.0)].map(|(id, height)| {
                cell(id)
                    .height(height)
                    .focusable(true)
                    .focus(|s| s.opacity(0.5))
            }),
        )
    });
    for id in ["a", "b", "c", "d"] {
        ui.key(Key::Tab, Modifiers::default());
        let tree = ui.ui.access_tree();
        let focused = tree.iter().find(|node| node.state.focused).expect("focus");
        assert_eq!(focused.test_id.as_deref(), Some(id));
    }
}

#[test]
fn named_areas_place_items_and_can_change() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let narrow = cx.signal(false);
        out.set(Some(narrow));
        grid()
            .width(300.0)
            .height(100.0)
            .grid_columns([100.0.into(), fr(1.0)])
            .grid_rows([20.0.into(), fr(1.0), 10.0.into()])
            .grid_areas_rx(move || match narrow.get() {
                false => GridAreas::from(["head head", "side main", ".    main"]),
                true => GridAreas::from(["main main", "head side"]),
            })
            .child(cell("main").grid_area("main"))
            .child(cell("side").grid_area("side"))
            .child(cell("head").grid_area("head"))
    });
    assert_rect(&ui, "head", (0.0, 0.0, 300.0, 20.0));
    assert_rect(&ui, "side", (0.0, 20.0, 100.0, 70.0));
    assert_rect(&ui, "main", (100.0, 20.0, 200.0, 80.0));
    handle.get().expect("mounted").set(true);
    ui.frame();
    assert_rect(&ui, "main", (0.0, 0.0, 300.0, 20.0));
    assert_rect(&ui, "head", (0.0, 20.0, 100.0, 70.0));
    assert_rect(&ui, "side", (100.0, 20.0, 200.0, 70.0));
}

#[test]
fn an_order_moves_children_but_not_the_focus_or_screen_readers() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let last = cx.signal(1);
        let more = cx.signal(false);
        out.set(Some((last, more)));
        let stop = |id: &'static str| cell(id).size(20.0).focusable(true);
        row()
            .child(stop("a").order_rx(last))
            .child(stop("b"))
            .child(show(more, move |_| stop("late").order(-2)))
            .child(stop("c").order(-1))
    });
    let places = |ui: &Harness| ["a", "b", "c"].map(|id| ui.bounds(id).x);
    assert_eq!(places(&ui), [40.0, 20.0, 0.0]);
    let (last, more) = handle.get().expect("mounted");
    more.set(true);
    ui.frame();
    assert_eq!(ui.bounds("late").x, 0.0);
    assert_eq!(places(&ui), [60.0, 40.0, 20.0]);
    for id in ["a", "b", "late", "c"] {
        ui.key(Key::Tab, Modifiers::NONE);
        assert_eq!(ui.ui.focused(), ui.ui.find(id), "{id}");
    }
    let tree = ui.ui.access_tree();
    let read: Vec<_> = tree.iter().filter_map(|n| n.test_id.as_deref()).collect();
    assert_eq!(read, ["a", "b", "late", "c"]);
    more.set(false);
    last.set(0);
    ui.frame();
    assert_eq!(places(&ui), [20.0, 40.0, 0.0]);
}

#[test]
fn an_order_fills_a_grid_and_a_right_to_left_row() {
    let ui = Harness::new(|_| {
        column()
            .width(60.0)
            .child(
                grid().grid_columns(2).children(
                    [("a", 1), ("b", 0), ("c", -1)]
                        .map(|(id, order)| cell(id).height(10.0).order(order)),
                ),
            )
            .child(
                row()
                    .direction(Direction::RightToLeft)
                    .child(cell("d").size(10.0).order(1))
                    .child(cell("e").size(10.0)),
            )
    });
    assert_rect(&ui, "c", (0.0, 0.0, 30.0, 10.0));
    assert_rect(&ui, "b", (30.0, 0.0, 30.0, 10.0));
    assert_rect(&ui, "a", (0.0, 10.0, 30.0, 10.0));
    assert_rect(&ui, "e", (50.0, 20.0, 10.0, 10.0));
    assert_rect(&ui, "d", (40.0, 20.0, 10.0, 10.0));
}
