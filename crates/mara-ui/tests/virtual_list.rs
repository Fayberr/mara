//! Only visible rows exist, heights may differ, and what is on screen stays put.

use mara_reactive::Runtime;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, PartialEq)]
struct Item {
    id: u32,
    height: f32,
}

fn item(id: u32) -> Item {
    // 20, 40 or 60 pixels, so that the estimate of 30 is always wrong.
    let height = 20.0 + 20.0 * (id % 3) as f32;
    Item { id, height }
}

struct List {
    app: TestApp,
    items: Signal<Vec<Item>>,
    scroll: ScrollHandle,
}

/// A 200 by 300 list.
fn list(count: u32, stick: bool) -> List {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let app = TestApp::builder().size(200.0, 300.0).build(move |cx| {
        let items = cx.signal((0..count).map(item).collect::<Vec<_>>());
        let scroll = cx.scroll_handle();
        handle.set(Some((items, scroll)));
        virtual_list(
            items,
            30.0,
            |i| i.id,
            |_, i| {
                let id = i.get_untracked().id;
                row()
                    .height_rx(move || i.get().height)
                    .test_id(format!("row-{id}"))
                    .child(text_rx(move || format!("Item {}", i.get().id)))
            },
        )
        .test_id("list")
        .scroll_handle(scroll)
        .stick_to_end(stick)
    });
    let (items, scroll) = out.get().expect("mounted");
    List { app, items, scroll }
}

impl List {
    fn node(&self, id: &str) -> Option<NodeId> {
        self.app.ui().find(id)
    }

    fn top(&self, row: u32) -> f32 {
        let node = self
            .node(&format!("row-{row}"))
            .unwrap_or_else(|| panic!("row {row} not mounted\n{}", self.app.tree()));
        self.app.ui().bounds(node).expect("bounds").y
    }

    fn mounted(&self) -> Vec<u32> {
        let list = self.node("list").expect("list");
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
        self.app
            .ui()
            .scroll_offset(self.node("list").expect("list"))
            .expect("node")
            .y
    }

    /// The mounted rows cover the whole view without gaps or overlaps.
    fn assert_covered(&self) {
        let mounted = self.mounted();
        let first = self.top(mounted[0]);
        let mut bottom = first;
        for &row in &mounted {
            assert!(
                (self.top(row) - bottom).abs() < 0.01,
                "row {row}: {}",
                self.app.tree()
            );
            bottom += item(row).height;
        }
        let end = self.scroll.info().offset.y >= self.scroll.info().max.y - 0.5;
        assert!(
            first <= 0.0 && (bottom >= 300.0 || end),
            "{first} to {bottom}"
        );
    }
}

#[test]
fn only_rows_near_the_view_are_mounted() {
    let mut l = list(10_000, false);
    assert!(l.mounted().len() < 30, "{:?}", l.mounted());
    assert_eq!(l.mounted()[0], 0);
    assert_eq!(
        (l.top(0), l.top(1), l.top(2), l.top(3)),
        (0.0, 20.0, 60.0, 120.0)
    );
    l.assert_covered();
    let nodes = l.app.stats().nodes;
    let scopes = Runtime::stats().scopes;

    for _ in 0..40 {
        l.app.scroll(test_id("list"), Point::new(0.0, -137.0));
        l.assert_covered();
    }
    assert!(l.mounted()[0] > 50);
    assert!(l.app.stats().nodes < nodes + 60, "rows are let go");
    assert!(Runtime::stats().scopes < scopes + 20);
    l.app.advance(3000);
    l.app.assert_idle();
}

#[test]
fn jumping_far_lands_on_the_row() {
    let mut l = list(10_000, false);
    l.scroll.scroll_to_index(5000);
    l.app.advance(50);
    assert_eq!(l.top(5000), 0.0);
    l.assert_covered();
    l.scroll.to_end();
    l.app.advance(3000);
    assert_eq!(l.top(9999) + item(9999).height, 300.0, "{}", l.app.tree());
    l.assert_covered();
}

#[test]
fn what_is_on_screen_stays_when_content_above_changes() {
    let mut l = list(500, false);
    l.scroll.scroll_to_index(100);
    l.app.advance(50);
    l.app.scroll(test_id("list"), Point::new(0.0, -7.0));
    let y = l.top(100);
    assert_eq!(y, -7.0);

    // Prepended.
    l.items.update(|all| {
        all.splice(0..0, (1000..1100).map(item));
    });
    l.app.advance(50);
    assert_eq!(l.top(100), y);
    l.assert_covered_by_position();

    // Removed above, also a mounted row just out of view.
    l.items
        .update(|all| all.retain(|i| i.id != 99 && !(1000..1050).contains(&i.id)));
    l.app.advance(50);
    assert_eq!(l.top(100), y);

    // A row above the view grows.
    l.items.update(|all| {
        for i in all.iter_mut().filter(|i| i.id == 98) {
            i.height += 50.0;
        }
    });
    l.app.advance(50);
    assert_eq!(l.top(100), y);

    // The cut off row at the top is removed: what shows whole stays put.
    let whole = y + item(100).height;
    l.items.update(|all| all.retain(|i| i.id != 100));
    l.app.advance(50);
    assert_eq!(l.top(101), whole);

    // The held row itself is removed: the next takes its place.
    l.items.update(|all| all.retain(|i| i.id != 101));
    l.app.advance(50);
    assert_eq!(l.top(102), whole);
}

impl List {
    fn assert_covered_by_position(&self) {
        let mounted = self.mounted();
        let tops: Vec<f32> = mounted.iter().map(|&r| self.top(r)).collect();
        assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
        assert!(
            tops[0] <= 0.0 && *tops.last().expect("rows") >= 240.0,
            "{tops:?}"
        );
    }
}

#[test]
fn item_changes_update_rows_in_place() {
    let mut l = list(100, false);
    let row = l.node("row-2").expect("row");
    l.items.update(|all| all[2].height = 25.0);
    l.app.advance(50);
    assert_eq!(l.node("row-2"), Some(row), "the same element");
    assert_eq!(l.top(3), 20.0 + 40.0 + 25.0);
}

#[test]
fn a_chat_stays_at_the_end_and_keeps_its_place_when_history_loads() {
    let mut l = list(200, true);
    let bottom = |l: &List, row: u32| l.top(row) + item(row).height;
    assert_eq!(
        bottom(&l, 199),
        300.0,
        "opens at the newest\n{}",
        l.app.tree()
    );
    l.items.update(|all| all.push(item(200)));
    l.app.advance(50);
    assert_eq!(bottom(&l, 200), 300.0);

    l.app.scroll(test_id("list"), Point::new(0.0, 500.0));
    let first_visible = *l.mounted().iter().find(|&&r| l.top(r) >= 0.0).expect("row");
    let y = l.top(first_visible);
    l.items.update(|all| {
        all.splice(0..0, (1000..1050).map(item));
    });
    l.app.advance(50);
    assert_eq!(l.top(first_visible), y, "history loaded without a jump");
    l.items.update(|all| all.push(item(201)));
    l.app.advance(50);
    assert_eq!(l.top(first_visible), y, "reading is not interrupted");
    assert!(l.node("row-201").is_none());
}

#[test]
fn an_empty_list_and_filling_it() {
    let mut l = list(0, false);
    assert_eq!(l.offset(), 0.0);
    l.items.set(vec![item(1), item(2)]);
    l.app.advance(50);
    assert_eq!(l.mounted(), [1, 2]);
    l.items.set(Vec::new());
    l.app.advance(50);
    assert!(l.mounted().is_empty());
    l.app.assert_idle();
}

#[test]
fn rows_keep_their_state_through_reorders_and_repeated_keys() {
    let made = Rc::new(Cell::new(0));
    let count = made.clone();
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(200.0, 300.0).build(move |cx| {
        let items = cx.signal(vec![1_u32, 2, 3, 2]);
        handle.set(Some(items));
        virtual_list(
            items,
            20.0,
            |i| *i,
            move |_, i| {
                count.set(count.get() + 1);
                text_rx(i)
            },
        )
    });
    let items = out.get().expect("mounted");
    assert_eq!(made.get(), 4);
    items.set(vec![3, 2, 2, 1]);
    app.advance(50);
    assert_eq!(made.get(), 4, "nothing was built again");
    items.set(vec![3, 2, 9, 2, 1]);
    app.advance(50);
    assert_eq!(made.get(), 5);
    items.set(vec![3, 2, 9]);
    app.advance(50);
    assert_eq!(made.get(), 5);
}

#[test]
fn a_list_that_scrolls_sideways_goes_as_far_as_its_widest_row() {
    let out: Rc<Cell<Option<ScrollHandle>>> = Rc::default();
    let sink = out.clone();
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let scroll = cx.scroll_handle();
        sink.set(Some(scroll));
        let items = cx.signal((0..1000_u32).collect::<Vec<_>>());
        virtual_list(
            items,
            20.0,
            |i| *i,
            |_, i: Signal<u32>| {
                let id = i.get_untracked();
                row().width(500.0).height(20.0).test_id(format!("row-{id}"))
            },
        )
        .height(100.0)
        .overflow_x(Overflow::Scroll)
        .scroll_handle(scroll)
    });
    let scroll = out.get().expect("built");
    assert_eq!(scroll.info().max.x, 300.0);
    scroll.jump_to(Point::new(120.0, 40.0));
    app.render();
    let row = app.find(test_id("row-2")).expect("mounted");
    let bounds = app.ui().bounds(row).expect("laid out");
    assert_eq!((bounds.x, bounds.y, bounds.width), (-120.0, 0.0, 500.0));
}
