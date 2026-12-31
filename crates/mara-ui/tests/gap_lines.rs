//! Lines in the gaps between children: where they are and what they leave alone.

mod common;

use common::Harness;
use mara_scene::Op;
use mara_types::Rect;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const RED: Color = Color::new(1.0, 0.0, 0.0, 1.0);

/// The areas of all lines.
fn lines(ui: &Harness) -> Vec<Rect> {
    let ops = ui.ui.scene().ops().iter();
    ops.filter_map(|op| match op {
        Op::Border(border) => Some(border.shape.rect),
        _ => None,
    })
    .collect()
}

fn item(width: f32) -> Element {
    row().width(width).height(10.0).shrink(0.0)
}

#[test]
fn a_line_is_in_the_middle_between_the_margins_of_two_items() {
    let ui = Harness::new(|_| {
        row()
            .width(200.0)
            .height(20.0)
            .gap(10.0)
            .gap_lines((2.0, RED))
            .child(item(20.0).margin_right(6.0))
            .child(item(20.0))
            .child(item(20.0).absolute())
            .child(item(20.0).margin_left(auto()))
    });
    assert_eq!(
        lines(&ui),
        [
            Rect::new(30.0, 0.0, 2.0, 20.0),
            Rect::new(60.0, 0.0, 2.0, 20.0)
        ]
    );
}

#[test]
fn lines_take_no_room_and_follow_changes() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let (width, more) = (cx.signal(0.0), cx.signal(false));
        out.set(Some((width, more)));
        column().child(
            grid()
                .test_id("grid")
                .width(110.0)
                .grid_columns(2)
                .gap(10.0)
                .gap_lines_rx(move || GapLine::new(width.get(), RED))
                .child(item(20.0))
                .child(item(20.0))
                .child(show(more, |_| item(20.0))),
        )
    });
    let (width, more) = handle.get().expect("mounted");
    let before = ui.bounds("grid");
    assert_eq!(lines(&ui), []);
    // The tracks are asked for only now.
    width.set(20.0);
    ui.frame();
    assert_eq!(ui.bounds("grid"), before);
    assert_eq!(lines(&ui), [Rect::new(45.0, 0.0, 20.0, 10.0)]);
    width.set(2.0);
    more.set(true);
    ui.frame();
    assert_eq!(
        lines(&ui),
        [
            Rect::new(54.0, 0.0, 2.0, 30.0),
            Rect::new(0.0, 14.0, 110.0, 2.0)
        ]
    );
    width.set(0.0);
    ui.frame();
    assert_eq!(lines(&ui), []);
}

#[test]
fn collapsed_columns_have_no_lines_and_scrolled_ones_move() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let scroll = cx.scroll_handle();
        out.set(Some(scroll));
        column()
            .child(
                grid()
                    .width(320.0)
                    .grid_columns(Tracks::auto_fit(20.0))
                    .gap(10.0)
                    .gap_lines((2.0, RED))
                    .child(item(20.0))
                    .child(item(20.0)),
            )
            .child(
                column()
                    .height(50.0)
                    .overflow(Overflow::Scroll)
                    .scroll_handle(scroll)
                    .gap(20.0)
                    .gap_lines((2.0, RED))
                    .children((0..4).map(|_| item(20.0).height(20.0))),
            )
    });
    let first = lines(&ui);
    assert_eq!(first[0], Rect::new(159.0, 0.0, 2.0, 10.0));
    assert_eq!(first[1].y, 39.0);
    handle.get().expect("mounted").jump_to(Point::new(0.0, 5.0));
    ui.frame();
    assert_eq!(lines(&ui)[1].y, 34.0);
}
