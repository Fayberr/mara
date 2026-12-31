//! Content that depends on the size of its container.

mod common;

use common::Harness;
use mara_scene::host::{Wakeup, WindowContent};
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

fn cell(id: &'static str) -> Element {
    row().test_id(id)
}

fn resize(ui: &mut Harness, width: f32, height: f32) {
    ui.send(WindowEvent::Resized(Size::new(width, height)));
}

#[test]
fn content_follows_the_width_inside_the_padding() {
    let mut ui = Harness::sized(
        |_| {
            column().full().child(
                by_width(|width| {
                    row()
                        .test_id("inner")
                        .height(10.0)
                        .width_rx(move || width.get() / 2.0)
                })
                .padding(20.0)
                .test_id("box"),
            )
        },
        400.0,
        300.0,
    );
    assert_eq!(ui.bounds("inner").width, 180.0);
    assert_eq!(ui.bounds("box").height, 50.0);
    resize(&mut ui, 240.0, 300.0);
    assert_eq!(ui.bounds("inner").width, 100.0);
}

#[test]
fn content_is_built_once_and_only_for_the_real_size() {
    let seen: Rc<RefCell<Vec<Size>>> = Rc::default();
    let log = seen.clone();
    let mut ui = Harness::sized(
        |_| {
            row().full().child(row().width(100.0)).child(
                by_size(move |size| {
                    row().height_rx(move || {
                        log.borrow_mut().push(size.get());
                        5.0
                    })
                })
                .grow(1.0),
            )
        },
        400.0,
        300.0,
    );
    assert_eq!(*seen.borrow(), [Size::new(300.0, 300.0)]);
    resize(&mut ui, 500.0, 200.0);
    assert_eq!(seen.borrow().len(), 2);
    assert_eq!(seen.borrow()[1], Size::new(400.0, 200.0));
    assert!(ui.ui.next_wakeup() == Wakeup::Idle);
}

#[test]
fn the_size_never_comes_from_the_content() {
    let ui = Harness::new(|_| {
        row()
            .align(Align::Start)
            .child(by_width(|_| cell("wide").width(300.0).height(20.0)).test_id("bare"))
            .child(
                by_width(|_| cell("w2").width(300.0).height(20.0))
                    .min_width(50.0)
                    .test_id("least"),
            )
            .child(
                by_size(|_| cell("w3").width(300.0).height(20.0))
                    .width(80.0)
                    .aspect_ratio(2.0)
                    .test_id("ratio"),
            )
            .child(
                by_width(|_| cell("w4").width(300.0).height(20.0))
                    .width(pct(100.0) - 700.0)
                    .test_id("sum"),
            )
    });
    assert_eq!(ui.bounds("bare").width, 0.0);
    assert_eq!(ui.bounds("bare").height, 20.0);
    assert_eq!(ui.bounds("least").width, 50.0);
    assert_eq!(ui.bounds("ratio").height, 40.0);
    assert_eq!(ui.bounds("sum").width, 100.0);
}

/// Halves the width at every level, deeper than an update has rounds.
fn nest(depth: usize, log: Rc<RefCell<Vec<(usize, f32)>>>) -> Element {
    by_width(move |width| {
        let own = log.clone();
        column()
            .width_rx(move || {
                own.borrow_mut().push((depth, width.get()));
                width.get() - 10.0
            })
            .child(match depth {
                0 => cell("last").height(4.0),
                _ => nest(depth - 1, log),
            })
    })
}

#[test]
fn nested_containers_settle_in_one_update_without_sizes_that_do_not_last() {
    let log: Rc<RefCell<Vec<(usize, f32)>>> = Rc::default();
    let seen = log.clone();
    let mut ui = Harness::sized(move |_| column().full().child(nest(11, seen)), 400.0, 300.0);
    assert_eq!(ui.bounds("last").width, 400.0 - 120.0);
    assert_eq!(log.borrow().len(), 12);
    log.borrow_mut().clear();
    resize(&mut ui, 300.0, 300.0);
    assert_eq!(ui.bounds("last").width, 300.0 - 120.0);
    assert_eq!(log.borrow().len(), 12, "{:?}", log.borrow());
}

#[test]
fn a_program_that_goes_in_circles_comes_to_rest() {
    let mut ui = Harness::sized(
        |cx| {
            let own = cx.signal(100.0_f32);
            column().full().align(Align::Start).child(
                by_width(move |width| {
                    row().height_rx(move || {
                        own.set(width.get() + 1.0);
                        1.0
                    })
                })
                .width_rx(own)
                .test_id("box"),
            )
        },
        4000.0,
        300.0,
    );
    let before = ui.bounds("box").width;
    assert_eq!(ui.ui.diagnostics().len(), 1);
    for _ in 0..5 {
        ui.advance(16);
        ui.frame();
    }
    assert_eq!(ui.bounds("box").width, before);
    assert!(ui.ui.next_wakeup() == Wakeup::Idle);
}

#[test]
fn rows_of_a_long_list_are_as_tall_as_what_they_show() {
    let mut ui = Harness::sized(
        |cx| {
            let items = cx.signal((0..1000_usize).collect::<Vec<_>>());
            virtual_list(
                items,
                30.0,
                |i| *i,
                |_, i: Signal<usize>| {
                    by_width(move |width| {
                        row()
                            .test_id(if i.get() == 1 { "second" } else { "row" })
                            .height_rx(move || if width.get() < 200.0 { 60.0 } else { 30.0 })
                    })
                },
            )
            .full()
        },
        400.0,
        300.0,
    );
    assert_eq!(ui.bounds("second").y, 30.0);
    resize(&mut ui, 150.0, 300.0);
    assert_eq!(ui.bounds("second").y, 60.0);
    assert_eq!(ui.bounds("second").height, 60.0);
}

#[test]
fn a_container_in_a_popover_knows_the_room_it_has() {
    let mut ui = Harness::sized(
        |cx| {
            let open = cx.signal(true);
            row().size(40.0).child("x").child(popover(open, |_| {
                by_width(|width| row().test_id("inner").height_rx(move || width.get() / 10.0))
                    .width(600.0)
            }))
        },
        400.0,
        300.0,
    );
    ui.advance(16);
    ui.frame();
    let inner = ui.bounds("inner");
    assert!(
        (inner.height - inner.width / 10.0).abs() < 0.02,
        "{inner:?}"
    );
    assert!(ui.ui.next_wakeup() == Wakeup::Idle);
}
