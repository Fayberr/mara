//! Idle cost, precise updates, keyed lists and cleanup.

mod common;

use common::{Harness, rect_of};
use mara_reactive::Runtime;
use mara_scene::Op;
use mara_scene::host::{Wakeup, WindowContent};
use mara_ui::prelude::*;
use mara_ui::{NodeId, UiStats};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);

#[test]
fn failed_root_construction_releases_its_scope() {
    let before = Runtime::stats();
    let released = Rc::new(Cell::new(false));
    let mark_released = released.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::new(|cx| -> Element {
            cx.signal(String::from("window data"));
            cx.on_cleanup(move || {
                mark_released.set(true);
                panic!("root cleanup failed");
            });
            panic!("root view failed");
        })
    }));

    let Err(panic) = result else {
        panic!("the root view must panic");
    };
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"root view failed"));
    assert!(released.get(), "the root cleanup must run");
    assert_eq!(Runtime::stats(), before);
}

#[test]
fn failed_mount_drops_a_queued_virtual_list_source() {
    let resource = Rc::new(());
    let retained_by_rows = resource.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::new(|cx| {
            column()
                .child(virtual_list(
                    cx.signal(vec![1]),
                    20.0,
                    |i| *i,
                    move |_, _| {
                        let _ = &retained_by_rows;
                        row().height(20.0)
                    },
                ))
                .child(row().width_rx(|| -> f32 { panic!("sibling mount failed") }))
        })
    }));

    assert!(result.is_err());
    assert_eq!(Rc::strong_count(&resource), 1);
}

fn work(before: UiStats, after: UiStats) -> (u64, u64, u64, u64) {
    (
        after.nodes_restyled - before.nodes_restyled,
        after.layout_passes - before.layout_passes,
        after.paint_passes - before.paint_passes,
        after.fragments_built - before.fragments_built,
    )
}

#[test]
fn idle_means_idle() {
    let mut ui = Harness::new(|cx| {
        let n = cx.signal(1);
        column()
            .child(text_rx(n))
            .child(row().size(20.0).bg(RED).hover(|s| s.bg(BLUE)))
    });
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    let before = ui.ui.stats();
    let first = format!("{:?}", ui.ui.scene());
    let second = format!("{:?}", ui.frame());
    assert_eq!(first, second);
    assert_eq!(work(before, ui.ui.stats()), (0, 0, 0, 0));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);

    // A pointer move over something without hover styles costs nothing either.
    let result = ui.ui.handle(mara_types::WindowEvent::Pointer(
        mara_types::PointerEvent::new(
            mara_types::PointerId::MOUSE,
            mara_types::PointerEventKind::Move,
            mara_types::PointerType::Mouse,
            Point::new(500.0, 500.0),
            mara_types::Modifiers::NONE,
        ),
    ));
    assert!(!result.redraw);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn a_signal_change_touches_only_its_node() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let label = cx.signal("aaaa".to_string());
        let color = cx.signal(RED);
        out.set(Some((label, color)));
        column()
            .child(row().size(20.0).bg_rx(color))
            .child(text_rx(label))
            .children((0..50).map(|_| row().height(4.0).bg(BLUE)))
    });
    let (label, color) = handles.get().expect("mounted");

    let before = ui.ui.stats();
    color.set(Color::hex(0x00ff00));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    ui.frame();
    // One style, no layout, one fragment.
    assert_eq!(work(before, ui.ui.stats()), (1, 0, 1, 1));

    let before = ui.ui.stats();
    label.set("bbbbbb".to_string());
    ui.frame();
    // Same line height, so nothing else moves.
    assert_eq!(work(before, ui.ui.stats()), (0, 1, 1, 1));

    // Setting the same value again does no work at all.
    let before = ui.ui.stats();
    label.set("bbbbbb".to_string());
    color.set(Color::hex(0x00ff00));
    ui.frame();
    assert_eq!(work(before, ui.ui.stats()), (0, 0, 0, 0));
}

#[test]
fn the_waker_fires_for_writes_from_outside() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let n = cx.signal(0);
        out.set(Some(n));
        text_rx(n)
    });
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    ui.ui.set_waker(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let sender = handles.get().expect("mounted").sender();
    std::thread::spawn(move || sender.set(7))
        .join()
        .expect("sender thread");
    assert!(woken.load(Ordering::SeqCst) >= 1);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
    ui.frame();
    assert!(ui.ui.find_text("7").is_some());
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[derive(Clone, PartialEq)]
struct Item {
    id: u32,
    name: &'static str,
}

fn item(id: u32, name: &'static str) -> Item {
    Item { id, name }
}

type Created = Rc<RefCell<Vec<(u32, Signal<u32>)>>>;

/// A list whose rows each own a counter, so that state loss is visible.
fn keyed(items: Rc<Cell<Option<Signal<Vec<Item>>>>>, created: Created) -> Harness {
    Harness::new(move |cx| {
        let list = cx.signal(vec![item(1, "one"), item(2, "two"), item(3, "three")]);
        items.set(Some(list));
        column().child(each(
            list,
            |i| i.id,
            move |cx, row_item| {
                let id = row_item.with(|i| i.id);
                let clicks = cx.signal(0);
                created.borrow_mut().push((id, clicks));
                row()
                    .height(20.0)
                    .test_id(format!("row-{id}"))
                    .child(text_rx(move || row_item.with(|i| i.name)))
            },
        ))
    })
}

#[test]
fn keyed_reorder_keeps_nodes_and_signals() {
    let items = Rc::new(Cell::new(None));
    let created: Created = Rc::default();
    let mut ui = keyed(items.clone(), created.clone());
    let list = items.get().expect("mounted");
    let ids: Vec<NodeId> = (1..=3)
        .map(|i| ui.ui.find(&format!("row-{i}")).expect("row"))
        .collect();
    let second = created.borrow()[1].1;
    second.set(42);

    let before = ui.ui.stats();
    list.update(|l| l.reverse());
    ui.frame();
    assert_eq!(created.borrow().len(), 3, "no row was built again");
    assert_eq!(second.try_get(), Some(42));
    for (i, &id) in ids.iter().enumerate() {
        assert_eq!(ui.ui.find(&format!("row-{}", i + 1)), Some(id));
    }
    assert_eq!(ui.bounds("row-3").y, 0.0);
    assert_eq!(ui.bounds("row-1").y, 40.0);
    assert_eq!(ui.ui.stats().nodes, before.nodes);

    // Changing one item updates one row in place.
    let before = ui.ui.stats();
    list.update(|l| l[1].name = "TWO");
    ui.frame();
    assert_eq!(created.borrow().len(), 3);
    assert!(ui.ui.find_text("TWO").is_some());
    assert_eq!(work(before, ui.ui.stats()).3, 1);

    // Insert in the middle and remove the first.
    list.update(|l| {
        l.insert(1, item(4, "four"));
        l.remove(0);
    });
    ui.frame();
    assert_eq!(created.borrow().len(), 4);
    assert_eq!(second.try_get(), Some(42));
    assert_eq!(created.borrow()[2].1.try_get(), None, "row 3 is gone");
    assert_eq!(ui.bounds("row-4").y, 0.0);
    assert_eq!(ui.bounds("row-2").y, 20.0);
}

#[test]
fn repeated_keys_each_get_a_row() {
    let ui = Harness::new(|cx| {
        let list = cx.signal(vec![item(1, "a"), item(1, "b")]);
        column().child(each(
            list,
            |i| i.id,
            |_, i| text_rx(move || i.with(|i| i.name)),
        ))
    });
    assert!(ui.ui.find_text("a").is_some() && ui.ui.find_text("b").is_some());
}

#[test]
fn unmounting_leaves_no_nodes_or_signals() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let cleanups = Rc::new(Cell::new(0));
    let cleaned = cleanups.clone();
    let mut ui = Harness::new(move |cx| {
        let open = cx.signal(false);
        let list = cx.signal(Vec::<u32>::new());
        let page = cx.signal(0);
        out.set(Some((open, list, page)));
        let cleaned = cleaned.clone();
        column()
            .child(show(open, move |cx| {
                let n = cx.signal(5);
                let cleaned = cleaned.clone();
                cx.on_cleanup(move || cleaned.set(cleaned.get() + 1));
                column()
                    .child(text_rx(n))
                    .child(
                        canvas(move |p, size| {
                            p.fill_rect(Rect::new(0.0, 0.0, size.width, size.height), RED);
                            n.get();
                        })
                        .height(8.0),
                    )
                    .child(row().bg_rx(move || if n.get() > 0 { RED } else { BLUE }))
            }))
            .child(each(
                list,
                |i| *i,
                |_, i| row().hover(|s| s.bg_rx(move || RED)).child(text_rx(i)),
            ))
            .child(dynamic(move |cx| {
                let local = cx.signal(page.get());
                text_rx(local)
            }))
    });
    let (open, list, page) = handles.get().expect("mounted");
    let runtime = Runtime::stats();
    let nodes = ui.ui.stats().nodes;

    for round in 0..3 {
        open.set(true);
        list.set(vec![1, 2, 3]);
        page.set(round + 1);
        ui.frame();
        assert!(Runtime::stats().nodes > runtime.nodes);
        assert!(ui.ui.stats().nodes > nodes);
        open.set(false);
        list.set(Vec::new());
        ui.frame();
        assert_eq!(Runtime::stats(), runtime, "round {round}");
        assert_eq!(ui.ui.stats().nodes, nodes, "round {round}");
    }
    assert_eq!(cleanups.get(), 3);

    drop(ui);
    let after = Runtime::stats();
    assert_eq!((after.scopes, after.nodes, after.subscriptions), (0, 0, 0));
}

#[test]
fn a_handler_can_remove_its_own_subtree() {
    let created = Rc::new(Cell::new(None));
    let handler_signal = created.clone();
    let mut ui = Harness::new(move |cx| {
        let open = cx.signal(true);
        show(open, move |_| {
            let handler_signal = handler_signal.clone();
            row()
                .size(20.0)
                .focusable(true)
                .test_id("close")
                .on_click(move || {
                    handler_signal.set(Some(mara_reactive::signal(1)));
                    open.set(false);
                })
                .on_click(|| panic!("an unmounted handler ran"))
        })
    });

    ui.click("close");
    let local = created.get().expect("first handler ran");
    assert_eq!(local.try_get(), None);
    assert!(ui.ui.find("close").is_none());
    assert_eq!(ui.ui.focused(), None);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn seeded_edits_keep_list_scopes_current_during_exit_animations() {
    type Mounts = Rc<RefCell<Vec<Signal<u32>>>>;
    let keyed: Mounts = Rc::default();
    let virtualized: Mounts = Rc::default();
    let source = Cell::new(None);
    let make = |mounts: Mounts| {
        move |_: Scope, item: Signal<u32>| {
            mounts.borrow_mut().push(item);
            row()
                .height(16.0)
                .transition(Transition::new([Prop::Opacity], ms(100), Ease::LINEAR))
                .exit(|s| s.opacity(0.0))
                .child(text_rx(item))
        }
    };
    let mut ui = Harness::new(|cx| {
        let items = cx.signal(vec![]);
        source.set(Some(items));
        row()
            .child(each(items, |i| *i, make(keyed.clone())))
            .child(virtual_list(items, 16.0, |i| *i, make(virtualized.clone())).height(200.0))
    });
    let items = source.get().expect("mounted");
    let baseline = (Runtime::stats(), ui.ui.stats().nodes);
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut data = Vec::new();
    for edit in 0..512 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let at = (seed >> 8) as usize % data.len().max(1);
        match seed % 4 {
            0 | 1 if data.len() < 12 => data.insert(at, ((seed >> 16) % 8) as u32),
            2 if !data.is_empty() => {
                data.remove(at);
            }
            _ => data.reverse(),
        }
        items.set(data.clone());
        ui.advance(17);
        ui.frame();

        let mut expected = data.clone();
        expected.sort_unstable();
        for mounts in [&keyed, &virtualized] {
            let mut active: Vec<u32> = mounts.borrow().iter().filter_map(Signal::try_get).collect();
            active.sort_unstable();
            assert_eq!(active, expected, "edit {edit}");
        }
    }

    items.set(Vec::new());
    ui.frame();
    ui.advance(200);
    ui.frame();
    assert_eq!((Runtime::stats(), ui.ui.stats().nodes), baseline);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn content_that_is_going_away_never_reads_stale_data() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let selected = cx.signal(Some("Ada"));
        let names = cx.signal(vec![1_u32, 2]);
        out.set(Some((selected, names)));
        column()
            .child(show(
                move || selected.get().is_some(),
                // Panics if it ever runs while nothing is selected.
                move |_| text_rx(move || selected.get().expect("selected")),
            ))
            .child(each(
                names,
                |n| *n,
                move |_, n| {
                    let id = n.get();
                    text_rx(move || {
                        names.with(|all| *all.iter().find(|&&x| x == id).expect("listed"))
                    })
                },
            ))
    });
    let (selected, names) = handles.get().expect("mounted");
    selected.set(None);
    names.set(vec![2]);
    ui.frame();
    assert!(ui.ui.find_text("Ada").is_none() && ui.ui.find_text("1").is_none());
    selected.set(Some("Grace"));
    ui.frame();
    assert!(ui.ui.find_text("Grace").is_some());
}

#[test]
fn show_else_and_options_take_no_space_when_empty() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let mut ui = Harness::new(move |cx| {
        let on = cx.signal(true);
        out.set(Some(on));
        column()
            .gap(10.0)
            .child(show_else(
                on,
                |_| row().height(20.0).bg(RED),
                |_| row().height(30.0).bg(BLUE),
            ))
            .child(None::<Element>)
            .child(show(move || !on.get(), |_| row().height(5.0)))
            .child(row().height(1.0).test_id("after"))
    });
    assert_eq!(ui.bounds("after").y, 30.0);
    handles.get().expect("mounted").set(false);
    ui.frame();
    assert!(rect_of(ui.ui.scene(), BLUE).is_some() && rect_of(ui.ui.scene(), RED).is_none());
    assert_eq!(ui.bounds("after").y, 30.0 + 10.0 + 5.0 + 10.0);
}

#[test]
fn canvas_redraws_for_its_signals_and_size() {
    let handles = Rc::new(Cell::new(None));
    let out = handles.clone();
    let draws = Rc::new(Cell::new(0));
    let counted = draws.clone();
    let mut ui = Harness::sized(
        move |cx| {
            let level = cx.signal(0.5_f32);
            out.set(Some(level));
            column().child(
                canvas(move |p, size| {
                    counted.set(counted.get() + 1);
                    p.fill_rect(
                        Rect::new(0.0, 0.0, size.width * level.get(), size.height),
                        RED,
                    );
                })
                .height(10.0),
            )
        },
        200.0,
        100.0,
    );
    let drawn = |ui: &Harness| {
        ui.ui
            .scene()
            .ops()
            .iter()
            .find_map(|op| match op {
                Op::Rect(r) => Some((r.shape.rect.width, r.transform)),
                _ => None,
            })
            .expect("canvas rect")
    };
    assert_eq!(drawn(&ui).0, 100.0);
    assert_eq!(draws.get(), 1);
    handles.get().expect("mounted").set(0.25);
    ui.frame();
    assert_eq!(drawn(&ui).0, 50.0);
    ui.send(mara_types::WindowEvent::Resized(Size::new(400.0, 100.0)));
    assert_eq!(drawn(&ui).0, 100.0);
    assert_eq!(draws.get(), 3);
}

#[test]
fn text_color_changes_repaint_without_layout() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let color = cx.signal(RED);
        out.set(Some(color));
        column()
            .color_rx(color)
            .child("inherits")
            .child(row().size(10.0).bg(BLUE))
    });
    let before = ui.ui.stats();
    handle.get().expect("mounted").set(BLUE);
    ui.frame();
    assert_eq!(work(before, ui.ui.stats()).1, 0, "no layout");
    let painted = ui
        .ui
        .scene()
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Glyphs(run) if run.brush == mara_scene::Brush::Solid(BLUE)));
    assert!(painted);
}

#[test]
fn extra_fonts_join_the_system_ones() {
    let mut ui = Ui::new(
        |_| {
            column()
                .align(Align::Start)
                .font_family("JetBrains Mono")
                .child(text("iiii").test_id("narrow"))
                .child(text("wwww").test_id("wide"))
        },
        UiConfig {
            // Bytes that are no font are ignored.
            fonts: vec![common::font("JetBrainsMono-Regular.ttf"), vec![1, 2, 3]],
            ..UiConfig::default()
        },
    );
    ui.frame(std::time::Instant::now());
    let width = |id| {
        ui.bounds(ui.find(id).expect("node"))
            .expect("laid out")
            .width
    };
    assert_eq!(width("narrow"), width("wide"), "a monospace font was used");
}
