//! Views written the way a newcomer would write them: plain functions, no
//! clones, no turbofish, no lifetimes. Each one is mounted and used.

mod common;

use common::Harness;
use mara_ui::prelude::*;

// Counter

fn button<R>(label: &'static str, on_click: impl FnMut() -> R + 'static) -> Element {
    row()
        .padding((8.0, 14.0))
        .radius(8.0)
        .bg(Color::hex(0x2563eb))
        .color(Color::WHITE)
        .cursor(CursorIcon::Pointer)
        .hover(|s| s.bg(Color::hex(0x1d4ed8)))
        .active(|s| s.scale(0.97))
        .focus_visible(|s| s.border(2.0, Color::hex(0x93c5fd)))
        .role(Role::Button)
        .test_id(label)
        .on_click(on_click)
        .child(label)
}

fn counter(cx: Scope) -> Element {
    let count = cx.signal(0);
    let doubled = cx.memo(move || count.get() * 2);

    column()
        .center()
        .gap(12.0)
        .child(text_rx(count).font_size(48.0).bold())
        .child(text_rx(move || format!("Doubled: {}", doubled.get())))
        .child(
            row()
                .gap(8.0)
                .child(button("Less", move || count.update(|c| *c -= 1)))
                .child(button("More", move || count.update(|c| *c += 1))),
        )
        .child(show(
            move || count.get() > 2,
            |_| text("That is a lot").color(Color::hex(0xb91c1c)),
        ))
}

#[test]
fn counter_counts() {
    let mut ui = Harness::new(counter);
    assert!(ui.ui.find_text("0").is_some());
    for _ in 0..3 {
        ui.click("More");
    }
    assert!(ui.ui.find_text("3").is_some());
    assert!(ui.ui.find_text("Doubled: 6").is_some());
    assert!(ui.ui.find_text("That is a lot").is_some());
    ui.click("Less");
    assert!(ui.ui.find_text("2").is_some());
    assert!(ui.ui.find_text("That is a lot").is_none());
}

// Todo list

#[derive(Clone, PartialEq)]
struct Todo {
    id: u32,
    title: String,
    done: bool,
}

fn todo_row(todos: Signal<Vec<Todo>>, todo: Signal<Todo>) -> Element {
    let id = todo.with(|t| t.id);
    row()
        .gap(8.0)
        .padding(8.0)
        .align(Align::Center)
        .test_id(format!("todo-{id}"))
        .child(
            column()
                .size(16.0)
                .radius(4.0)
                .border(1.0, Color::hex(0x94a3b8))
                .bg_rx(move || {
                    if todo.with(|t| t.done) {
                        Color::hex(0x22c55e)
                    } else {
                        Color::WHITE
                    }
                })
                .test_id(format!("check-{id}"))
                .on_click(move || {
                    todos.update(|list| {
                        for t in list.iter_mut().filter(|t| t.id == id) {
                            t.done = !t.done;
                        }
                    })
                }),
        )
        .child(text_rx(move || todo.get().title).grow(1.0))
        .child(
            text("remove")
                .color(Color::hex(0x64748b))
                .test_id(format!("remove-{id}"))
                .on_click(move || todos.update(|list| list.retain(|t| t.id != id))),
        )
}

fn todo_list(cx: Scope) -> Element {
    let todos = cx.signal(vec![
        Todo {
            id: 1,
            title: "Water the plants".to_string(),
            done: false,
        },
        Todo {
            id: 2,
            title: "Write the report".to_string(),
            done: true,
        },
    ]);
    let next_id = cx.signal(3);
    let open = cx.memo(move || todos.with(|list| list.iter().filter(|t| !t.done).count()));

    column()
        .padding(16.0)
        .gap(4.0)
        .child(text("Today").font_size(20.0).bold())
        .child(text_rx(move || format!("{} open", open.get())))
        .child(each(todos, |t| t.id, move |_, todo| todo_row(todos, todo)))
        .child(divider())
        .child(text("Add").test_id("add").on_click(move || {
            let id = next_id.get();
            next_id.set(id + 1);
            todos.update(|list| {
                list.push(Todo {
                    id,
                    title: format!("Task {id}"),
                    done: false,
                });
            });
        }))
}

#[test]
fn todo_list_adds_checks_and_removes() {
    let mut ui = Harness::new(todo_list);
    assert!(ui.ui.find_text("1 open").is_some());
    ui.click("add");
    assert!(ui.ui.find_text("Task 3").is_some());
    assert!(ui.ui.find_text("2 open").is_some());
    ui.click("check-1");
    assert!(ui.ui.find_text("1 open").is_some());
    ui.click("remove-2");
    assert!(ui.ui.find_text("Write the report").is_none());
    assert!(ui.ui.find("todo-1").is_some() && ui.ui.find("todo-2").is_none());
}

// Chat row

struct Message {
    author: &'static str,
    time: &'static str,
    body: &'static str,
    initials: &'static str,
}

fn avatar(initials: &'static str) -> Element {
    stack()
        .center()
        .size(36.0)
        .shrink(0.0)
        .rounded_full()
        .bg(linear_gradient(
            135.0,
            [Color::hex(0x6366f1), Color::hex(0xec4899)],
        ))
        .color(Color::WHITE)
        .font_size(13.0)
        .test_id("avatar")
        .child(initials)
}

fn chat_row(message: Message) -> Element {
    row()
        .gap(10.0)
        .padding((8.0, 12.0))
        .hover(|s| s.bg(Color::hex(0xf1f5f9)))
        .child(avatar(message.initials))
        .child(
            column()
                .gap(2.0)
                .grow(1.0)
                .min_width(0.0)
                .child(rich_text([
                    span(message.author).bold(),
                    span("  "),
                    span(message.time).color(Color::hex(0x64748b)).size(11.0),
                ]))
                .child(text(message.body).line_height(1.4).test_id("body")),
        )
}

fn chat(_cx: Scope) -> Element {
    let messages = [
        Message {
            author: "Ada",
            time: "12:04",
            initials: "AL",
            body: "The layout pass is done. It wraps long lines like a browser would, \
                   so a chat message can be as long as it likes.",
        },
        Message {
            author: "Grace",
            time: "12:05",
            initials: "GH",
            body: "Nice.",
        },
    ];
    column()
        .overflow_y(Overflow::Scroll)
        .test_id("chat")
        .children(messages.into_iter().map(chat_row))
}

#[test]
fn chat_rows_wrap_beside_a_fixed_avatar() {
    let ui = Harness::sized(chat, 320.0, 480.0);
    let avatar = ui.bounds("avatar");
    assert_eq!((avatar.width, avatar.height), (36.0, 36.0));
    let body = ui.bounds("body");
    assert_eq!(body.x, 12.0 + 36.0 + 10.0);
    assert_eq!(body.width, 320.0 - body.x - 12.0);
    assert!(body.height > 14.0 * 1.4 * 3.0, "long text wraps: {body:?}");
}

// Settings card

fn toggle(on: Signal<bool>, name: &'static str) -> Element {
    row()
        .width(40.0)
        .height(24.0)
        .padding(2.0)
        .radius(12.0)
        .role(Role::Switch)
        .aria_label(name)
        .aria_value_rx(move || if on.get() { "on" } else { "off" })
        .test_id(name)
        .bg_rx(move || {
            if on.get() {
                Color::hex(0x22c55e)
            } else {
                Color::hex(0xcbd5e1)
            }
        })
        .justify_rx(move || {
            if on.get() {
                Justify::End
            } else {
                Justify::Start
            }
        })
        .on_click(move || on.update(|v| *v = !*v))
        .child(column().size(20.0).rounded_full().bg(Color::WHITE))
}

fn setting(title: &'static str, hint: &'static str, control: Element) -> Element {
    row()
        .gap(12.0)
        .align(Align::Center)
        .child(
            column()
                .grow(1.0)
                .child(text(title).font_weight(weight::MEDIUM))
                .child(text(hint).font_size(12.0).color(Color::hex(0x64748b))),
        )
        .child(control)
}

fn settings_card(cx: Scope) -> Element {
    let notifications = cx.signal(true);
    let sounds = cx.signal(false);

    column()
        .max_width(360.0)
        .margin((24.0, 16.0))
        .padding(20.0)
        .gap(16.0)
        .radius(16.0)
        .smoothing(0.6)
        .bg(Color::WHITE)
        .border(1.0, Color::hex(0xe2e8f0))
        .shadow([
            Shadow::new(0.0, 1.0, 2.0, Color::rgba8(15, 23, 42, 20)),
            Shadow::new(0.0, 8.0, 24.0, Color::rgba8(15, 23, 42, 24)),
        ])
        .child(text("Settings").font_size(18.0).bold())
        .child(setting(
            "Notifications",
            "Mentions and direct messages",
            toggle(notifications, "notifications"),
        ))
        .child(divider())
        .child(setting(
            "Sounds",
            "Play a sound for new messages",
            toggle(sounds, "sounds").disabled_rx(move || !notifications.get()),
        ))
        .child(
            grid()
                .grid_columns([fr(1.0), fr(1.0)])
                .gap(8.0)
                .child(
                    svg_path("M5 12l5 5L20 7")
                        .view_box(0.0, 0.0, 24.0, 24.0)
                        .size(16.0)
                        .stroke(2.5, Color::hex(0x16a34a)),
                )
                .child(
                    canvas(move |painter, size| {
                        let level = if sounds.get() {
                            size.width
                        } else {
                            size.width * 0.25
                        };
                        painter.fill_rounded(
                            Rect::new(0.0, 0.0, level, size.height),
                            3.0,
                            Color::hex(0x22c55e),
                        );
                    })
                    .height(6.0),
                ),
        )
}

#[test]
fn settings_card_switches_and_disables() {
    let mut ui = Harness::sized(settings_card, 480.0, 640.0);
    let value = |ui: &Harness, id: &str| {
        let node = ui.ui.find(id).expect("switch");
        ui.ui.aria_value(node).map(|v| v.to_string())
    };
    assert_eq!(value(&ui, "sounds").as_deref(), Some("off"));
    ui.click("sounds");
    assert_eq!(value(&ui, "sounds").as_deref(), Some("on"));
    ui.click("notifications");
    assert!(ui.ui.is_disabled(ui.ui.find("sounds").expect("switch")));
    ui.click("sounds");
    assert_eq!(value(&ui, "sounds").as_deref(), Some("on"), "disabled");
    assert!(ui.ui.diagnostics().is_empty());
}

/// Draws the views above to PNG files, to be looked at by a person:
/// `scripts/cargo test -p mara-ui --test api snapshots -- --ignored --nocapture`.
#[test]
#[ignore = "writes images to the temp directory"]
fn snapshots() {
    let dir = std::env::temp_dir().join("mara-ui-snapshots");
    std::fs::create_dir_all(&dir).expect("temp dir");
    type View = fn(Scope) -> Element;
    let views: [(&str, View, f32, f32); 4] = [
        ("counter", counter, 320.0, 260.0),
        ("todo", todo_list, 340.0, 220.0),
        ("chat", chat, 340.0, 240.0),
        ("settings", settings_card, 420.0, 300.0),
    ];
    for (name, view, width, height) in views {
        for scale in [1.0, 1.25, 2.0] {
            let mut ui = Harness::with(
                view,
                mara_ui::UiConfig {
                    size: Size::new(width, height),
                    scale,
                    ..mara_ui::UiConfig::default()
                },
            );
            if name == "counter" {
                for _ in 0..3 {
                    ui.click("More");
                }
            }
            if name == "settings" {
                ui.click("sounds");
            }
            let path = dir.join(format!("{name}-{scale}.png"));
            ui.render().save(&path);
            println!("{}", path.display());
        }
    }
}

#[test]
fn misplaced_setters_warn_once_per_site_in_debug() {
    let ui = Harness::new(|cx| {
        let key = cx.signal(0_u32);
        let items = cx.signal(vec![1_u32]);
        let mut root = column();
        for _ in 0..3 {
            root = root.child(row().fill(Color::BLACK));
        }
        root.child(text("hi").stroke(1.0, Color::BLACK))
            .child(column().view_box(0.0, 0.0, 10.0, 10.0))
            .child(row().fit(ImageFit::Contain))
            .child(row().reset_on(key))
            .child(
                svg_path("M0 0 L10 10")
                    .view_box(0.0, 0.0, 10.0, 10.0)
                    .fill(Color::BLACK)
                    .stroke(1.0, Color::BLACK),
            )
            .child(
                image(Image::new(ImageId(1), (1, 1), 0, vec![0, 0, 0, 255])).fit(ImageFit::Cover),
            )
            .child(virtual_list(items, 20.0, |i| *i, |_, i| text_rx(i)).reset_on(key))
    });
    let diags = ui.ui.diagnostics();
    if cfg!(debug_assertions) {
        assert_eq!(diags.len(), 5, "unexpected diagnostics: {diags:?}");
        assert!(diags.iter().any(
            |d| d.contains(".fill() only applies to path elements, not to row")
                && d.contains("api.rs:")
        ));
        assert!(diags.iter().any(|d| {
            d.contains(".stroke() only applies to path elements, not to text")
                && d.contains("api.rs:")
        }));
        assert!(diags.iter().any(|d| {
            d.contains(".view_box() only applies to path elements, not to column")
                && d.contains("api.rs:")
        }));
        assert!(diags.iter().any(|d| {
            d.contains(".fit() only applies to image and video elements, not to row")
                && d.contains("api.rs:")
        }));
        assert!(diags.iter().any(|d| {
            d.contains(".reset_on() only applies to virtual_list elements, not to row")
                && d.contains("api.rs:")
        }));
    } else {
        assert!(
            diags.is_empty(),
            "release builds must not emit warnings: {diags:?}"
        );
    }
}
