//! What one change in a long list costs: the items read, the rows mounted and
//! the rows laid out, counted rather than timed.

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static KEYS: Cell<u64> = const { Cell::new(0) };
    static CLONES: Cell<u64> = const { Cell::new(0) };
}

/// An item that counts how often it is copied.
#[derive(PartialEq)]
struct Item {
    id: u32,
    title: String,
}

impl Clone for Item {
    fn clone(&self) -> Self {
        CLONES.with(|n| n.set(n.get() + 1));
        Self {
            id: self.id,
            title: self.title.clone(),
        }
    }
}

fn items(count: u32) -> Vec<Item> {
    (0..count)
        .map(|id| Item {
            id,
            title: format!("item {id}"),
        })
        .collect()
}

fn row_view(_: Scope, item: Signal<Item>) -> Element {
    row()
        .height(30.0)
        .test_id(format!("row-{}", item.with_untracked(|i| i.id)))
        .child(text_rx(move || item.with(|i| i.title.clone())))
}

fn clones(run: impl FnOnce()) -> u64 {
    let before = CLONES.with(Cell::get);
    run();
    CLONES.with(Cell::get) - before
}

#[test]
fn a_change_in_a_whole_list_copies_only_what_changed() {
    for virtual_rows in [true, false] {
        let out = Rc::new(Cell::new(None));
        let handle = out.clone();
        let mut app = TestApp::builder().size(200.0, 300.0).build(move |cx| {
            let list = cx.signal(items(2000));
            handle.set(Some(list));
            if virtual_rows {
                virtual_list(list, 30.0, |i| i.id, row_view).height(300.0)
            } else {
                column().child(each(list, |i| i.id, row_view))
            }
        });
        let list = out.get().expect("mounted");
        let copied = clones(|| {
            list.update(|v| v[3].title = "changed".into());
            app.settle();
        });
        assert!(app.find("changed").is_some());
        assert!(
            copied <= 4,
            "virtual {virtual_rows}: {copied} copies for one change"
        );
        let copied = clones(|| {
            list.update(|v| {
                v.remove(1);
                v.push(Item {
                    id: 5000,
                    title: "new".into(),
                });
            });
            app.settle();
        });
        assert!(app.find(test_id("row-1")).is_none());
        assert!(
            copied <= 40,
            "virtual {virtual_rows}: {copied} copies for a removal and a push"
        );
    }
}

#[test]
fn shared_lists_follow_batches_and_writes_during_mount() {
    for virtual_rows in [true, false] {
        let out = Rc::new(Cell::new(None));
        let handle = out.clone();
        let mounted = Rc::new(Cell::new(0));
        let mounts = mounted.clone();
        let mut app = TestApp::builder()
            .size(220.0, 360.0)
            .verify_damage(true)
            .build(move |cx| {
                let list = cx.list_signal(items(1000));
                let trigger = cx.signal(false);
                handle.set(Some((list, trigger)));
                cx.effect(move || {
                    if trigger.get() {
                        list.update_at(2, |item| item.title = "from effect".into());
                    }
                });
                let section = |name| {
                    let mounts = mounts.clone();
                    let key = |i: &Item| {
                        KEYS.with(|n| n.set(n.get() + 1));
                        i.id
                    };
                    let view = move |cx, signal: Signal<Item>| {
                        mounts.set(mounts.get() + 1);
                        if signal.with_untracked(|i| i.id) == 5000 && name == "one" {
                            list.update_at(0, |item| item.title = "from row view".into());
                        }
                        row_view(cx, signal).focusable(true)
                    };
                    if virtual_rows {
                        virtual_list(list, 30.0, key, view).height(180.0)
                    } else {
                        column()
                            .height(180.0)
                            .overflow_y(Overflow::Scroll)
                            .child(column().child(each(list, key, view)))
                    }
                };
                column().child(section("one")).child(section("two"))
            });
        let (list, trigger) = out.get().expect("mounted");
        let retained = app.find_all(test_id("row-3"));
        let at = app.ui().bounds(retained[0]).expect("row").center();
        app.click_at(at.x, at.y);
        assert_eq!(app.ui().focused(), Some(retained[0]));
        let start = mounted.get();
        KEYS.with(|n| n.set(0));
        batch(|| {
            list.insert(
                1,
                Item {
                    id: 5000,
                    title: "added".into(),
                },
            );
            list.move_item(4, 2);
            list.remove(3);
            trigger.set(true);
        });
        app.settle();
        assert_eq!(app.find_all("from row view").len(), 2);
        assert_eq!(app.find_all("from effect").len(), 2);
        assert_eq!(app.find_all(test_id("row-3")), retained);
        assert_eq!(app.ui().focused(), Some(retained[0]));
        assert!(mounted.get() - start <= 4);
        assert!(KEYS.with(Cell::get) <= 12, "unchanged keys were visited");
    }
}

#[test]
fn duplicate_keys_and_a_missed_log_still_match_every_occurrence() {
    for virtual_rows in [true, false] {
        let out = Rc::new(Cell::new(None));
        let handle = out.clone();
        let mut app = TestApp::builder()
            .size(220.0, 360.0)
            .verify_damage(true)
            .build(move |cx| {
                let list = cx.list_signal(vec![(1, 0), (2, 0)]);
                handle.set(Some(list));
                let view = |_, value: Signal<(u32, u32)>| {
                    text_rx(move || value.with(|(key, value)| format!("{key}:{value}")))
                        .height(30.0)
                };
                if virtual_rows {
                    virtual_list(list, 30.0, |row| row.0, view)
                } else {
                    column().child(each(list, |row| row.0, view))
                }
            });
        let list = out.get().expect("mounted");
        let first = app.find("1:0");
        list.insert(1, (1, 1));
        app.settle();
        assert_eq!(app.find("1:0"), first);
        assert!(app.find("1:1").is_some());

        batch(|| {
            for i in 2..200 {
                list.update_at(0, |row| row.1 = i);
            }
            list.remove(1);
        });
        app.settle();
        assert!(app.find("1:1").is_none());
        assert_eq!(app.find("1:199"), first);
        list.update_at(0, |row| row.1 = 200);
        app.settle();
        assert_eq!(app.find("1:200"), first);
    }
}

#[test]
fn scrolling_keeps_the_anchor_and_follows_appends_only_at_the_end() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder()
        .size(220.0, 300.0)
        .verify_damage(true)
        .build(move |cx| {
            let list = cx.list_signal((0..1000).map(|id| (id, 30.0)).collect());
            let scroll = cx.scroll_handle();
            handle.set(Some((list, scroll)));
            virtual_list(
                list,
                30.0,
                |row| row.0,
                |_, value: Signal<(u32, f32)>| {
                    row()
                        .test_id(format!("row-{}", value.get_untracked().0))
                        .height_rx(move || value.with(|row| row.1))
                        .child(text_rx(move || value.with(|row| row.0)))
                },
            )
            .scroll_handle(scroll)
            .stick_to_end(true)
        });
    let (list, scroll) = out.get().expect("mounted");
    let bounds = |app: &TestApp, id| {
        let node = app.find(test_id(format!("row-{id}"))).expect("row");
        app.ui().bounds(node).expect("bounds")
    };
    list.push((1000, 63.0));
    app.settle();
    assert_eq!(bounds(&app, 1000).bottom(), 300.0);

    scroll.jump_to(Point::new(0.0, 15_000.0));
    app.settle();
    let y = bounds(&app, 500).y;
    assert_eq!(y, 0.0);
    batch(|| {
        list.update_at(498, |row| row.1 = 73.0);
        list.insert(0, (2000, 30.0));
        list.remove(10);
        list.move_item(492, 499);
        list.push((1001, 40.0));
    });
    app.settle();
    assert_eq!(bounds(&app, 500).y, y);
    assert!(!scroll.info().at_end());
}

#[test]
fn nested_readers_keep_their_rows_when_the_outer_list_moves() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut app = TestApp::builder().size(220.0, 120.0).build(move |cx| {
        let items = cx.list_signal(vec![(1, "first")]);
        let lists = cx.list_signal(vec![1, 2]);
        out.set(Some((lists, items)));
        column().child(each(
            lists,
            |&key| key,
            move |_, list| {
                let key = list.get_untracked();
                column().child(each(
                    items,
                    |item| item.0,
                    move |_, item| text_rx(move || item.with(|item| format!("{key}: {}", item.1))),
                ))
            },
        ))
    });
    let (lists, items) = handles.get().expect("mounted");
    let row = app.find("1: first").expect("row");
    batch(|| {
        items.update_at(0, |item| item.1 = "changed");
        lists.move_item(0, 1);
    });
    app.settle();
    assert_eq!(app.find("1: changed"), Some(row));
    assert!(app.find("2: changed").is_some());
}
