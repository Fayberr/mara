//! What is being read stays where it is while rows of a virtual list change
//! their height: with the width of the list, with content that arrives late, and
//! while the scrollbar thumb is held.

use mara_testing::{TestApp, test_id};
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, PartialEq)]
struct Item {
    id: u32,
    body: Body,
}

#[derive(Clone, Copy, PartialEq)]
enum Body {
    Fixed(f32),
    /// Boxes of 50 by 20 that wrap: how tall depends on the width of the list.
    Boxes(u32),
}

/// 20, 40 or 60 pixels, so that the estimate of 30 is always wrong.
fn mixed(id: u32) -> Item {
    fixed(id, 20.0 + 20.0 * (id % 3) as f32)
}

fn fixed(id: u32, height: f32) -> Item {
    Item {
        id,
        body: Body::Fixed(height),
    }
}

/// 20, 40 or 60 pixels at a width of 200.
fn wrapping(id: u32) -> Item {
    Item {
        id,
        body: Body::Boxes(4 * (1 + id % 3)),
    }
}

struct List {
    app: TestApp,
    items: Signal<Vec<Item>>,
    scroll: ScrollHandle,
}

/// A 200 by 300 list with an estimate of 30.
fn list(items: Vec<Item>) -> List {
    built(items, false, 0.0)
}

fn built(items: Vec<Item>, stick: bool, padding_top: f32) -> List {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let app = TestApp::builder().size(200.0, 300.0).build(move |cx| {
        let items = cx.signal(items);
        let scroll = cx.scroll_handle();
        handle.set(Some((items, scroll)));
        virtual_list(
            items,
            30.0,
            |i| i.id,
            |_, item| {
                let id = item.get_untracked().id;
                column()
                    .test_id(format!("row-{id}"))
                    .child(dynamic(move |_| match item.get().body {
                        Body::Fixed(height) => row().height(height),
                        Body::Boxes(count) => row().wrap(true).children(
                            (0..count).map(|_| row().width(50.0).height(20.0).shrink(0.0)),
                        ),
                    }))
            },
        )
        .test_id("list")
        .scroll_handle(scroll)
        .stick_to_end(stick)
        .padding_top(padding_top)
    });
    let (items, scroll) = out.get().expect("mounted");
    List { app, items, scroll }
}

impl List {
    fn node(&self, row: u32) -> Option<NodeId> {
        self.app.ui().find(&format!("row-{row}"))
    }

    /// The top and height of a mounted row, relative to the top of the view.
    fn span(&self, row: u32) -> (f32, f32) {
        let node = self
            .node(row)
            .unwrap_or_else(|| panic!("row {row} not mounted\n{}", self.app.tree()));
        let bounds = self.app.ui().bounds(node).expect("bounds");
        (bounds.y, bounds.height)
    }

    fn top(&self, row: u32) -> f32 {
        self.span(row).0
    }

    /// The mounted rows in order, as ids.
    fn mounted(&self) -> Vec<u32> {
        let list = self.app.ui().find("list").expect("list");
        let mut ids = Vec::new();
        let mut stack = vec![list];
        while let Some(node) = stack.pop() {
            if let Some(id) = self.app.ui().test_id(node).as_deref()
                && let Some(n) = id.strip_prefix("row-")
            {
                ids.push(n.parse().expect("number"));
            }
            stack.extend(self.app.ui().children(node).iter().rev());
        }
        ids
    }

    fn offset(&self) -> f32 {
        self.scroll.info().offset.y
    }

    /// The mounted rows cover the view without gaps or overlaps.
    fn assert_covered(&self) {
        let mounted = self.mounted();
        let first = self.top(mounted[0]);
        let mut bottom = first;
        for &row in &mounted {
            let (top, height) = self.span(row);
            assert!(
                (top - bottom).abs() < 0.01,
                "row {row}: {}",
                self.app.tree()
            );
            bottom += height;
        }
        assert!(first <= 0.0 && bottom >= 300.0, "{first} to {bottom}");
    }

    /// Jumps to a row and lets the list settle.
    fn show_row(&mut self, index: usize) {
        self.scroll.scroll_to_index(index);
        self.app.advance(50);
    }

    fn pointer(&mut self, kind: PointerEventKind, y: f32) {
        let event = PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            Point::new(194.0, y),
            Modifiers::default(),
        );
        self.app.window_event(WindowEvent::Pointer(event));
    }

    /// Positive goes down, toward the end.
    fn wheel(&mut self, down: f32) {
        self.app.scroll(test_id("list"), Point::new(0.0, -down));
    }
}

#[test]
fn a_narrower_and_wider_list_keeps_the_row_at_the_top() {
    let mut l = list((0..500).map(wrapping).collect());
    l.show_row(100);
    let offset = l.offset();
    assert_eq!(l.span(100), (0.0, 40.0));

    l.app.resize(120.0, 300.0);
    assert_eq!(l.span(100), (0.0, 80.0));
    l.assert_covered();

    l.app.resize(200.0, 300.0);
    assert_eq!(l.span(100), (0.0, 40.0));
    l.assert_covered();
    assert!(
        (l.offset() - offset).abs() <= 1.0,
        "{} {offset}",
        l.offset()
    );
}

#[test]
fn a_row_that_gets_shorter_than_the_offset_into_it_stays_in_view() {
    let mut items: Vec<Item> = (0..200).map(wrapping).collect();
    items[100].body = Body::Boxes(200);
    let mut l = list(items);
    l.show_row(100);
    l.wheel(420.0);
    assert_eq!(l.span(100), (-420.0, 1000.0), "it covers the view");

    // Five times as wide: the row is 200 tall, less than what was scrolled past.
    l.app.resize(1000.0, 300.0);
    assert_eq!(l.span(100), (-199.0, 200.0), "its last pixel still shows");
}

#[test]
fn a_top_row_that_shrinks_for_a_moment_does_not_move_the_offset() {
    let mut l = list((0..200).map(|id| fixed(id, 400.0)).collect());
    l.show_row(100);
    l.wheel(150.0);
    let offset = l.offset();
    // As when its content is swapped for something that still loads.
    l.items.update(|all| all[100].body = Body::Fixed(10.0));
    l.app.advance(50);
    assert_eq!(l.offset(), offset);
}

#[test]
fn a_row_changed_while_away_takes_its_new_height_when_it_comes_back() {
    let mut l = list((0..500).map(|id| fixed(id, 30.0)).collect());
    l.show_row(200);
    let y = l.top(200);
    l.items.update(|all| all[2].body = Body::Fixed(90.0));
    l.app.advance(50);
    assert!(l.node(2).is_none());
    assert_eq!(l.top(200), y);

    l.show_row(0);
    assert_eq!(l.span(2), (60.0, 90.0));
    assert_eq!(l.top(3), 150.0);
}

#[test]
fn a_held_thumb_keeps_the_place_while_rows_above_grow() {
    let mut l = list((0..100).map(|id| fixed(id, 30.0)).collect());
    l.show_row(45);
    assert_eq!((l.offset(), l.top(45)), (1350.0, 0.0));
    // The thumb is 29.6 pixels for a tenth of the content, with 266.4 of travel
    // for 2700 of scrolling.
    let ratio = 2700.0 / 266.4;
    l.pointer(PointerEventKind::Move, 150.0);
    l.pointer(PointerEventKind::Down(PointerButton::Primary), 150.0);

    l.items.update(|all| all[43].body = Body::Fixed(80.0));
    l.app.advance(50);
    assert_eq!((l.offset(), l.top(45)), (1400.0, 0.0));

    // Where it was pressed: nothing has been asked for.
    l.pointer(PointerEventKind::Move, 150.0);
    assert_eq!(
        (l.offset(), l.top(45)),
        (1400.0, 0.0),
        "the pointer is still"
    );

    // The same distance stays worth the same amount of scrolling.
    l.pointer(PointerEventKind::Move, 160.0);
    let expected = 1400.0 + 10.0 * ratio;
    assert!((l.offset() - expected).abs() < 0.01, "{}", l.offset());
    l.pointer(PointerEventKind::Up(PointerButton::Primary), 160.0);
}

/// The tops of the rows that show, even in part.
fn in_view(l: &List) -> Vec<(u32, f32)> {
    l.mounted()
        .into_iter()
        .map(|row| (row, l.span(row)))
        .filter(|&(_, (top, height))| top + height > 0.0 && top < 300.0)
        .map(|(row, (top, _))| (row, top))
        .collect()
}

#[test]
fn a_top_row_that_grows_while_partly_visible_grows_upward() {
    let mut l = list((0..500).map(mixed).collect());
    l.show_row(100);
    l.wheel(7.0);
    assert_eq!((l.top(100), l.top(101)), (-7.0, 33.0));

    l.items.update(|all| all[100].body = Body::Fixed(90.0));
    l.app.advance(50);
    assert_eq!((l.top(100), l.top(101)), (-57.0, 33.0));
}

#[test]
fn with_no_row_shown_whole_the_top_one_is_held() {
    let mut l = list((0..50).map(|id| fixed(id, 400.0)).collect());
    l.show_row(10);
    l.wheel(150.0);
    l.items.update(|all| all[9].body = Body::Fixed(500.0));
    l.app.advance(50);
    assert_eq!((l.top(10), l.top(11)), (-150.0, 250.0));
    l.items.update(|all| all[10].body = Body::Fixed(450.0));
    l.app.advance(50);
    assert_eq!((l.top(10), l.top(11)), (-150.0, 300.0));
}

#[test]
fn rows_added_and_removed_above_leave_the_view_where_it_is_at_once() {
    let mut l = list((0..500).map(mixed).collect());
    l.show_row(100);
    l.wheel(7.0);
    let before = in_view(&l);

    l.items.update(|all| {
        all.splice(0..0, (1000..1100).map(mixed));
    });
    l.app.advance(0);
    assert_eq!(in_view(&l), before, "in the first frame");

    l.items.update(|all| {
        all.retain(|i| !(1000..1050).contains(&i.id));
    });
    l.app.advance(0);
    assert_eq!(in_view(&l), before, "in the first frame");
}

#[test]
fn at_the_very_top_new_rows_go_above_the_view() {
    let mut l = list((0..100).map(mixed).collect());
    l.items.update(|all| {
        all.splice(0..0, (1000..1010).map(mixed));
    });
    l.app.advance(50);
    assert_eq!(l.top(0), 0.0, "as before: the old first row stays on top");
}

#[test]
fn a_late_row_at_the_end_is_followed_only_from_the_end() {
    let mut l = built((0..200).map(mixed).collect(), true, 0.0);
    let bottom = |l: &List| {
        let (top, height) = l.span(199);
        top + height
    };
    assert_eq!(bottom(&l), 300.0);
    l.items.update(|all| all[199].body = Body::Fixed(120.0));
    l.app.advance(50);
    assert_eq!(bottom(&l), 300.0);

    l.wheel(-30.0);
    let before = in_view(&l);
    l.items.update(|all| all[199].body = Body::Fixed(200.0));
    l.app.advance(50);
    assert_eq!(in_view(&l), before);
}

#[test]
fn every_row_moves_by_what_was_scrolled() {
    let mut l = list((0..500).map(mixed).collect());
    l.show_row(100);
    let mut compared = 0;
    for _ in 0..10 {
        let before = in_view(&l);
        l.wheel(-137.0);
        for (row, top) in in_view(&l) {
            if let Some(&(_, was)) = before.iter().find(|b| b.0 == row) {
                assert_eq!(top - was, 137.0, "row {row}");
                compared += 1;
            }
        }
    }
    assert!(compared > 30, "{compared}");
}

fn middle(l: &List, row: u32) -> f32 {
    let (top, height) = l.span(row);
    top + height / 2.0
}

#[test]
fn a_row_scrolled_to_stays_put_while_content_arrives_late() {
    let mut l = list((0..10_000).map(mixed).collect());
    l.scroll.scroll_to_index_aligned(5000, RowAlign::Center);
    l.app.advance(50);
    assert!((middle(&l, 5000) - 150.0).abs() <= 0.5);

    // Rows above that show, the row itself, and rows added far above. Checked
    // after one frame each: no frame shows it anywhere else.
    let grow = |l: &mut List, row: usize, height: f32| {
        l.items.update(|all| all[row].body = Body::Fixed(height));
        l.app.advance(0);
        assert!(
            (middle(l, 5000) - 150.0).abs() <= 0.5,
            "after row {row}: {}",
            middle(l, 5000)
        );
    };
    grow(&mut l, 4999, 90.0);
    grow(&mut l, 4998, 110.0);
    grow(&mut l, 5000, 130.0);
    grow(&mut l, 5001, 75.0);
    l.items.update(|all| {
        all.splice(0..0, (20_000..20_100).map(mixed));
    });
    l.app.advance(0);
    assert!((middle(&l, 5000) - 150.0).abs() <= 0.5);

    l.app.resize(120.0, 300.0);
    assert!((middle(&l, 5000) - 150.0).abs() <= 0.5);
}

#[test]
fn the_bottom_and_top_of_the_view_hold_a_row_too() {
    let mut l = list((0..1000).map(mixed).collect());
    l.scroll.scroll_to_index_aligned(500, RowAlign::End);
    l.app.advance(50);
    l.items.update(|all| all[500].body = Body::Fixed(100.0));
    l.app.advance(50);
    assert_eq!(l.span(500), (200.0, 100.0));

    l.scroll.scroll_to_index_aligned(500, RowAlign::At(40.0));
    l.app.advance(50);
    l.items.update(|all| all[499].body = Body::Fixed(100.0));
    l.app.advance(50);
    assert_eq!(l.top(500), 40.0);
}

#[test]
fn scrolling_lets_go_of_the_row_scrolled_to() {
    type Scrolls = (&'static str, fn(&mut List));
    let scrolls: [Scrolls; 4] = [
        ("wheel", |l| l.wheel(10.0)),
        ("key", |l| {
            l.app.key("ArrowDown");
            l.app.advance(600);
        }),
        ("handle", |l| {
            l.scroll.scroll_by(Point::new(0.0, 10.0));
            l.app.advance(600);
        }),
        ("thumb", |l| {
            // Pressed and let go in place, on a thumb at the middle.
            l.pointer(PointerEventKind::Move, 150.0);
            l.pointer(PointerEventKind::Down(PointerButton::Primary), 150.0);
            l.pointer(PointerEventKind::Up(PointerButton::Primary), 150.0);
        }),
    ];
    for (name, scroll) in scrolls {
        let mut l = list((0..100).map(|id| fixed(id, 30.0)).collect());
        l.scroll.scroll_to_index_aligned(50, RowAlign::Center);
        l.app.advance(50);
        scroll(&mut l);
        // The row above it shows whole, so that one is held from now on.
        let above = l.top(48);
        l.items.update(|all| all[49].body = Body::Fixed(60.0));
        l.app.advance(50);
        assert_eq!(l.top(48), above, "after {name}");
    }
}

#[test]
fn a_row_scrolled_to_that_is_removed_leaves_its_place_to_the_next() {
    let mut l = list((0..1000).map(mixed).collect());
    l.show_row(500);
    l.items.update(|all| all.retain(|i| i.id != 500));
    l.app.advance(50);
    assert!(l.node(500).is_none());
    assert_eq!(l.top(501), 0.0, "the next takes its place");
}

#[test]
fn in_a_chat_an_old_message_jumped_to_is_held_while_new_ones_arrive() {
    let mut l = built((0..200).map(mixed).collect(), true, 0.0);
    l.scroll.scroll_to_index_aligned(50, RowAlign::Center);
    l.app.advance(50);
    l.items.update(|all| {
        all[49].body = Body::Fixed(90.0);
        all.push(mixed(200));
    });
    l.app.advance(50);
    assert!((middle(&l, 50) - 150.0).abs() <= 0.5);
}

#[test]
fn rows_that_show_below_the_top_padding_are_the_ones_held() {
    let mut l = built((0..100).map(mixed).collect(), false, 100.0);
    l.wheel(50.0);
    // The first two rows are under the padding, both shown whole.
    assert_eq!((l.top(0), l.top(1)), (50.0, 70.0));
    l.items.update(|all| all[0].body = Body::Fixed(90.0));
    l.app.advance(50);
    assert_eq!((l.top(0), l.top(1)), (50.0, 140.0));
}

#[test]
fn with_top_padding_a_shrunk_row_keeps_its_last_pixel_at_the_edge() {
    let mut items: Vec<Item> = (0..200).map(wrapping).collect();
    items[100].body = Body::Boxes(200);
    let mut l = built(items, false, 40.0);
    l.show_row(100);
    assert_eq!(l.top(100), 40.0);
    l.wheel(460.0);
    assert_eq!(l.span(100), (-420.0, 1000.0));
    l.app.resize(1000.0, 300.0);
    assert_eq!(l.span(100), (-199.0, 200.0));
}
