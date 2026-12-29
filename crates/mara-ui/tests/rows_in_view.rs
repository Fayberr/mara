//! What a virtual list says is in view, and scrolling it to a row.

mod common;

use common::Harness;
use mara_reactive::Signal;
use mara_ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Row `n` is 20 or 50 high, so that estimated places are wrong until measured.
fn height(n: u32) -> f32 {
    if n.is_multiple_of(3) { 50.0 } else { 20.0 }
}

type Seen = Rc<RefCell<Vec<RowsInView<u32>>>>;

/// Some frames, a sixtieth of a second apart.
trait Settle {
    fn settle(&mut self, frames: u32);
}

impl Settle for Harness {
    fn settle(&mut self, frames: u32) {
        for _ in 0..frames {
            self.advance(16);
            self.frame();
        }
    }
}

struct App {
    ui: Harness,
    items: Signal<Vec<u32>>,
    scroll: ScrollHandle,
    seen: Seen,
}

fn app() -> App {
    let seen: Seen = Rc::default();
    let log = seen.clone();
    let mut handles = None;
    let ui = Harness::sized(
        |cx| {
            let items = cx.signal((0..1000_u32).collect::<Vec<_>>());
            let scroll = cx.scroll_handle();
            handles = Some((items, scroll));
            virtual_list(
                items,
                25.0,
                |n| *n,
                |_, n: Signal<u32>| {
                    row()
                        .test_id_rx(move || format!("row-{}", n.get()))
                        .height_rx(move || height(n.get()))
                },
            )
            .height(100.0)
            .scroll_handle(scroll)
            .test_id("list")
            .on_rows_in_view(move |rows: RowsInView<u32>| log.borrow_mut().push(rows))
        },
        200.0,
        100.0,
    );
    let (items, scroll) = handles.expect("mounted");
    App {
        ui,
        items,
        scroll,
        seen,
    }
}

impl App {
    fn last(&self) -> RowsInView<u32> {
        self.seen.borrow().last().cloned().expect("a report")
    }

    /// The top and bottom of a row, relative to the top of the view.
    fn place(&mut self, n: u32) -> (f32, f32) {
        let list = self.ui.bounds("list");
        let row = self.ui.bounds(&format!("row-{n}"));
        (row.y - list.y, row.bottom() - list.y)
    }
}

#[test]
fn a_list_says_which_rows_show_and_again_when_that_changes() {
    let mut app = app();
    app.ui.settle(2);
    // 50 + 20 + 20 and then 10 of row 3.
    let start = app.last();
    assert_eq!((start.first, start.last, start.first_top), (0, 3, 0.0));
    let reports = app.seen.borrow().len();
    app.ui.settle(2);
    assert_eq!(app.seen.borrow().len(), reports, "nothing changed");

    app.scroll.jump_to(mara_types::Point::new(0.0, 60.0));
    app.ui.settle(2);
    let moved = app.last();
    assert_eq!((moved.first, moved.first_top), (1, -10.0));
    // Row 5 starts at the bottom edge and does not show yet.
    assert_eq!(moved.last, 4);

    // Rows added above do not move what is seen.
    app.items.update(|list| {
        list.splice(0..0, [5000, 5001, 5002]);
    });
    app.ui.settle(2);
    assert_eq!(app.last(), moved);
}

#[test]
fn a_row_is_scrolled_to_the_top_middle_or_bottom_though_rows_are_not_measured_yet() {
    let mut app = app();
    app.ui.settle(2);

    app.scroll.scroll_to_index(400);
    app.ui.settle(3);
    assert_eq!(app.place(400).0, 0.0);

    app.scroll.scroll_to_index_aligned(700, RowAlign::Center);
    app.ui.settle(3);
    let (top, bottom) = app.place(700);
    assert!(((top + bottom) / 2.0 - 50.0).abs() <= 0.5, "{top} {bottom}");

    app.scroll.scroll_to_index_aligned(200, RowAlign::End);
    app.ui.settle(3);
    assert_eq!(app.place(200).1, 100.0);

    // Ends are as far as it goes.
    app.scroll.scroll_to_index_aligned(0, RowAlign::Center);
    app.ui.settle(3);
    assert_eq!(app.place(0).0, 0.0);
    app.scroll.scroll_to_index_aligned(999, RowAlign::Start);
    app.ui.settle(4);
    assert_eq!(app.place(999).1, 100.0);
}

#[test]
fn what_was_reported_brings_a_list_back_exactly() {
    let mut app = app();
    app.ui.settle(2);
    app.scroll.scroll_to_index(321);
    app.ui.settle(3);
    app.scroll.scroll_by(mara_types::Point::new(0.0, 13.0));
    app.ui.settle(60);
    let was = app.last();
    assert_eq!((was.first, was.first_top), (321, -13.0));

    app.scroll.jump_to_start();
    app.ui.settle(3);
    assert_eq!(app.last().first, 0);

    app.scroll
        .scroll_to_index_aligned(was.first as usize, RowAlign::At(was.first_top));
    app.ui.settle(3);
    assert_eq!(app.last(), was);
}

#[test]
fn a_hook_for_another_key_type_is_reported_once() {
    let mut ui = Harness::sized(
        |cx| {
            let items = cx.signal(vec![1_u32, 2, 3]);
            virtual_list(items, 20.0, |n| *n, |_, _: Signal<u32>| row().height(20.0))
                .height(100.0)
                .on_rows_in_view(|_: RowsInView<String>| panic!("must not be called"))
        },
        100.0,
        100.0,
    );
    ui.settle(3);
    let said: Vec<_> = ui
        .ui
        .diagnostics()
        .iter()
        .filter(|d| d.contains("on_rows_in_view"))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
}
