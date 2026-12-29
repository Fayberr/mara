//! Telling a scroll container or virtual list where to be: at once, settling on
//! the real end, or starting over with other content.

mod common;

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};
use std::cell::Cell;
use std::rc::Rc;

/// Rows twice to five times as tall as the estimate.
fn height(id: u32) -> f32 {
    40.0 + 30.0 * (id % 3) as f32
}

#[derive(Clone, Copy)]
struct Handles {
    items: Signal<Vec<u32>>,
    room: Signal<u32>,
    scroll: ScrollHandle,
}

fn list(count: u32, style: impl FnOnce(Element) -> Element + 'static) -> (TestApp, Handles) {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let app = TestApp::builder().size(200.0, 300.0).build(move |cx| {
        let items = cx.signal((0..count).collect::<Vec<_>>());
        let room = cx.signal(0);
        let scroll = cx.scroll_handle();
        handle.set(Some(Handles {
            items,
            room,
            scroll,
        }));
        let list = virtual_list(
            items,
            20.0,
            |&i| i,
            move |cx, i: Signal<u32>| {
                let id = i.get_untracked();
                // Row state: the room the row was built in.
                let born = cx.signal(room.get_untracked());
                row()
                    .height(height(id))
                    .test_id(format!("row-{id}"))
                    .child(text_rx(move || format!("Item {id} of room {}", born.get())))
            },
        )
        .reset_on(room)
        .test_id("list")
        .scroll_handle(scroll);
        style(list)
    });
    (app, out.get().expect("mounted"))
}

fn node(app: &TestApp, id: &str) -> NodeId {
    app.ui()
        .find(id)
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()))
}

fn bottom(app: &TestApp, id: u32) -> f32 {
    app.ui()
        .bounds(node(app, &format!("row-{id}")))
        .expect("bounds")
        .bottom()
}

fn offset(app: &TestApp) -> f32 {
    app.ui().scroll_offset(node(app, "list")).expect("list").y
}

/// Brings the app up to date without any time passing.
fn act(app: &mut TestApp, run: impl FnOnce()) {
    run();
    app.advance(0);
    app.advance(0);
}

#[test]
fn jump_to_end_lands_on_the_real_end_at_once() {
    let (mut app, h) = list(500, |l| l);
    let start = app.now();
    act(&mut app, || h.scroll.jump_to_end());
    assert_eq!(app.now(), start);
    assert_eq!(bottom(&app, 499), 300.0, "{}", app.tree());
    assert!(h.scroll.info().at_end());
    act(&mut app, || h.scroll.jump_to_start());
    assert_eq!(offset(&app), 0.0);
    act(&mut app, || h.scroll.jump_to(Point::new(0.0, 123.0)));
    assert_eq!(offset(&app), 123.0);
    app.assert_idle_after(2_000);
}

#[test]
fn a_glide_to_the_end_follows_rows_as_they_are_measured() {
    let (mut app, h) = list(500, |l| l);
    act(&mut app, || h.scroll.to_end());
    app.advance(2_000);
    assert_eq!(bottom(&app, 499), 300.0, "{}", app.tree());
    // Near the end it glides rather than jumps.
    let near = offset(&app) - 200.0;
    act(&mut app, || h.scroll.jump_to(Point::new(0.0, near)));
    h.scroll.to_end();
    app.advance(0);
    app.advance(50);
    assert!(!h.scroll.info().at_end(), "still on the way");
    app.advance(2_000);
    assert_eq!(bottom(&app, 499), 300.0);
}

#[test]
fn the_end_is_found_again_after_rows_arrive_with_the_command() {
    let (mut app, h) = list(20, |l| l);
    act(&mut app, || h.scroll.jump_to_end());
    act(&mut app, || {
        h.items.update(|v| v.extend(20..60));
        h.scroll.jump_to_end();
    });
    assert_eq!(bottom(&app, 59), 300.0, "{}", app.tree());
}

#[test]
fn reset_on_forgets_where_the_list_was() {
    let (mut app, h) = list(100, |l| l);
    act(&mut app, || h.scroll.jump_to(Point::new(0.0, 700.0)));
    assert!(app.find("Item 12 of room 0").is_some(), "{}", app.tree());
    // Another room with the same keys: without the reset the list would keep
    // its place and the rows their state.
    act(&mut app, || {
        h.room.set(1);
        h.items.set((0..80).collect());
    });
    assert_eq!(offset(&app), 0.0, "{}", app.tree());
    assert!(app.find("Item 0 of room 1").is_some(), "{}", app.tree());
    assert!(app.find(test_id("row-12")).is_none());
}

#[test]
fn reset_on_a_list_that_sticks_starts_at_its_end() {
    let (mut app, h) = list(100, |l| l.stick_to_end(true));
    assert_eq!(bottom(&app, 99), 300.0, "{}", app.tree());
    act(&mut app, || h.scroll.jump_to(Point::new(0.0, 100.0)));
    act(&mut app, || {
        h.room.set(1);
        h.items.set((0..150).collect());
    });
    assert_eq!(bottom(&app, 149), 300.0, "{}", app.tree());
    assert!(app.find("Item 149 of room 1").is_some());
}

#[test]
fn padding_is_part_of_the_scrolled_content() {
    let (mut app, h) = list(100, |l| l.padding((12.0, 10.0)));
    let first = app.ui().bounds(node(&app, "row-0")).expect("bounds");
    assert_eq!((first.x, first.y, first.width), (10.0, 12.0, 180.0));
    act(&mut app, || h.scroll.jump_to_end());
    assert_eq!(bottom(&app, 99), 288.0, "{}", app.tree());
    // Half way, rows fill the view from top to bottom, under the padding.
    act(&mut app, || h.scroll.jump_to(Point::new(0.0, 2000.0)));
    let rows: Vec<f32> = (0..100)
        .filter_map(|i| app.ui().find(&format!("row-{i}")))
        .map(|n| app.ui().bounds(n).expect("bounds").y)
        .collect();
    assert!(rows.iter().any(|&y| y < 0.0), "{rows:?}");
}

#[test]
fn a_plain_container_jumps_without_gliding() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let scroll = cx.scroll_handle();
        handle.set(Some(scroll));
        column()
            .overflow(Overflow::Scroll)
            .scroll_handle(scroll)
            .test_id("list")
            .children((0..50).map(|i| row().height(20.0).shrink(0.0).child(format!("{i}"))))
    });
    let scroll: ScrollHandle = out.get().expect("mounted");
    act(&mut app, || scroll.jump_to_end());
    assert_eq!(offset(&app), 900.0);
    act(&mut app, || scroll.jump_to_start());
    assert_eq!(offset(&app), 0.0);
    act(&mut app, || scroll.to_end());
    assert!(offset(&app) < 900.0, "this one glides");
}

trait AssertIdle {
    fn assert_idle_after(&mut self, ms: u64);
}

impl AssertIdle for TestApp {
    fn assert_idle_after(&mut self, ms: u64) {
        self.advance(ms);
        self.assert_idle();
    }
}
