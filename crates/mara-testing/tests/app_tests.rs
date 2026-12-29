//! Integration tests for `mara-testing`.

use mara_reactive::Scope;
use mara_testing::{
    Color, HostRequest, Point, Query, Role, TestApp, Wakeup, role, role_name, test_id,
    text_contains,
};
use mara_ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Helper button matching the README counter style (mara-widgets is not built yet).
fn button(label: &'static str) -> Element {
    row()
        .role(Role::Button)
        .padding((8.0, 14.0))
        .radius(6.0)
        .bg(Color::hex(0x2563eb))
        .color(Color::WHITE)
        .hover(|s| s.bg(Color::hex(0x1d4ed8)))
        .active(|s| s.bg(Color::hex(0x1e40af)))
        .cursor(CursorIcon::Pointer)
        .child(label)
}

/// Counter example matching the README.
fn counter(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .gap(12.0)
        .padding(24.0)
        .child(text_rx(move || format!("Count: {}", count.get())).font_size(20.0))
        .child(button("Add one").on_click(move || count.update(|n| *n += 1)))
}

#[derive(Clone, PartialEq)]
struct Todo {
    id: u32,
    title: String,
    done: bool,
}

fn todo_app(cx: Scope) -> Element {
    let next_id = cx.signal(3u32);
    let todos = cx.signal(vec![
        Todo {
            id: 1,
            title: "Buy milk".into(),
            done: false,
        },
        Todo {
            id: 2,
            title: "Read docs".into(),
            done: true,
        },
    ]);

    let add = move || {
        let id = next_id.get_untracked();
        next_id.set(id + 1);
        todos.update(|list| {
            list.push(Todo {
                id,
                title: format!("Task {id}"),
                done: false,
            });
        });
    };

    column()
        .padding(16.0)
        .gap(10.0)
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .align(Align::Center)
                .child(text("Todos").font_size(20.0))
                .child(
                    text_rx(move || {
                        let list = todos.get();
                        let remaining = list.iter().filter(|t| !t.done).count();
                        format!("{remaining} left")
                    })
                    .test_id("remaining"),
                ),
        )
        .child(button("Add task").test_id("add-task").on_click(add))
        .child(column().gap(6.0).child(each(
            todos,
            |t| t.id,
            move |_, item| {
                let id = item.get_untracked().id;
                row()
                    .gap(8.0)
                    .padding(8.0)
                    .radius(6.0)
                    .bg(Color::hex(0xf1f5f9))
                    .align(Align::Center)
                    .test_id(format!("todo-{id}"))
                    .child(
                        row()
                            .role(Role::Checkbox)
                            .aria_label(format!("Toggle {id}"))
                            .size(20.0)
                            .radius(4.0)
                            .bg_rx(move || {
                                if item.get().done {
                                    Color::hex(0x16a34a)
                                } else {
                                    Color::hex(0xe2e8f0)
                                }
                            })
                            .on_click(move || {
                                todos.update(|list| {
                                    if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                                        t.done = !t.done;
                                    }
                                });
                            }),
                    )
                    .child(
                        text_rx(move || {
                            let t = item.get();
                            if t.done {
                                format!("[x] {}", t.title)
                            } else {
                                format!("[ ] {}", t.title)
                            }
                        })
                        .grow(1.0),
                    )
                    .child(
                        row()
                            .role(Role::Button)
                            .aria_label(format!("Delete {id}"))
                            .padding((4.0, 8.0))
                            .radius(4.0)
                            .bg(Color::hex(0xef4444))
                            .color(Color::WHITE)
                            .on_click(move || {
                                todos.update(|list| list.retain(|t| t.id != id));
                            })
                            .child("Delete"),
                    )
            },
        )))
}

#[test]
fn counter_matches_readme_and_snapshots() {
    let mut app = TestApp::builder().size(320.0, 160.0).build(counter);
    assert!(app.find("Count: 0").is_some());
    app.assert_idle();
    app.snapshot("counter_initial");

    // Two consecutive clicks must be two separate clicks.
    app.click(role_name(Role::Button, "Add one"));
    app.click("Add one");
    assert!(app.find("Count: 2").is_some());
    assert!(app.find(text_contains("2")).is_some());
    app.assert_idle();
    app.snapshot("counter_two");

    // Cursor request was captured when hovering/clicking the button.
    assert!(
        app.requests()
            .contains(&HostRequest::SetCursor(CursorIcon::Pointer))
    );
}

#[test]
fn todo_list_add_toggle_delete() {
    let mut app = TestApp::builder().size(420.0, 320.0).build(todo_app);
    assert!(app.find("1 left").is_some());
    assert!(app.find(text_contains("Buy milk")).is_some());
    app.snapshot("todo_initial");

    app.click(test_id("add-task"));
    assert!(app.find("2 left").is_some());
    assert!(app.find(text_contains("Task 3")).is_some());

    // Toggle task 1 done using role + aria_label.
    app.click(role_name(Role::Checkbox, "Toggle 1"));
    assert!(app.find("1 left").is_some());
    assert!(app.find("[x] Buy milk").is_some());

    // Delete task 2 using role + name.
    app.click(role_name(Role::Button, "Delete 2"));
    assert!(app.find(text_contains("Read docs")).is_none());
    assert!(app.find("1 left").is_some());

    // Keyboard activation on the focused checkbox toggles it back.
    app.click(role_name(Role::Checkbox, "Toggle 1"));
    assert!(app.find("2 left").is_some());
    app.key("Space");
    assert!(app.find("1 left").is_some());

    app.assert_idle();
}

#[test]
fn scrolling_moves_content_and_clamps() {
    let mut app = TestApp::builder().size(300.0, 180.0).build(|_| {
        column()
            .height(180.0)
            .overflow(Overflow::Scroll)
            .test_id("scroller")
            .children((0..20).map(|i| {
                row()
                    .height(30.0)
                    .shrink(0.0)
                    .padding((4.0, 10.0))
                    .child(format!("Row {i}"))
            }))
    });

    let scroller = app.find(test_id("scroller")).expect("scroller");
    assert_eq!(app.ui().scroll_offset(scroller), Some(Point::new(0.0, 0.0)));
    let max_y = app.ui().scroll_max(scroller).expect("max").y;
    assert!(max_y > 300.0, "expected scrollable overflow, got {max_y}");

    // Negative y scrolls down (toward the end).
    app.scroll(test_id("scroller"), (0.0, -120.0));
    assert_eq!(
        app.ui().scroll_offset(scroller),
        Some(Point::new(0.0, 120.0))
    );
    let tree = app.tree();
    assert!(tree.contains("[scroll 0,120/0,"), "tree dump:\n{tree}");

    // Scrolling past the end clamps cleanly.
    app.scroll(test_id("scroller"), -5000.0);
    assert_eq!(
        app.ui().scroll_offset(scroller),
        Some(Point::new(0.0, max_y))
    );

    // Positive y scrolls back toward the top.
    app.scroll(test_id("scroller"), 100.0);
    assert_eq!(
        app.ui().scroll_offset(scroller),
        Some(Point::new(0.0, max_y - 100.0))
    );

    // The scrollbar stays for a second and fades; then nothing is left to do.
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn missing_query_panics_with_tree_and_hints() {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut app = TestApp::builder().size(300.0, 120.0).build(|_| {
            column()
                .child(
                    row()
                        .test_id("submit-btn")
                        .role(Role::Button)
                        .child("Submit Form"),
                )
                .child(text("Secret").visible(false))
        });
        app.click("submit-btn");
    }));
    let msg = panic_message(result);
    assert!(msg.contains("matched no visible elements"), "got:\n{msg}");
    assert!(msg.contains("test_id(\"submit-btn\")"), "got:\n{msg}");
    assert!(msg.contains("Button id=\"submit-btn\""), "got:\n{msg}");
    assert!(msg.contains("rect="), "got:\n{msg}");
    assert!(msg.contains("[hidden]"), "got:\n{msg}");

    let partial = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut app = TestApp::new(|_| text("Hello World"));
        app.click("Hello");
    }));
    let msg = panic_message(partial);
    assert!(msg.contains("text_contains(\"Hello\")"), "got:\n{msg}");
    assert!(msg.contains("Hello World"), "got:\n{msg}");
}

#[test]
fn ambiguous_query_panics_with_highlighted_tree() {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut app = TestApp::builder().size(300.0, 120.0).build(|_| {
            column()
                .child(row().role(Role::Button).child("Delete"))
                .child(row().role(Role::Button).child("Delete"))
        });
        app.click("Delete");
    }));
    let msg = panic_message(result);
    assert!(
        msg.contains("is ambiguous: matched 2 elements"),
        "got:\n{msg}"
    );
    assert!(msg.contains(">>> "), "got:\n{msg}");
    assert_eq!(msg.matches(">>> ").count(), 2, "got:\n{msg}");
}

#[test]
fn tree_shows_focus_role_name_text_and_rect() {
    let mut app = TestApp::builder().size(300.0, 120.0).build(|_| {
        column()
            .child(
                row()
                    .role(Role::Button)
                    .aria_label("Save file")
                    .aria_value("ready")
                    .test_id("save")
                    .focusable(true)
                    .on_click(|| {})
                    .child("Save"),
            )
            .child(row().role(Role::Group).disabled(true).child("Locked"))
    });
    app.key("Tab");
    let tree = app.tree();
    assert!(
        tree.contains("viewport: 300x120 logical (scale 1)"),
        "{tree}"
    );
    assert!(
        tree.contains("Button id=\"save\" name=\"Save file\" value=\"ready\""),
        "{tree}"
    );
    assert!(tree.contains("text=\"Save\""), "{tree}");
    assert!(tree.contains("[focus-visible]"), "{tree}");
    assert!(tree.contains("[disabled]"), "{tree}");
}

#[test]
fn pointer_keyboard_drag_resize_scale_and_clipboard() {
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let log_view = log.clone();
    let mut app = TestApp::builder().size(400.0, 200.0).build(move |_| {
        let l1 = log_view.clone();
        let l2 = log_view.clone();
        let l3 = log_view.clone();
        let l4 = log_view.clone();
        let l5 = log_view.clone();
        column()
            .on_key_down(move |e| {
                if let Some(k) = e.key() {
                    l1.borrow_mut().push(format!(
                        "key:{:?}:ctrl={}:shift={}:text={:?}",
                        k.key, k.modifiers.control, k.modifiers.shift, k.text
                    ));
                }
            })
            .child(
                row()
                    .size(100.0)
                    .test_id("pad")
                    .on_click(move || l2.borrow_mut().push("click".into()))
                    .on_double_click(move || l3.borrow_mut().push("double".into()))
                    .on_pointer_down(move |e| {
                        l4.borrow_mut().push(format!("down:{:?}", e.button()));
                    })
                    .on_pointer_move(move |e| {
                        let p = e.position();
                        l5.borrow_mut().push(format!("move:{:.0},{:.0}", p.x, p.y));
                    }),
            )
    });

    app.hover(test_id("pad"));
    app.click(test_id("pad"));
    app.click(test_id("pad"));
    assert!(app.ui().is_hovered(app.find(test_id("pad")).expect("pad")));
    assert!(
        !log.borrow().iter().any(|s| s == "double"),
        "separate click() calls should not trigger double_click: {:?}",
        log.borrow()
    );
    assert_eq!(log.borrow().iter().filter(|s| *s == "click").count(), 2);

    app.double_click(test_id("pad"));
    assert!(log.borrow().iter().any(|s| s == "double"));

    app.right_click(test_id("pad"));
    assert!(log.borrow().iter().any(|s| s == "down:Some(Secondary)"));

    log.borrow_mut().clear();
    app.drag(test_id("pad"), (200.0, 150.0));
    assert!(log.borrow().iter().any(|s| s == "down:Some(Primary)"));
    assert!(log.borrow().iter().any(|s| s.starts_with("move:")));

    log.borrow_mut().clear();
    app.key("Ctrl+A");
    assert_eq!(
        log.borrow().as_slice(),
        ["key:Character(\"a\"):ctrl=true:shift=false:text=None"]
    );

    log.borrow_mut().clear();
    app.type_text("Hi");
    assert!(
        log.borrow()
            .iter()
            .any(|s| s.contains("text=Some(\"H\")") && s.contains("shift=true"))
    );
    assert!(
        log.borrow()
            .iter()
            .any(|s| s.contains("text=Some(\"i\")") && s.contains("shift=false"))
    );

    // These events are forwarded to Ui without panicking (mara-ui does not
    // handle Ime/ClipboardText yet).
    app.paste("pasted text");
    app.ime_preedit("kan", Some(0..3));
    app.ime_commit("漢");

    app.resize(640.0, 360.0);
    assert_eq!(app.scene().size, (640, 360));
    app.set_scale(2.0);
    assert_eq!(app.scene().size, (1280, 720));

    // Advance steps cleanly even when idle.
    let before = app.now();
    app.advance(250);
    assert_eq!(app.now().duration_since(before).as_millis(), 250);
    assert_eq!(app.wakeup(), Wakeup::Idle);

    // No clipboard write request was emitted, so clipboard() is None.
    assert_eq!(app.clipboard(), None);
    app.assert_idle();
}

#[test]
fn query_role_without_name_matches_all_of_role() {
    let app = TestApp::new(|_| {
        column()
            .child(row().role(Role::Button).child("A"))
            .child(row().role(Role::Button).child("B"))
            .child(row().role(Role::Checkbox).aria_label("Check"))
    });
    assert_eq!(app.find_all(role(Role::Button)).len(), 2);
    assert_eq!(app.find_all(role(Role::Checkbox)).len(), 1);
    assert_eq!(app.find_all(Query::text("A")).len(), 1);
    assert_eq!(app.find_all(Query::role(Role::Button).name("B")).len(), 1);
}

fn panic_message(result: std::thread::Result<()>) -> String {
    let err = result.expect_err("expected panic");
    if let Some(s) = err.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = err.downcast_ref::<&str>() {
        (*s).to_string()
    } else {
        "non-string panic".into()
    }
}

/// Remembers the latest time it was painted with.
struct ClockProbe(Rc<std::cell::Cell<Option<std::time::Instant>>>);

impl mara_ui::Leaf for ClockProbe {
    fn measure(&mut self, _cx: &mut mara_ui::LeafCx<'_>, _width: Option<f32>) -> mara_ui::Size {
        mara_ui::Size::new(20.0, 20.0)
    }

    fn paint(
        &mut self,
        cx: &mut mara_ui::LeafCx<'_>,
        _rect: mara_ui::Rect,
        _out: &mut mara_scene::Scene,
    ) {
        self.0.set(self.0.get().max(Some(cx.now)));
    }
}

#[test]
fn clicks_do_not_move_the_clock_the_ui_sees() {
    let seen = Rc::new(std::cell::Cell::new(None));
    let probe = seen.clone();
    let mut app = TestApp::builder()
        .size(200.0, 100.0)
        .build(move |cx: Scope| {
            let count = cx.signal(0);
            mara_ui::leaf(ClockProbe(probe), move || count.get())
                .test_id("probe")
                // The release flushes this before any frame has run.
                .on_pointer_down(move |_| count.update(|n| *n += 1))
        });
    let before = app.now();
    for _ in 0..5 {
        app.click(test_id("probe"));
    }
    assert_eq!(app.now(), before, "clicking takes no time");
    let latest = seen.get().expect("painted");
    assert!(
        latest <= before,
        "the UI saw a time {:?} ahead",
        latest.duration_since(before)
    );
}

#[test]
fn settle_runs_animations_and_soon_timers_but_leaves_far_ones() {
    let soon_fired = Rc::new(std::cell::Cell::new(false));
    let far_fired = Rc::new(std::cell::Cell::new(false));
    let soon = soon_fired.clone();
    let far = far_fired.clone();
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let open = cx.signal(true);
        cx.timeout(std::time::Duration::from_secs(2), move || {
            soon.set(true);
        });
        cx.timeout(std::time::Duration::from_secs(60), move || {
            far.set(true);
        });
        column()
            .child(
                row()
                    .role(Role::Button)
                    .on_click(move || open.set(false))
                    .child("Hide"),
            )
            .child(show(open, |_| {
                row().exit(|s| s.opacity(0.0)).child("Panel")
            }))
    });

    app.click("Hide");
    assert!(app.find("Panel").is_some(), "still exiting");
    app.settle();
    assert!(app.find("Panel").is_none(), "exit finished");
    assert!(soon_fired.get(), "near timeout ran");
    assert!(!far_fired.get(), "far timeout was left waiting");
    assert!(matches!(app.wakeup(), Wakeup::At(_)));
}

#[test]
fn settle_panics_helpfully_on_endless_animation() {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut app = TestApp::builder().size(200.0, 100.0).build(|_| {
            let pulse = Keyframes::new(ms(100), [(0.0, 0.2_f32), (1.0, 1.0_f32)])
                .forever()
                .play();
            row().size(40.0).opacity_rx(pulse).test_id("spinner")
        });
        app.settle();
    }));
    let msg = panic_message(result);
    assert!(msg.contains("did not settle"), "got:\n{msg}");
    assert!(msg.contains("advance(ms)"), "got:\n{msg}");
    assert!(msg.contains("spinner"), "got:\n{msg}");
}

#[test]
fn settle_panics_helpfully_on_short_interval() {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut app = TestApp::builder().size(200.0, 100.0).build(|cx| {
            let count = cx.signal(0_u32);
            cx.interval(ms(200), move || count.update(|n| *n += 1));
            text_rx(count)
        });
        app.settle();
    }));
    let msg = panic_message(result);
    assert!(msg.contains("did not settle"), "got:\n{msg}");
    assert!(msg.contains("due in 200ms"), "got:\n{msg}");
    assert!(msg.contains("advance(ms)"), "got:\n{msg}");
}
