# Mara Guide

Mara is a retained-mode Rust GUI framework with fine-grained signals. What it is for: [VISION.md](VISION.md). A view function runs once to build an `Element` tree. After that, signal updates modify mounted nodes in place.

## Contents

- [From an empty project to a reading list](#from-an-empty-project-to-a-reading-list)
- [Signals and ownership](#signals-and-ownership)
- [Layout](#layout)
- [Styling and state styles](#styling-and-state-styles)
- [Theme](#theme)
- [Controls and their parts](#controls-and-their-parts)
- [Your own look](#your-own-look)
- [Lists](#lists)
- [Text and rich text](#text-and-rich-text)
- [Input and focus](#input-and-focus)
- [Touch, touchpad and pen](#touch-touchpad-and-pen)
- [Windows and their bar](#windows-and-their-bar)
- [Several monitors](#several-monitors)
- [Rich text editing with objects](#rich-text-editing-with-objects)
- [Animation](#animation)
- [Overlays](#overlays)
- [Async work and threads](#async-work-and-threads)
- [Custom drawing with canvas](#custom-drawing-with-canvas)
- [Own effects](#own-effects)
- [3D scenes](#3d-scenes)
- [Models from files](#models-from-files)
- [Images](#images)
- [Video](#video)
- [Testing](#testing)
- [Performance and memory](#performance-and-memory)
- [Build speed](#build-speed)
- [Desktop integration](#desktop-integration)
- [Live reload](#live-reload)
- [Accessibility (screen readers)](#accessibility-screen-readers)
- [Dragging data out](#dragging-data-out)
- [Ship your app](#ship-your-app)
- [Web view](#web-view)

## From an empty project to a reading list

Start a new binary crate and add `mara`:

```text
cargo new reading-list
cd reading-list
```

In `Cargo.toml`, depend on `mara` and, if you want headless tests, add `mara-testing` as a dev-dependency. Mara is not on crates.io yet, so point at the repository (or at a local checkout with `path`):

```toml
[dependencies]
mara = { git = "https://github.com/Fayberr/mara" }

[dev-dependencies]
mara-testing = { git = "https://github.com/Fayberr/mara" }
```

The finished reading list app supports adding books, filtering by status and search text, inline editing (with Save, Cancel, and Escape), deleting, switching between light and dark themes, and saving to a JSON-like text file with hand-written serialization and parsing (no extra dependencies).

Key ideas in the app:

- `Store` groups `Copy` signal handles so row views and buttons share state without `Rc<RefCell<...>>`.
- `format_books` and `parse_books` read and write one JSON object per line with string escaping and no `unwrap()`.
- `cx.effect` saves whenever `books` changes.
- `each(visible, |b| b.id, ...)` keeps mounted rows alive across edits and filters.
- `book_row` returns `impl IntoElement` because `card()` returns `Card`, not `Element`.
- `themed(theme, ...)` provides the theme signal and paints the window background and base text styles.

Full app (`crates/mara/examples/guide_reading_list.rs`):

```rust
//! Reading list app from docs/GUIDE.md.
//!
//! Run with: `cargo run -p mara --example guide_reading_list`

use mara::prelude::*;
use mara::reactive::untrack;
use mara::types::Key;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    pub id: u64,
    pub title: String,
    pub author: String,
    pub done: bool,
}

pub fn default_books() -> Vec<Book> {
    vec![
        Book {
            id: 1,
            title: "The Rust Programming Language".into(),
            author: "Klabnik and Nichols".into(),
            done: false,
        },
        Book {
            id: 2,
            title: "Crafting Interpreters".into(),
            author: "Robert Nystrom".into(),
            done: true,
        },
        Book {
            id: 3,
            title: "Designing Data-Intensive Applications".into(),
            author: "Martin Kleppmann".into(),
            done: false,
        },
    ]
}

fn escape_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

pub fn format_books(books: &[Book]) -> String {
    let mut out = String::from("[\n");
    for (i, book) in books.iter().enumerate() {
        let comma = if i + 1 < books.len() { "," } else { "" };
        out.push_str(&format!(
            "  {{\"id\":{},\"title\":\"{}\",\"author\":\"{}\",\"done\":{}}}{comma}\n",
            book.id,
            escape_str(&book.title),
            escape_str(&book.author),
            book.done,
        ));
    }
    out.push(']');
    out.push('\n');
    out
}

fn take_quoted(input: &str) -> Option<(String, &str)> {
    let rest = input.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '"' => return Some((out, &rest[idx + 1..])),
            '\\' => {
                let (_, escaped) = chars.next()?;
                match escaped {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

fn parse_book_line(line: &str) -> Option<Book> {
    let rest = line.trim().trim_end_matches(',');
    let rest = rest.strip_prefix('{')?.strip_suffix('}')?.trim();
    let mut id = None;
    let mut title = None;
    let mut author = None;
    let mut done = None;
    let mut cursor = rest;
    while !cursor.is_empty() {
        let (key, after_key) = take_quoted(cursor.trim_start())?;
        let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
        let next = match key.as_str() {
            "id" => {
                let end = after_colon
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(after_colon.len());
                id = after_colon[..end].parse::<u64>().ok();
                &after_colon[end..]
            }
            "title" => {
                let (val, tail) = take_quoted(after_colon)?;
                title = Some(val);
                tail
            }
            "author" => {
                let (val, tail) = take_quoted(after_colon)?;
                author = Some(val);
                tail
            }
            "done" => {
                if let Some(tail) = after_colon.strip_prefix("true") {
                    done = Some(true);
                    tail
                } else {
                    let tail = after_colon.strip_prefix("false")?;
                    done = Some(false);
                    tail
                }
            }
            _ => return None,
        };
        cursor = next.trim_start().strip_prefix(',').unwrap_or(next).trim();
    }
    Some(Book {
        id: id?,
        title: title?,
        author: author?,
        done: done?,
    })
}

pub fn parse_books(text: &str) -> Vec<Book> {
    text.lines().filter_map(parse_book_line).collect()
}

pub fn load_books(path: &Path) -> Vec<Book> {
    match fs::read_to_string(path) {
        Ok(text) => parse_books(&text),
        Err(_) => default_books(),
    }
}

pub fn save_books(path: &Path, books: &[Book]) -> std::io::Result<()> {
    fs::write(path, format_books(books))
}

#[derive(Clone, Copy)]
struct Store {
    books: Signal<Vec<Book>>,
    next_id: Signal<u64>,
    editing: Signal<Option<u64>>,
    status: Signal<String>,
}

impl Store {
    fn add(self, title: Signal<String>, author: Signal<String>) {
        let t = title.get_untracked().trim().to_owned();
        let a = author.get_untracked().trim().to_owned();
        if t.is_empty() {
            self.status.set("Enter a title first.".into());
            return;
        }
        let id = self.next_id.get_untracked();
        self.next_id.set(id + 1);
        self.books.update(|list| {
            list.push(Book {
                id,
                title: t,
                author: a,
                done: false,
            });
        });
        title.set(String::new());
        author.set(String::new());
        self.status.set("Added book.".into());
    }

    fn toggle(self, id: u64) {
        self.books.update(|list| {
            if let Some(book) = list.iter_mut().find(|b| b.id == id) {
                book.done = !book.done;
            }
        });
    }

    fn update_book(self, id: u64, title: String, author: String) {
        let t = title.trim().to_owned();
        let a = author.trim().to_owned();
        if t.is_empty() {
            self.status.set("Title cannot be empty.".into());
            return;
        }
        self.books.update(|list| {
            if let Some(book) = list.iter_mut().find(|b| b.id == id) {
                book.title = t;
                book.author = a;
            }
        });
        self.editing.set(None);
        self.status.set("Saved changes.".into());
    }

    fn remove(self, id: u64) {
        self.books.update(|list| list.retain(|b| b.id != id));
        if self.editing.get_untracked() == Some(id) {
            self.editing.set(None);
        }
        self.status.set("Removed book.".into());
    }
}

fn book_row(cx: Scope, item: Signal<Book>, store: Store) -> impl IntoElement {
    let theme = use_theme();
    let id = item.with_untracked(|b| b.id);
    let is_editing = cx.memo(move || store.editing.get() == Some(id));
    let done = cx.signal(item.with_untracked(|b| b.done));
    // Keep the checkbox signal aligned when the list item updates.
    cx.effect(move || {
        let latest = item.with(|b| b.done);
        untrack(|| {
            if done.get_untracked() != latest {
                done.set(latest);
            }
        });
    });

    card()
        .padding((10.0, 12.0))
        .test_id(format!("book-{id}"))
        .child(show_else(
            is_editing,
            move |edit_cx| {
                let draft_title = edit_cx.signal(item.with_untracked(|b| b.title.clone()));
                let draft_author = edit_cx.signal(item.with_untracked(|b| b.author.clone()));
                let save = move || {
                    store.update_book(
                        id,
                        draft_title.get_untracked(),
                        draft_author.get_untracked(),
                    )
                };
                row()
                    .gap(8.0)
                    .align(Align::Center)
                    .on_key_down(move |e| {
                        if matches!(e.key().map(|k| &k.key), Some(Key::Escape)) {
                            e.prevent_default();
                            e.stop_propagation();
                            store.editing.set(None);
                        }
                    })
                    .child(
                        text_input(draft_title)
                            .placeholder("Title")
                            .test_id("edit-title")
                            .grow(1.0)
                            .autofocus()
                            .on_submit(move |_| save()),
                    )
                    .child(
                        text_input(draft_author)
                            .placeholder("Author")
                            .test_id("edit-author")
                            .width(180.0)
                            .on_submit(move |_| save()),
                    )
                    .child(button("Save").primary().small().on_click(save))
                    .child(
                        button("Cancel")
                            .ghost()
                            .small()
                            .on_click(move || store.editing.set(None)),
                    )
            },
            move |_| {
                row()
                    .gap(10.0)
                    .align(Align::Center)
                    .child(
                        checkbox(done)
                            .aria_label(format!("Mark book {id} done"))
                            .on_change(move |_| store.toggle(id)),
                    )
                    .child(
                        column()
                            .grow(1.0)
                            .min_width(0.0)
                            .gap(2.0)
                            .child(
                                text_rx(move || item.with(|b| b.title.clone()))
                                    .font_weight(weight::SEMIBOLD)
                                    .color_rx(move || {
                                        let finished = item.with(|b| b.done);
                                        theme.with(|t| {
                                            if finished {
                                                t.colors.text_muted
                                            } else {
                                                t.colors.text
                                            }
                                        })
                                    }),
                            )
                            .child(
                                text_rx(move || item.with(|b| b.author.clone()))
                                    .font_size_rx(move || theme.with(|t| t.text.small))
                                    .color_rx(move || theme.with(|t| t.colors.text_muted)),
                            ),
                    )
                    .child(show(
                        move || item.with(|b| b.done),
                        |_| badge("Done").tone(Tone::Success),
                    ))
                    .child(
                        button("Edit")
                            .ghost()
                            .small()
                            .test_id(format!("edit-{id}"))
                            .on_click(move || store.editing.set(Some(id))),
                    )
                    .child(
                        icon_button(icons::TRASH, format!("Delete book {id}"))
                            .test_id(format!("delete-{id}"))
                            .on_click(move || store.remove(id)),
                    )
            },
        ))
}

pub fn app_with_store(cx: Scope, file: Option<PathBuf>) -> Element {
    let initial = match &file {
        Some(path) => load_books(path),
        None => default_books(),
    };
    let next = initial.iter().map(|b| b.id).max().unwrap_or(0) + 1;
    let books = cx.signal(initial);
    let next_id = cx.signal(next);
    let editing = cx.signal(None);
    let status = cx.signal(String::new());
    let store = Store {
        books,
        next_id,
        editing,
        status,
    };

    let dark = cx.signal(false);
    let theme = cx.signal(Theme::light());
    cx.effect(move || {
        let next_theme = if dark.get() {
            Theme::dark()
        } else {
            Theme::light()
        };
        theme.set(next_theme);
    });

    if let Some(path) = file {
        cx.effect(move || {
            let snapshot = books.get();
            if let Err(err) = save_books(&path, &snapshot) {
                untrack(|| status.set(format!("Could not save: {err}")));
            }
        });
    }

    let filter = cx.signal(0usize);
    let query = cx.signal(String::new());
    let new_title = cx.signal(String::new());
    let new_author = cx.signal(String::new());

    let visible = cx.memo(move || {
        let needle = query.get().trim().to_lowercase();
        let mode = filter.get();
        books.with(|list| {
            list.iter()
                .filter(|b| match mode {
                    1 => !b.done,
                    2 => b.done,
                    _ => true,
                })
                .filter(|b| {
                    needle.is_empty()
                        || b.title.to_lowercase().contains(&needle)
                        || b.author.to_lowercase().contains(&needle)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });

    let summary = cx.memo(move || {
        books.with(|list| {
            let done = list.iter().filter(|b| b.done).count();
            format!("{} of {} finished", done, list.len())
        })
    });

    themed(theme, move |_| {
        let t = use_theme();
        column()
            .grow(1.0)
            .padding(24.0)
            .gap(16.0)
            .max_width(760.0)
            .width(pct(100.0))
            .margin_x(auto())
            .child(
                row()
                    .align(Align::Center)
                    .justify(Justify::SpaceBetween)
                    .child(
                        column()
                            .gap(2.0)
                            .child(
                                text("Reading List")
                                    .font_size_rx(move || t.with(|th| th.text.heading))
                                    .font_weight(weight::BOLD),
                            )
                            .child(
                                text_rx(summary)
                                    .font_size_rx(move || t.with(|th| th.text.small))
                                    .color_rx(move || t.with(|th| th.colors.text_muted)),
                            ),
                    )
                    .child(switch(dark).label("Dark mode").test_id("theme-switch")),
            )
            .child(
                card().child(
                    row()
                        .gap(8.0)
                        .align(Align::Center)
                        .child(
                            text_input(new_title)
                                .placeholder("Book title")
                                .test_id("new-title")
                                .grow(1.0)
                                .on_submit(move |_| store.add(new_title, new_author)),
                        )
                        .child(
                            text_input(new_author)
                                .placeholder("Author")
                                .test_id("new-author")
                                .width(180.0)
                                .on_submit(move |_| store.add(new_title, new_author)),
                        )
                        .child(
                            button("Add")
                                .primary()
                                .icon(icons::PLUS)
                                .on_click(move || store.add(new_title, new_author)),
                        ),
                ),
            )
            .child(
                row()
                    .gap(12.0)
                    .align(Align::Center)
                    .child(segmented(filter, ["All", "Reading", "Done"]))
                    .child(
                        text_input(query)
                            .placeholder("Filter by title or author")
                            .test_id("filter-input")
                            .grow(1.0),
                    ),
            )
            .child(
                column()
                    .grow(1.0)
                    .gap(8.0)
                    .overflow_y(Overflow::Scroll)
                    .child(each(
                        visible,
                        |b| b.id,
                        move |rcx, item| book_row(rcx, item, store),
                    )),
            )
            .child(show(
                move || !status.with(String::is_empty),
                move |_| {
                    text_rx(status)
                        .font_size_rx(move || t.with(|th| th.text.small))
                        .color_rx(move || t.with(|th| th.colors.text_muted))
                },
            ))
    })
}

pub fn view(cx: Scope) -> Element {
    app_with_store(cx, None)
}

fn main() -> mara::Result<()> {
    let path = PathBuf::from("reading-list.json");
    App::new()
        .window(
            Window::new("Reading List")
                .size(720.0, 560.0)
                .min_size(520.0, 360.0),
            move |cx| app_with_store(cx, Some(path)),
        )
        .run()
}
```

Run it with:

```text
cargo run -p mara --example guide_reading_list
```

## Signals and ownership

`Signal<T>` and `Memo<T>` are `Copy`, `!Send` handles owned by a `Scope`. Calling `get()` or `with()` inside an effect or memo subscribes; `get_untracked()` and `untrack()` do not. `set()` queues a notification without running effects immediately; effects run at `Runtime::flush()` or when the outermost `batch` ends. Event handlers are already wrapped in `batch` and run with their node's scope as owner.

```rust
//! Signals, memos, effects, batching, cleanup, and ownership.

use mara::prelude::*;
use mara::reactive::{Runtime, batch, untrack};

pub fn view(cx: Scope) -> Element {
    let first = cx.signal(String::from("Ada"));
    let last = cx.signal(String::from("Lovelace"));
    let full = cx.memo(move || format!("{} {}", first.get(), last.get()));
    let runs = cx.signal(0u32);

    cx.effect(move || {
        let _name = full.get();
        untrack(|| {
            runs.update(|n| *n += 1);
        });
    });

    cx.on_cleanup(|| {
        // Runs when this view unmounts.
    });

    column()
        .padding(20.0)
        .gap(10.0)
        .child(text_rx(full).font_size(20.0))
        .child(text_rx(move || format!("Effect runs: {}", runs.get())))
        .child(button("Rename").primary().on_click(move || {
            batch(|| {
                first.set("Grace".into());
                last.set("Hopper".into());
            });
        }))
}

pub fn run_headless() {
    let mut app = mara_testing::TestApp::new(view);
    assert!(app.find("Ada Lovelace").is_some());
    assert!(app.find("Effect runs: 1").is_some());
    app.click("Rename");
    Runtime::flush();
    assert!(app.find("Grace Hopper").is_some());
    assert!(app.find("Effect runs: 2").is_some());
    app.advance(500);
    app.assert_idle();
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Signals").size(400.0, 220.0), view)
        .run()
}
```

**Common mistake:** calling `cx.signal(...)` with a parent scope inside a `show` or `each` callback leaks the signal until the parent unmounts. Always use the branch or row `Scope` parameter passed to the closure.

## Layout

Layout runs through Taffy. Containers are `row()`, `column()`, `stack()`, and `grid()`. Plain `f32` lengths are logical pixels; `pct(50.0)`, `auto()`, and `fr(1.0)` express percentages, automatic sizing, and grid fractions. `absolute()` places a child relative to its direct parent.

```rust
//! Flex, grid, stack, sizing units, and scrolling.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(text("Workspace").bold())
                .child(spacer())
                .child(badge("v0.1")),
        )
        .child(
            grid()
                .grid_columns([pct(25.0), fr(1.0), fr(1.0)])
                .gap(8.0)
                .child(
                    column()
                        .padding(12.0)
                        .radius(8.0)
                        .bg(Color::hex(0xe2e8f0))
                        .child("Sidebar"),
                )
                .child(
                    column()
                        .grid_column(grid_span(2))
                        .padding(12.0)
                        .radius(8.0)
                        .bg(Color::hex(0xdbeafe))
                        .child("Main area spanning two columns"),
                ),
        )
        .child(
            stack()
                .height(64.0)
                .radius(8.0)
                .bg(Color::hex(0xf1f5f9))
                .center()
                .child(text("Centered in stack"))
                .child(
                    text("Corner")
                        .absolute()
                        .top(6.0)
                        .right(8.0)
                        .font_size(11.0),
                ),
        )
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .padding(8.0)
                .gap(4.0)
                .bg(Color::hex(0xf8fafc))
                .children((1..=20).map(|i| format!("Row {i}"))),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Layout").size(520.0, 420.0), view)
        .run()
}
```

**Common mistake:** forgetting `.min_height(0.0)` (or `.min_width(0.0)` in a row) on a growing scroll container. Without it, flex minimum sizing prevents the box from shrinking to trigger scrolling.

### Calculated sizes and sizes by content

`width`, `height` and their `min_` and `max_` bounds take more than a plain length:

```rust
//! Calculated sizes, sizes by content, and views that depend on their room.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let bar = |label: &'static str| {
        row()
            .padding((6.0, 10.0))
            .radius(6.0)
            .bg(Color::hex(0xdbeafe))
            .child(text(label).text_wrap(false))
    };
    column()
        .full()
        .padding(16.0)
        .gap(8.0)
        // All of the parent but 48 px.
        .child(bar("100 percent minus 48").width(pct(100.0) - 48.0))
        // Half of the parent, but never under 220 px or over 320 px.
        .child(bar("Between 220 and 320").width(pct(50.0).clamp(220.0, 320.0)))
        // As wide as the text, though a column stretches its children.
        .child(bar("Fits its text").width(fit_content()))
        // 40 px, unless the text needs more.
        .child(bar("Never cut off").width(40.0).min_width(max_content()))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Sizes").size(520.0, 200.0), view)
        .run()
}
```

- **Sums:** `pct(100.0) - 48.0`, `pct(50.0) + 20.0`. Only pixels and percent add up. Percent means the parent, so a height with percent in it needs a parent whose height is not decided by its content.
- **Ranges:** `.clamp(min, max)`, `.at_least(min)` and `.at_most(max)`, on lengths and sums. The bounds can be sums too. Where they cross, the lower one wins.
- **Content:** `min_content()` is as narrow as the longest word or widest box, `max_content()` as wide as the content without wrapping, and `fit_content()` like `max_content()` as far as there is room. For heights all three are the height of the content.
- With a `transition` on `Prop::Width` or `Prop::Height`, all of these glide, as `auto()` does.
- Plain pixels and percent cost what they always did. An element with a range or a size by content keeps a second style, and a size by content is measured, which takes one more pass of layout when the content changes.

### Content that depends on its container

`by_width` is a column that tells its content how wide it got, so that the same card can stand in a sidebar and across a page:

```rust
//! Content that depends on the room its container has.

use mara::prelude::*;

fn card(title: &'static str) -> Element {
    by_width(move |width| {
        let wide = move || width.get() >= 260.0;
        row()
            .gap_rx(move || if wide() { 16.0 } else { 6.0 })
            .align(Align::Center)
            .child(row().size(32.0).radius(8.0).bg(Color::hex(0x2563eb)))
            .child(text(title).grow(1.0))
            // Only where there is room for it.
            .child(show(wide, |_| text("Updated today").text_wrap(false)))
    })
    .padding(12.0)
    .radius(10.0)
    .bg(Color::hex(0xf1f5f9))
}

pub fn view(_cx: Scope) -> Element {
    row()
        .full()
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .child(card("Plenty of room").grow(1.0))
        .child(card("Little room").width(180.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Containers").size(560.0, 120.0), view)
        .run()
}
```

- **The rule:** the content may depend on the size of its container, and the container never gets that size from its content. So a `by_width` needs its width from outside: a parent that stretches it, `width` or `grow`. Without one it is zero wide.
- The height of a `by_width` is that of its content, as usual. `by_size` tells both sides, and then the height has to come from outside too.
- What is told is the room inside the padding and border, in logical pixels. The closure runs once. Read the value in `_rx` setters, `show` or `dynamic`, and state inside is kept while the size changes.
- Everything settles before a frame is painted, also with containers inside containers. Nobody sees the old arrangement at the new size.
- A program that sets the width of a container from what the container told is stopped after a few turns, and `Ui::diagnostics` says so.

### Right to left

Say which way something reads with `direction`, and rows, grids, wrapped lines, text and scrolling start on that side, in it and in everything inside. Setters that say `start` or `end` follow the direction, and those that say `left` or `right` always mean that side.

```rust
//! One view that reads from the left and from the right.

use mara::prelude::*;

/// A message with a bar and more room where its text starts.
fn message(sender: &'static str, words: &'static str) -> Element {
    row()
        .padding(10.0)
        .padding_start(14.0)
        .gap(10.0)
        .bg(Color::hex(0xf1f5f9))
        .border_start(4.0, Color::hex(0x2563eb))
        .radius_end(8.0)
        .child(
            row()
                .size(32.0)
                .shrink(0.0)
                .rounded_full()
                .bg(Color::hex(0xcbd5e1)),
        )
        .child(
            column()
                .grow(1.0)
                .child(text(sender).bold())
                // Its own way, whatever the language of the program.
                .child(text(words).direction(Direction::ByText)),
        )
        // An arrow has no start or end, so it is turned around by hand.
        .child(
            svg_path("M6 4l4 4-4 4")
                .stroke(1.5, Color::hex(0x475569))
                .size(16.0)
                .align_self(Align::Center)
                .in_rtl(|s| s.scale_xy(-1.0, 1.0)),
        )
}

pub fn view(cx: Scope) -> Element {
    let hebrew = cx.signal(true);
    column()
        .direction_rx(move || match hebrew.get() {
            true => Direction::RightToLeft,
            false => Direction::LeftToRight,
        })
        .full()
        .padding(16.0)
        .gap(10.0)
        .child(message("דנה", "נתראה מחר בשמונה?"))
        .child(message("Sam", "Yes, at the station."))
        .child(switch(hebrew).label("עברית"))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Both ways").size(420.0, 220.0), view)
        .run()
}
```

- **For a whole window:** `Window::direction`, `set_direction` for a program that changes its language while it runs, or `direction` on the outermost element. Menus, dialogs and tooltips take the direction of what they open from.
- `Direction::ByText` takes the direction of the first letter inside that has one: right to left for Hebrew and Arabic. Digits and signs have none, and without any letter the direction of the parent stays. Where nothing sets a direction at all, boxes go from left to right and every text goes its own way.
- **One line for both directions:** `padding_start`, `margin_start`, `border_start`, `radius_start`, `sticky_start` and `start` (the distance from that edge), each with its `_end`. Overlays have `Placement::Before` and `After` beside `Left` and `Right`, and `BottomStart` is below, lined up where reading starts.
- `in_rtl(|s| ..)` is a style for right to left only, for arrows and for movements to the side.
- Vertical scrollbars stand on the left. A `ScrollHandle` counts from where the content starts, so `offset().x` is 0 at the right edge and grows to the left.
- In a handler, `e.is_rtl()` tells which way the element goes. The left arrow key is still the left arrow key.

The themed controls inherit the direction of their area. Text field prefixes and suffixes follow reading order, and arrow keys move the caret visually, including in mixed text. Horizontal sliders start at the right in a right-to-left area. Left and Right follow the visible positions in sliders, tabs, menus, trees, tables, splits and calendars. Menus open submenus toward the reading end when space allows. Tables begin with the first column on the right, and calendars put the first weekday there. The color picker's hue and alpha tracks follow reading order. Its saturation and brightness area keeps saturation increasing to the right and brightness increasing upwards.

For custom parts, use start and end for spacing and placement, and `in_rtl` for sideways arrows. `translate_inline` moves toward the reading end, including in an exit animation. With `Overlay::at(point)`, set `direction_from(node_ref)` when the overlay should read like an element at that point.

### Named places and masonry

- `grid_areas(["head head", "side main"])` names the places of a grid, one text for each row and one word for each column; a dot leaves a place empty. A child goes to its place with `.grid_area("main")`, whatever its position in the code. With `grid_areas_rx` the same children take other places when a window gets narrow, and keep their state.
- `grid().masonry(true).grid_columns(3)` lets every item keep its own height: each one goes to the column that ends highest so far. `Tracks::auto_fill` makes as many columns as fit, `grid_column(grid_span(2))` covers two of them, and `grid_dense(true)` goes back to holes above such an item. With `grid_rows` alone it fills rows to the side.
- Focus and screen readers follow the order of the code in both, so keep that a sensible one.

### Tables sized by their content

`cell_table()` holds rows of cells, and each column is as wide as its widest cell needs. Every child of a `cell_row()` or `header_row()` is a cell, whatever element it is.

```rust
//! A table whose columns are as wide as their content.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let line = Color::hex(0xcbd5e1);
    let cell = |content: &'static str| text(content).padding((6.0, 12.0));
    let amount = |content| cell(content).text_align(TextAlign::End).tabular_nums(true);
    let entry = |what, place, price| {
        cell_row()
            .child(cell(what))
            .child(cell(place))
            .child(amount(price))
    };
    let table = cell_table()
        .shrink(0.0)
        .cell_lines(1.0, line)
        .align(Align::Center)
        // The first two take what their content needs, the first not more than
        // 180. The last one gets the rest. Without this line all share it.
        .grid_columns([track_up_to(180.0), auto().into(), fr(1.0).into()])
        .child(
            header_row()
                .sticky_top(0.0)
                .bg(Color::hex(0xe2e8f0))
                .bold()
                .child(cell("What"))
                .child(cell("Where"))
                .child(amount("Price")),
        )
        .child(
            cell_row()
                .child(cell("Train to the coast and back"))
                // Stands beside the next row as well.
                .child(cell("Station").grid_row(grid_span(2)))
                .child(amount("48.00")),
        )
        .child(cell_row().child(cell("Seat")).child(amount("5.50")))
        .child(entry("Lunch", "Harbour", "17.20"))
        .child(entry("Museum", "Old town", "12.00"))
        .child(
            cell_row()
                .bg(Color::hex(0xf1f5f9))
                .child(cell("Together").grid_column(grid_span(2)))
                .child(amount("82.70")),
        );
    column().full().padding(16.0).child(
        column()
            .max_height(200.0)
            .overflow_y(Overflow::Scroll)
            .child(table),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Travel costs").size(420.0, 260.0), view)
        .run()
}
```

- **Which table:** `cell_table` is for text and forms of up to some hundred rows, because every cell exists. For large data use the [`table`](#tables) control: it keeps only the rows in view, and sorts, selects and resizes.
- **Widths:** auto columns share the room that is left, and texts wrap when there is too little. `grid_columns` fixes a column (`80.0`), gives it a share (`fr(1.0)`) or limits it: `track_up_to(180.0)` follows the content up to there, `track_between(80.0, 200.0)` stays between the two. Columns without an entry follow their content. In a `column()` a table is stretched to the full width; with `.align_self(Align::Start)` it is only as wide as it needs. A `width` or `height` on a cell is the least its column or row gets.
- **Several columns or rows:** `.grid_column(grid_span(2))` and `.grid_row(grid_span(2))` on the cell. Later cells move aside. A child of the table that is no row takes a line across all columns.
- **Lines:** `cell_lines` draws one line between two cells, never two. A border of a cell's own replaces it, and where two borders meet the wider one is drawn. If the table has a border itself, that is the outer line. The lines belong to the cells, so they need a table without `gap`.
- **Backgrounds and alignment:** a cell fills its place, so its background does too. `align` on the table, or `align_self` on a cell, moves what is in it up or down; `text_align` moves text to the side. The background of a row lies behind its cells; a row's own padding, border and gap have no effect.
- `sticky_top(0.0)` holds a row, with the line below it, while something around the table scrolls. `sticky_start(0.0)` holds a cell the same way; give both a background.
- From right to left the first column is on the right, as in the rest of a layout. Screen readers get a table with rows, cells, column headers and their positions.

### Scrolling that rests on items

`scroll_snap` has a scroll container come to rest on the elements inside that say `snap_to`, with their start, center or end at that of the view:

```rust
//! Pages that a swipe, a key or a button turns one at a time.

use mara::prelude::*;

const PAGES: [(&str, u32); 4] = [
    ("Morning", 0x2563eb),
    ("Noon", 0x0f766e),
    ("Evening", 0xb45309),
    ("Night", 0x6d28d9),
];

pub fn view(cx: Scope) -> Element {
    let scroll = cx.scroll_handle();
    // Any distance goes at least one page on.
    let turn = move |by: f32| scroll.scroll_by(Point::new(by, 0.0));
    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .grow(1.0)
                .overflow_x(Overflow::Scroll)
                .scroll_snap(Snap::Always)
                .scroll_handle(scroll)
                .children(PAGES.map(|(name, color)| {
                    row()
                        .width(pct(100.0))
                        .shrink(0.0)
                        .center()
                        .bg(Color::hex(color))
                        .color(Color::WHITE)
                        .snap_to(SnapAlign::Start)
                        .child(text(name).font_size(24.0))
                })),
        )
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .child(button("Back").on_click(move || turn(-1.0)))
                .child(button("Next").on_click(move || turn(1.0))),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Pages").size(360.0, 240.0), view)
        .run()
}
```

- `Snap::Always` always rests on an item. `Snap::Near` does so only where one is within a third of the view, and leaves the places between alone.
- A wheel notch, an arrow or page key, a click beside the scrollbar's thumb and a `ScrollHandle` go to an item directly. A touchpad, a finger and a dragged thumb move freely, and the content settles once they let go. A flick ends on an item.
- `scroll_by` always gets on by at least one item. `scroll_to` goes to the one nearest to the offset.
- Items are aligned inside the padding of the container. One that is larger than the view can be read to its end before the next step leaves it.
- When sizes change, the container stays on its item. With less motion switched on it is there at once.
- In a `virtual_list`, put `snap_to` on the element every row returns. All rows count as aligned like it, also those that are not on screen.
- An element belongs to its nearest scrolling ancestor, not to the ones around that.

**Common mistake:** `Snap::Always` with content that no item covers, such as a long text under the last item. Nothing rests there, so nobody can read it. Make it an item too, or use `Snap::Near`.

### Scrollbars with their own look

Scrollbars lie over the content and show while it scrolls or the pointer is at the edge. `scrollbar_style` changes how they look and when they show, and `scrollbar_gutter(true)` gives them room of their own beside the content:

```rust
//! A list whose scrollbar has its own look and its own room.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let bar = ScrollbarStyle::new()
        .thickness(6.0)
        .hover_thickness(8.0)
        .inset(3.0)
        .color(Color::hex(0x94a3b8))
        .hover_color(Color::hex(0x475569))
        .track(Color::hex(0xf1f5f9))
        .always(true);
    column().full().padding(16.0).child(
        column()
            .grow(1.0)
            .min_height(0.0)
            .border(1.0, Color::hex(0xcbd5e1))
            .radius(10.0)
            .overflow_y(Overflow::Scroll)
            .scrollbar_style(bar)
            // Rows end where the scrollbar begins.
            .scrollbar_gutter(true)
            .children((1..=40).map(|n| {
                row()
                    .shrink(0.0)
                    .padding((6.0, 12.0))
                    .justify(Justify::SpaceBetween)
                    .child(format!("Measurement {n}"))
                    .child(format!("{} ms", 10 + n * 7 % 23))
            })),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Scrollbar").size(320.0, 260.0), view)
        .run()
}
```

- Everything in a `ScrollbarStyle` is optional: `thickness`, `hover_thickness`, `inset` (the distance from the edge), `radius`, `min_length`, `color`, `hover_color`, `track` and `always`. Without a color the thumb takes the text color, mostly clear.
- The room is as wide as the thicker thumb with its `inset` on both sides. It is there even when nothing has to scroll, so the content does not move once it does.
- Where a container scrolls both ways, both bars get room, and they do not meet in the corner.
- `scrollbar(false)` draws none and keeps no room. For a thumb with a picture or text in it, use that and draw your own from `ScrollHandle::info`.

### Scrolling inside scrolling

An inner scrolled area that is at its end hands the wheel, the finger and the keys on to the next one around it. `contain_scroll(true)` on the inner one keeps them there, as in a side panel over a map or a long menu over a page. It holds for the directions the element scrolls in, so a list that scrolls up and down still lets a sideways swipe turn the page around it. It also holds while the list is short and has nothing to scroll. A `ScrollHandle` and moving the focus still scroll everything that is needed to show an element.

`bounce(true)` on a scrolled area lets a finger, a touchpad and momentum pull its content past the end, from where it springs back. It is off by default, and nothing is pulled when the system asks for less motion. Wheel notches, keys and handles stop at the end, and the offset a `ScrollHandle` reports stays in its range.

### Sticky elements

`sticky_top(px)`, `sticky_bottom(px)`, `sticky_left(px)` and `sticky_right(px)` do what `position: sticky` does in a browser, each with an `_rx` twin. Layout places the element as usual. While its nearest scrolling ancestor scrolls it past that edge of the view, it is held at least that many logical pixels inside it, but it never leaves the content box of its own parent: the end of the parent pushes it out. Clicks, hover, focus, the accessibility tree, `scroll_into_view` and `bounds_into` all see it where it is held.

```rust
//! Sticky section headers and a pinned first column, as `position: sticky`.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let mut list = column()
        .height(280.0)
        .overflow(Overflow::Scroll)
        .border(1.0, Color::hex(0x94a3b8))
        .radius(10.0)
        .bg(Color::WHITE)
        // Keeps the header's z_index inside, below the scrollbar.
        .z_index(0)
        .text_wrap(false);
    for team in ["Design", "Platform", "Support"] {
        // Each header stays inside its section: the next one pushes it out.
        let mut section = column().shrink(0.0).child(
            row()
                .width(560.0)
                .shrink(0.0)
                .padding((6.0, 12.0))
                .sticky_top(0.0)
                // Above the pinned cells that scroll up beneath it.
                .z_index(1)
                .bg(Color::hex(0x1e293b))
                .color(Color::WHITE)
                .child(text(team).bold()),
        );
        for n in 1..=8 {
            section = section.child(
                row()
                    .width(560.0)
                    .shrink(0.0)
                    .border_bottom(1.0, Color::hex(0xe2e8f0))
                    .child(
                        // Stays at the left while the row scrolls sideways.
                        text(format!("Person {n}"))
                            .width(110.0)
                            .shrink(0.0)
                            .padding((6.0, 12.0))
                            .sticky_left(0.0)
                            .bg(Color::hex(0xf1f5f9)),
                    )
                    .child(text(format!("works on {team}, desk {}", n * 7)).padding((6.0, 12.0)))
                    .child(text("reachable on weekdays from nine").padding((6.0, 12.0))),
            );
        }
        list = list.child(section);
    }
    column().padding(16.0).child(list)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Sticky").size(420.0, 312.0), view)
        .run()
}
```

- The parent decides how far an element can be held. A header in a `column()` of its section leaves with the section; a header that is itself a child of the scrolling element stays through all of its content.
- `scroll_into_view` and keyboard focus scroll far enough that what is held at the edges does not cover the element.
- A held element is painted above its siblings, in tree order, as in a browser. Give a header that other sticky elements pass beneath a `z_index`, as above and as the corner of a table.
- The distance counts from inside the scrolling element's border. Its padding is scrolled past like content; Chromium takes it off the view, so add it to the inset to match.
- An element with `overflow` other than visible on either axis is the one its sticky descendants stick to, as in CSS: a box that only scrolls sideways takes them away from an outer list that scrolls down. Without such an ancestor nothing happens.
- A sticky element inside a row of a `virtual_list` stays within that row. The row itself is not held.
- A value that is not finite turns an edge off, so `sticky_top_rx` can switch it with `f32::NAN`.
- As with any element raised by `z_index`, a sticky one with a `z_index` also lies over the scrollbar, unless the scrolling element is a stacking context of its own (`z_index(0)` on it).

## Styling and state styles

Every element and widget implements `Styled` and `Interactive`. Static setters (`bg`) and reactive setters (`bg_rx`) are separate. Later calls override earlier ones. State styles (`hover`, `active`, `focus`, `focus_visible`, `disabled_style`) take a closure transforming `StateStyle`.

```rust
//! Gradients, squircle radii, shadows, state styles, and glass.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let locked = cx.signal(false);
    let backdrop = linear_gradient(135.0, [Color::hex(0x0ea5e9), Color::hex(0x8b5cf6)]).oklch();

    stack().full().center().bg(backdrop).child(
        column()
            .width(280.0)
            .padding(20.0)
            .gap(12.0)
            .radius(18.0)
            .smoothing(0.8)
            .bg(Color::rgba8(255, 255, 255, 190))
            .backdrop_blur(12.0)
            .glass(Glass {
                refraction: 6.0,
                thickness: 14.0,
                dispersion: 1.5,
                rim_light: 0.5,
                noise: 0.02,
            })
            .border(1.0, Color::rgba8(255, 255, 255, 200))
            .shadow(Shadow::new(0.0, 10.0, 28.0, Color::rgba8(15, 23, 42, 65)))
            .child(text("Styled Card").bold().font_size(18.0))
            .child(
                row()
                    .padding((10.0, 16.0))
                    .center()
                    .radius(10.0)
                    .role(Role::Button)
                    .focusable(true)
                    .cursor(CursorIcon::Pointer)
                    .disabled_rx(locked)
                    .bg(Color::hex(0x1d4ed8))
                    .color(Color::WHITE)
                    .hover(|s| s.bg(Color::hex(0x1e40af)))
                    .active(|s| s.scale(0.97))
                    .focus_visible(|s| s.border(2.0, Color::hex(0xfacc15)))
                    .disabled_style(|s| s.opacity(0.45))
                    .on_click(move || locked.set(true))
                    .child("Lock action"),
            ),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Styling").size(480.0, 320.0), view)
        .run()
}
```

Border widths are whole device pixels, as in a browser: rounded down, and at least one when above zero. A 1 px border stays one pixel thick at a scale of 1.75, and layout uses that same width, so a child always touches its parent's border.

**Common mistake:** passing a signal to `.bg(sig)` instead of `.bg_rx(sig)`. Mara has no blanket conversion from signals to static setter types. Also, `border(w, c)` takes two arguments, while `border_rx` takes a tuple `(f32, Color)`.

### Gradients

`linear_gradient`, `radial_gradient`, and `conic_gradient` work everywhere a `Background` is accepted (backgrounds, `border_fill`, `Outline`, `text_fill`, `text_stroke`, `mask`, `canvas` fills, and `span(...).fill(...)`). Stops can be evenly spaced colors, `(share, Color)` pairs (0 to 1), or `(Length, Color)` pairs mixing logical pixels (`px(...)`) and percentages (`pct(...)`).

- **Radial shape and size:** `.circle()` or `.ellipse()`, `.at(x, y)` in logical pixels or `pct(...)`, `.extent(RadialExtent::{ClosestSide, FarthestSide, ClosestCorner, FarthestCorner})`, `.circle_radius(r)`, or `.radii(rx, ry)`.
- **Focus:** `.focus(x, y)` lets a radial gradient start at another point than its center, like the light on a ball. `.focus_circle(x, y, radius)` lets it start from a circle. If neither circle lies within the other, the colors fill the cone that touches both and the rest stays see-through.
- **Conic center:** `.at(x, y)` moves the center; the start angle stays in CSS degrees (0 points up).
- **Repeat and reflect:** `.repeat()` and `.reflect()` work on linear, radial, and conic gradients. Hard edges on repeating gradients are smoothed analytically at any scale.
- **Color paths and midpoints:** `.oklch()`, `.oklab()`, `.linear_srgb()`, `.hsl()`, `.hue(HueArc::{Shorter, Longer, Increasing, Decreasing})`, and `.midpoint(after_stop, at)`. Like CSS color hints, `at` is a `Length` (`pct(25.0)` or `px(40.0)`) measured from the start of the gradient line, not relative to the two stops around it. Midpoints, hue directions, and non-native color spaces are expanded into ordinary stops when the ramp is built.

### Backgrounds, borders and outlines

`.bg(...)` takes a color, a gradient, a picture, or a list of `BgLayer`s with the first one on top. A `BgLayer` fills the box until it gets a size: `.size(w, h)` in logical pixels, `pct(...)` or a sum such as `pct(100.0) - 8.0`, where `auto()` keeps the proportions of a picture, or `.cover()`, `.contain()` and `.natural()`. `.place(x, y)` says where the tile lies; percent counts the room beside it, so `pct(100.0)` is at the far edge, and it starts in the middle. `.repeat(...)` goes on beside it: `Repeat::Tile` cuts tiles off at the edge, `Space` spreads whole tiles, `Round` resizes them until they fit. `.area(BoxArea::{Border, Padding, Content})` says which part of the box is filled. Tiles with `Space` are drawn one by one, so prefer large ones there.

- **Border:** `border_fill(...)` paints all four sides as one with a gradient or picture and follows round corners. `border_style(...)` also knows `Double`, `Groove`, `Ridge`, `Inset` and `Outset`. `border_dash_offset(n)` moves dashes and dots clockwise by `n` of them, so a script from 0 to 1 loops without a jump; with it they run around the box as one line.
- **Outline:** `outline_with((width, color))` or an `Outline` with `.offset(px)`, `.style(...)` and any paint. It takes no room, lies over the content of the box, and moves with `Prop::Outline`.
- **Oval corners:** `radius_xy((across, down))` in pixels or percent, and `ellipse()`. Clicks, clipping, shadows, borders and glass follow.
- **Frame:** `frame(Frame::new(picture, cut))` cuts a picture into nine parts, whose corners keep their size. It is as wide as the border, or without one as in the picture or as `.width(...)` says. `.repeat(...)` repeats the edges instead of stretching them and `.hollow()` leaves the middle out.

```rust
//! Boxes: layered backgrounds, a gradient border, moving dashes, an ellipse and a frame.

use mara::prelude::*;

/// Dotted paper with a border that runs from blue to violet.
fn paper() -> Element {
    let dot = Color::hex(0x94a3b8);
    let dots = radial_gradient([(px(1.0), dot), (px(1.8), dot.with_alpha(0.0))]);
    let blend = [Color::hex(0x38bdf8), Color::hex(0xa855f7)];
    row()
        .width(130.0)
        .height(90.0)
        .center()
        .radius(16.0)
        .border_width(3.0)
        .border_fill(linear_gradient(135.0, blend))
        // The first one is on top.
        .bg([
            BgLayer::new(dots)
                .size(14.0, 14.0)
                .repeat(Repeat::Round)
                .area(BoxArea::Padding),
            BgLayer::new(Color::hex(0xf8fafc)),
        ])
        .child("Paper")
}

/// The dashes move while the pointer is over it.
fn drop_zone(cx: Scope) -> Element {
    let clock = cx.playback();
    clock.pause();
    let way = Keyframes::new(ms(700), [(0.0, 0.0), (1.0, 1.0)])
        .forever()
        .play_on(clock);
    row()
        .width(130.0)
        .height(90.0)
        .center()
        .radius(16.0)
        .border(4.0, Color::hex(0x2563eb))
        .border_style(BorderStyle::Dashed)
        .border_dash_offset_rx(way)
        .on_pointer_enter(move |_| clock.resume())
        .on_pointer_leave(move |_| clock.pause())
        .child("Drop here")
}

/// Only the ellipse can be clicked, and the line around it takes no room.
fn ellipse(cx: Scope) -> Element {
    let clicks = cx.signal(0);
    let ring = |distance| Outline::new(2.0, Color::hex(0xf59e0b)).offset(distance);
    row()
        .width(130.0)
        .height(70.0)
        .center()
        .ellipse()
        .bg(Color::hex(0xfde68a))
        .transition(Transition::new([Prop::Outline], ms(120), Ease::OUT))
        .hover(move |s| s.outline_with(ring(3.0)))
        .on_click(move || clicks.update(|n| *n += 1))
        .child(text_rx(move || format!("{} clicks", clicks.get())))
}

/// The corners of the picture keep their size, however long the text is.
fn bubble(words: &'static str) -> Element {
    // Nine by nine pixels, drawn here instead of loaded: two tones and cut corners.
    let pixels: Vec<u32> = (0..81)
        .map(|i| {
            let (x, y) = (i % 9, i / 9);
            let edge = |v: u32| v.min(8 - v);
            match edge(x) + edge(y) {
                0..=2 => 0,
                _ if edge(x) == 0 || edge(y) == 0 || edge(x) + edge(y) == 3 => 0xff16_6534,
                _ => 0xffbb_f7d0,
            }
        })
        .collect();
    let picture = Image::new(ImageId::unique(), (9, 9), 0, pixels);
    row()
        .padding((8.0, 14.0))
        .frame(Frame::new(picture, 4.0).width(8.0).sharp())
        .child(words)
}

pub fn view(cx: Scope) -> Element {
    row()
        .full()
        .wrap(true)
        .center()
        .align_content(Justify::Center)
        .gap(24.0)
        .bg(Color::WHITE)
        .child(paper())
        .child(drop_zone(cx))
        .child(ellipse(cx))
        .child(bubble("Hi!"))
        .child(bubble("Corners stay as they are."))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Boxes").size(520.0, 260.0), view)
        .run()
}
```

### Clipping shapes

Every element accepts `.clip(ClipShape)` (and reactive `.clip_rx(...)`) to cut everything it draws: background, border, children, pictures, video, and text. Ready shapes are `ClipShape::circle(r)`, `ClipShape::ellipse(rx, ry)`, `ClipShape::inset(edges)` (with `.radius(...)` and `.smoothing(...)`), and `ClipShape::polygon(points)`. For free shapes or holes, pass `ClipShape::path(|size| ...)` with `.fill_rule(FillRule::EvenOdd)` or opposite winding. Lengths take logical pixels or `pct(...)`; negative insets and coordinates outside `0..size` cut a little outside the box.

Clicks, hover, and the cursor follow the visible shape including holes, while keyboard focus and accessibility stay unchanged. Adding `Prop::Clip` to a `Transition` interpolates matching shape kinds, units, and point counts; different shapes switch immediately. Axis-aligned rectangles and rounded rectangles given as a path or polygon reuse the fast analytic clip.

```rust
//! Cutting elements to shapes: an animated circle, a frame with a hole, and a tag.

use mara::prelude::*;

pub fn shapes_demo(cx: Scope) -> Element {
    let open = cx.signal(false);
    let badge = stack()
        .size(96.0)
        .bg(Color::hex(0x2563eb))
        .cursor(CursorIcon::Pointer)
        .transition(Transition::new([Prop::Clip], ms(200), Ease::OUT))
        .clip_rx(move || ClipShape::circle(pct(if open.get() { 50.0 } else { 35.0 })))
        .on_click(move || open.update(|v| *v = !*v))
        .child(
            row()
                .absolute()
                .left(-6.0)
                .top(36.0)
                .width(108.0)
                .height(24.0)
                .bg(Color::hex(0xf59e0b)),
        );

    let frame = row().size(96.0).bg(Color::hex(0x0f172a)).clip(
        ClipShape::path(|s| {
            let mut p = Path::rect(Rect::new(0.0, 0.0, s.width, s.height));
            p.move_to(Point::new(20.0, 20.0))
                .line_to(Point::new(s.width - 20.0, 20.0))
                .line_to(Point::new(s.width - 20.0, s.height - 20.0))
                .line_to(Point::new(20.0, s.height - 20.0))
                .close();
            p
        })
        .fill_rule(FillRule::EvenOdd),
    );

    let tag = row()
        .size(96.0)
        .bg(Color::hex(0x16a34a))
        .clip(ClipShape::polygon([
            (pct(0.0), pct(0.0)),
            (pct(80.0), pct(0.0)),
            (pct(100.0), pct(50.0)),
            (pct(80.0), pct(100.0)),
            (pct(0.0), pct(100.0)),
        ]));

    row().gap(16.0).child(badge).child(frame).child(tag)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Shapes").size(360.0, 140.0), shapes_demo)
        .run()
}
```

## Theme

`Theme` is a plain struct of colors, radii, spacing, type scale, control heights, motion timings, and font list. Widgets read it from context via `use_theme()`. Put `themed(theme, ...)` at the root (or call `provide_theme(Theme::light())` once) so switching the signal restyles every widget in place.

```rust
//! Customizing themes and switching between light and dark in place.

use mara::prelude::*;

fn brand_theme(dark: bool) -> Theme {
    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    theme.colors.accent = Color::hex(0x0f766e);
    theme.colors.accent_hover = Color::hex(0x115e59);
    theme.colors.accent_active = Color::hex(0x134e4a);
    theme.radius.md = 10.0;
    theme
}

pub fn view(cx: Scope) -> Element {
    let dark = cx.signal(false);
    let theme = cx.signal(brand_theme(false));
    cx.effect(move || {
        theme.set(brand_theme(dark.get()));
    });

    themed(theme, move |_| {
        let t = use_theme();
        column().padding(24.0).gap(12.0).child(
            card()
                .child(text("Theme tokens").font_weight(weight::SEMIBOLD))
                .child(
                    text("Switching updates colors and radii in place.")
                        .color_rx(move || t.with(|th| th.colors.text_muted)),
                )
                .child(
                    row()
                        .gap(12.0)
                        .align(Align::Center)
                        .child(button("Primary action").primary())
                        .child(switch(dark).label("Dark mode")),
                ),
        )
    })
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Theme").size(460.0, 260.0), view)
        .run()
}
```

**Common mistake:** calling `use_theme()` outside `themed(...)` (or before `provide_theme(...)`). That reads a fallback light theme that never updates when you switch your own theme signal.

## Controls and their parts

A control owns how it behaves (keyboard, pointer, focus, selection, accessibility and state). What you see is made of parts, and each part has a `<part>_view` method that takes a function from the part's state to any element. The control attaches its behaviour to exactly the element you return. The themed look is only the default view, so you replace one part or all of them without rewriting behaviour.

Some controls are small and have no parts of their own, but save work:

- `list_item(title)`: a clickable row for a list. `.icon(icons::..)` or `.leading(element)` in front, `.detail(text)` as a quieter second line, `.trailing(element)` at the end, `.selected(signal)` highlights it.
- `sidebar_item(icon, title)`: the same, tighter, for a sidebar.
- `empty_state(icon, title)`: what stands where a list has nothing yet. `.description(text)`, and `.action(button)` for the way out.
- `kbd("Ctrl+K")`: the keys of a shortcut as small caps.
- `.tooltip(tooltip_with_keys("Search", "Ctrl+K"))`: a tooltip that names the shortcut too. `tooltip("Search")` is the one without.
- `confirm(open, title)`: a question with two buttons. `.description(text)`, `.confirm_label("Delete")` (else "OK"), `.cancel_label("Keep")` (else "Cancel"), `.destructive()` for a red button. `.on_confirm(..)` and `.on_cancel(..)` run when a button is pressed. Escape closes it without running either, and a press outside does nothing.

### Select parts

`select` has `button_view`, `option_view`, `popup_view` and `empty_view`. Set styles for the button after `button_view`, give every row the same height with `option_height`, and widen the popup with `popup_width`.

```rust
use mara::prelude::*;
use mara::widgets::select;

pub fn view(cx: Scope) -> Element {
    let source = cx.signal(0);
    let theme = use_theme();
    let text_color = move || theme.with(|t| t.colors.text);
    select(source, ["Local", "Remote"])
        // The button: any element. It gets no look, so show where the focus is.
        .button_view(move |button| {
            row()
                .padding(8.0)
                .gap(8.0)
                .radius(6.0)
                .color_rx(text_color)
                .focus_visible(move |s| {
                    s.shadow_rx(move || theme.with(|t| t.focus_ring(t.colors.focus_ring)))
                })
                .child("Source:")
                .child(text_rx(move || button.label().unwrap_or_default()))
        })
        .aria_label("Source")
        .width(180.0)
        // One row: its state says whether it is chosen or highlighted.
        .option_view(|option| {
            let label = option.label.clone();
            row().align(Align::Center).padding_x(8.0).child(
                text(label).font_weight_rx(move || if option.highlighted() { 700 } else { 400 }),
            )
        })
        // The popup: place the element that holds the rows anywhere inside.
        .popup_view(move |options| {
            column()
                .padding(4.0)
                .bg_rx(move || theme.with(|t| t.colors.raised))
                .color_rx(text_color)
                .child(options)
        })
        .into_element()
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Own parts").size(320.0, 280.0), view)
        .run()
}
```

### Split areas

`split_row` puts panes side by side, `split_column` on top of each other. A pane takes a fixed number of pixels (`size`) or a share of the rest (`share`), has a `min`, a `max` and, with `collapsible`, can be closed. Dividers are dragged, or focused and moved with the arrow keys (Shift or Page Up and Down for larger steps, Home and End for the limits). Enter closes and opens a collapsible pane, Escape takes back a drag and a double click restores the declared sizes. The split fills the element around it; give that a height.

The example's own divider is one `row` as its view. A divider of a `split_column` is the same with the padding above and below; `divider.axis()` says which it is.

```rust
use mara::prelude::*;
use mara::widgets::{PaneSize, pane, split_column, split_row};

pub fn view(cx: Scope) -> Element {
    let theme = use_theme();
    // One entry per pane: read it to save the layout, set it to restore one.
    let sizes = cx.signal(vec![PaneSize::Px(140.0), PaneSize::Share(1.0)]);
    let hidden = cx.signal(false);

    let files = column().padding(8.0).child("Files");
    let editor = column()
        .padding(8.0)
        .gap(8.0)
        .child(button("Toggle files").on_click(move || hidden.update(|h| *h = !*h)));
    let terminal = column().padding(8.0).child("Terminal");
    // Splits nest: any element can be a pane, another split too.
    let work = split_column()
        .pane(pane(editor).share(2.0).min(60.0))
        .pane(pane(terminal).min(40.0));

    split_row()
        .sizes(sizes)
        .pane(
            pane(files)
                .size(140.0)
                .min(100.0)
                .max(260.0)
                .collapsible(hidden)
                .label("files"),
        )
        .pane(pane(work).min(200.0))
        // Optional: your own divider. It is as wide as the area that takes
        // the pointer, and `inset` leaves exactly the line in the middle.
        .divider_view(move |divider| {
            let inset = divider.inset();
            let line = column().grow(1.0).bg_rx(move || {
                let used = divider.dragging() || divider.keyboard_focused();
                theme.with(|t| {
                    if used {
                        t.colors.accent
                    } else {
                        t.colors.border
                    }
                })
            });
            row().padding_x(inset).child(line)
        })
        .into_element()
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Split areas").size(480.0, 300.0), view)
        .run()
}
```

### Number fields

`number_field(signal)` shows and edits an `f64`, with `range`, `step`, `precision`, `unit`, a `prefix` and `scrub` to drag the value by it. The value changes only when an entry is finished: by Enter, by leaving the field or by a step, so a half-typed number is never used. Text that is no number gives the old value back, a number outside the range becomes the limit and Escape takes back what was typed. Comma and point are both read as the decimal mark; `decimal_mark` picks the one that is written, and there are no thousands separators. Up and Down step, ten steps with Shift or Page Up and Down, and so does the wheel while the field has the focus.

The parts are `frame_view`, `button_view` and `unit_view`; `steppers` puts the buttons after the value, on both sides or nowhere. An own frame is a row that gets the focus, the keys and the text.

```rust
use mara::prelude::*;
use mara::widgets::{Steppers, number_field};

pub fn view(cx: Scope) -> Element {
    let theme = use_theme();
    let width = cx.signal(240.0);
    let opacity = cx.signal(1.0);
    let weight = cx.signal(2.5);
    column()
        .gap(12.0)
        .padding(16.0)
        .align(Align::Start)
        .child(
            number_field(width)
                .range(0.0, 2000.0)
                .unit("px")
                .prefix(text("W"))
                .scrub()
                .width(200.0)
                .aria_label("Width"),
        )
        .child(
            number_field(opacity)
                .range(0.0, 1.0)
                .step(0.05)
                .steppers(Steppers::Sides)
                .width(200.0)
                .aria_label("Opacity"),
        )
        // Your own box, buttons and unit. The behaviour stays.
        .child(
            number_field(weight)
                .min(0.0)
                .step(0.5)
                .decimal_mark(',')
                .unit("kg")
                .button_view(|button| {
                    text(if button.increases() { "more" } else { "less" })
                        .padding_x(6.0)
                        .disabled_style(|s| s.opacity(0.4))
                })
                .unit_view(|unit| text(unit).bold())
                .frame_view(move |state| {
                    row()
                        .align(Align::Center)
                        .gap(6.0)
                        .padding(6.0)
                        .color_rx(move || theme.with(|t| t.colors.text))
                        .border_rx(move || {
                            theme.with(|t| {
                                let edge = if state.invalid() {
                                    t.colors.danger
                                } else if state.focused() {
                                    t.colors.accent
                                } else {
                                    t.colors.border_strong
                                };
                                (1.0, edge)
                            })
                        })
                })
                .width(220.0)
                .aria_label("Weight"),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Number fields").size(320.0, 220.0), view)
        .run()
}
```

### Dates and times

`calendar(signal)` shows a month and chooses one day into an `Option<Date>`. The keys follow the ARIA date grid. Use arrows to move by day or week, Home and End to move to the ends of the week, Page Up and Down to move by month, and Shift with Page Up and Down to move by year. Enter or Space chooses. Use `min`, `max` and `blocked` to limit available days, `first_weekday` and `names` to change labels and week order, and `shown` to share the cursor date. `Date` represents the proleptic Gregorian calendar from year 1 to 9999. Set `today` to mark a date yourself. By default, the calendar marks the current UTC date.

`date_range(signal)` chooses an `Option<DateRange>`. Click or press Enter on one end, then move the pointer or use the calendar keys to preview the band. Choose the second end to commit, or press Escape to cancel the preview. The ends can be chosen in either order. Blocked days can be inside the band. An unavailable endpoint is shown in the preview and cannot be chosen. Set `min_days` and `max_days` to limit the length, counting both ends. `calendar_range` is another name for the range calendar. Both calendars have `day_view`, `weekday_view`, `title_view`, `nav_view` and `header_view`.

`date_field(signal)` accepts dates in the configured `order`. The button or Alt+Down opens a calendar. Enter or leaving the text commits a valid value. Incomplete or invalid text stays visible, and Escape restores the previous value. The field has `frame_view`, `button_view`, `popup_view` and `calendar_view`.

`time_field(signal)` edits an `Option<Time>`, a time of day with whole-second precision. It reads `930`, `9:30`, `9.30` and `9 pm`. Set `format(TimeFormat::Hour12)` for AM and PM, and `seconds(true)` to show seconds. Up and Down step the part at the caret and wrap at midnight. The wheel does the same while the field has focus. Enter or leaving the text commits a valid time or clears an empty field. Escape restores the previous value. Set `min` and `max` for inclusive limits. The button or Alt+Down opens a list spaced by `step` seconds from the minimum, with the current time or the nearest option in view. The default step is 30 minutes. Subminute steps or limits enable seconds. Use `frame_view`, `button_view`, `popup_view` and `option_view` to replace the look.

```rust
use mara::prelude::*;
use mara::widgets::{
    Date, DateOrder, Time, TimeFormat, Weekday, date_field, date_range, time_field,
};

pub fn view(cx: Scope) -> Element {
    let today = Date::new(2026, 12, 15).unwrap_or_else(Date::today_utc);
    let due = cx.signal(today.checked_add_days(9));
    let stay = cx.signal(None);
    let arrival = cx.signal(Time::new(16, 30, 0));
    column()
        .gap(12.0)
        .padding(16.0)
        .align(Align::Start)
        .child(
            date_field(due)
                .order(DateOrder::YearMonthDay)
                .today(today)
                .min(today)
                .blocked(|day| day.weekday() == Weekday::Sunday)
                .width(200.0)
                .aria_label("Due"),
        )
        .child(
            time_field(arrival)
                .format(TimeFormat::Hour12)
                .step(15 * 60)
                .width(200.0)
                .aria_label("Arrival time"),
        )
        .child(
            date_range(stay)
                .today(today)
                .first_weekday(Weekday::Sunday)
                .min_days(2)
                .max_days(14),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Dates and times").size(320.0, 420.0), view)
        .run()
}
```

### Color picker

`color_picker(signal)` edits a `Color`: an area for saturation and brightness, sliders for hue and alpha, a hex field, red, green, blue and alpha fields and the app's `swatches`. The value is written only when the user changes something, so what the app sets is what it reads, and gray or black does not lose the hue while the picker is open. In the area and on the sliders the arrows step by one percent or degree, ten with Shift or Page Up and Down, and Home and End go to the ends; the swatches are one Tab stop. `.alpha(false)` leaves alpha alone. The parts are `track_view` (the area and both sliders), `thumb_view`, `swatch_view` and `preview_view`; `names` gives a screen reader its words.

```rust
use mara::prelude::*;
use mara::widgets::color_picker;

pub fn view(cx: Scope) -> Element {
    let theme = use_theme();
    let accent = cx.signal(Color::hex(0x3465d9));
    column()
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .color_rx(move || theme.with(|t| t.colors.text))
        .child(
            color_picker(accent)
                .swatches([
                    Color::hex(0x3465d9),
                    Color::hex(0xc93737),
                    Color::hex(0x1a7c44),
                ])
                .pipette("Pick from the screen", mara::pick_screen_color),
        )
        .child(row().width(254.0).height(8.0).bg_rx(accent))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Color picker").size(290.0, 440.0), view)
        .run()
}
```

`.pipette(name, pick)` adds a button that takes a color from elsewhere; `pick` returns a future with an optional color. `mara::pick_screen_color()` is such a future for the whole screen, other programs included, and also works without a picker: `cx.spawn(async move { if let Some(color) = mara::pick_screen_color().await { brush.set(color) } })`. Escape cancels it, which gives `None`.

- **Linux:** the desktop's own picker, asked for through the desktop portal. Where the desktop has none, the answer is `None` at once.
- **Windows:** the screen stands still under a crosshair with a magnifier. A click takes the color, the arrow keys go by single pixels and Enter takes it, and a right click or another window coming to the front cancels.

### Tables

`table(rows, key)` shows a `ListSignal` of any length: only the rows in view exist. For some rows of text or a form, [`cell_table`](#tables-sized-by-their-content) is simpler and sizes its columns by all of its cells. Each `table_column(title, view)` returns any element for a row's item. A column takes a share of the room, a fixed `width`, or with `content` what the header and the cells seen so far need. Columns are resized at the right edge of their header and moved by dragging it, sorting asks your `on_sort`, `frozen` keeps the first columns in place while the others scroll sideways, and `order`, `widths`, `sorting` and `selection` are signals you can read and set.

On the header, Left and Right go from column to column, Enter sorts, Shift with the arrows resizes and Ctrl with them moves the column. On the rows, the arrows, Page Up, Page Down, Home and End move, Enter activates and Space toggles. With `SelectMode::Multiple`, Shift extends the selection, Ctrl moves without selecting and Ctrl+A takes all.

The parts are the cells, `row_view`, `header_view`, `header_bar_view`, `grip_view` and `empty_view`. With frozen columns a row is drawn in two parts, and `row.frozen()` says which one a view is for. The themed table has a border and rounded corners like the other controls; scrolling still only moves the rows and paints the new strip. A screen reader hears a table with rows, cells and column headers, their positions and the sort direction.

```rust
use mara::prelude::*;
use mara::widgets::{SelectMode, SortDirection, table, table_column};
use std::collections::HashSet;

#[derive(Clone, PartialEq)]
struct Track {
    id: u32,
    title: String,
    seconds: u32,
}

pub fn view(cx: Scope) -> Element {
    // Only the rows in view exist, so a long list costs what a short one does.
    let tracks = cx.list_signal(
        (0..100_000)
            .map(|id| Track {
                id,
                title: format!("Track {id}"),
                seconds: 60 + id * 7 % 240,
            })
            .collect::<Vec<_>>(),
    );
    let selected = cx.signal(HashSet::new());
    let list = table(tracks, |track| track.id)
        .column(table_column("Title", |_, track: Signal<Track>| {
            text_rx(move || track.with(|t| t.title.clone()))
        }))
        .column(
            table_column("Length", |_, track: Signal<Track>| {
                text_rx(move || track.with(|t| format!("{}:{:02}", t.seconds / 60, t.seconds % 60)))
            })
            .width(90.0)
            .justify(Justify::End)
            .sortable(true),
        )
        .select_mode(SelectMode::Multiple)
        .selection(selected)
        // The table shows the arrow. The order of the rows is yours.
        .on_sort(move |_, direction| {
            tracks.update(|rows| {
                rows.sort_by_key(|t| t.seconds);
                if direction == SortDirection::Descending {
                    rows.reverse();
                }
            })
        })
        .height(240.0);

    column()
        .padding(12.0)
        .gap(8.0)
        .child(list)
        .child(text_rx(move || {
            format!("{} selected", selected.with(HashSet::len))
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Table").size(420.0, 320.0), view)
        .run()
}
```

### Trees

`tree(data, name)` shows the nodes of a `TreeData`: items with a key, each a root or the child of another. Only the rows in view exist. `item_view` draws anything per row; `name` is what a screen reader says and what typing jumps to. `add`, `extend` (for many at once), `remove`, `update`, `move_to`, `open`, `close` and `reveal` change the data. A node added with `add_later` shows a waiting row when it is first opened, and `on_load` answers with `load`.

Selection and keys are those of the table. In addition Left closes a node or goes to its parent, Right opens it or goes to its first child, and typing jumps to a name. With `on_move`, rows can be dragged before, into or after another; `can_drop` says where they may go. A dragged row cannot go into itself, the list scrolls at its edges, a closed node opens when the pointer rests on it and Escape takes the drag back. `guides` draws a line down each level. The parts are the item, `row_view`, `toggle_view`, `guide_view`, `waiting_view` and `empty_view`. A screen reader hears a tree with each item's level, its place among its siblings and whether it is open.

```rust
use mara::prelude::*;
use mara::widgets::{tree, tree_data};

#[derive(Clone, PartialEq)]
struct Entry {
    path: String,
    folder: bool,
}

impl Entry {
    fn name(&self) -> String {
        self.path.rsplit('/').next().unwrap_or_default().to_string()
    }
}

fn entry(path: &str, folder: bool) -> Entry {
    Entry {
        path: path.to_string(),
        folder,
    }
}

pub fn view(cx: Scope) -> Element {
    // The nodes are told apart by a key, here the path.
    let files = tree_data(cx, |e: &Entry| e.path.clone());
    files.add(None, entry("src", true));
    files.add(Some(&"src".to_string()), entry("src/main.rs", false));
    // What is inside is asked for when the folder is first opened.
    files.add_later(None, entry("target", true));

    let list = tree(files, Entry::name)
        .guides(true)
        .on_load(move |path: String| {
            // Answer at once, or later from a task.
            files.load(&path, [entry(&format!("{path}/debug"), true)]);
        })
        // Drag a row onto a folder, or between rows.
        .on_move(move |dragged: String, target: String, place| {
            files.move_to(&dragged, &target, place);
        })
        .height(240.0);

    column().padding(12.0).child(list)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Tree").size(320.0, 280.0), view)
        .run()
}
```

### Menu bars

`menu_bar()` is a row of menus, each made of the same `menu_items()` as a dropdown menu. A click opens one; while one is open, the pointer and the Left and Right arrows go to its neighbours. Alt pressed on its own, or F10, only puts the keyboard on the first title; the same again, or Escape, gives it back to where it was. On a title Left and Right walk the titles and Down, Enter or Space open the menu. An Alt tap does not count if anything happened while it was down (the window lost the keyboard, a mouse button or the wheel was used) or with Control, which is how Windows reports AltGr. Your own code can ask the same with `e.alt_alone()` in `on_key_up`. A shortcut given to an item works while the focus is inside `content`, or with no focus at all when the bar is the view's outermost element; a text field keeps the keys it uses itself. A bar too narrow for its titles shows one button with all menus in it. The parts are `title_view`, `collapsed_view` and `bar_view`. A screen reader hears a menu bar and which menu is open.

```rust
use mara::prelude::*;
use mara::widgets::{menu_bar, menu_item, menu_items};

pub fn view(cx: Scope) -> Element {
    let text = cx.signal(String::new());
    let saved = cx.signal(0);
    let zoom = cx.signal(false);

    menu_bar()
        .menu(
            "File",
            menu_items()
                .item(
                    menu_item("Save")
                        // Shown beside the item, and it works.
                        .shortcut("Ctrl+S")
                        .on_select(move || saved.update(|n| *n += 1)),
                )
                .separator()
                .item(menu_item("Clear").on_select(move || text.set(String::new()))),
        )
        .menu(
            "View",
            menu_items().item(
                menu_item("Large text")
                    .checked(zoom)
                    .on_select(move || zoom.update(|z| *z = !*z)),
            ),
        )
        .content(
            column()
                .padding(12.0)
                .gap(8.0)
                .child(text_area(text).rows(4, 8))
                .child(text_rx(move || format!("Saved {} times", saved.get()))),
        )
        .into_element()
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Menu bar").size(360.0, 240.0), view)
        .run()
}
```

### Sections

`section(title, content)` is a header that opens and closes what is under it. Use `open` with your own signal, or `grouped` with a shared `Signal<Option<usize>>` so that opening one closes the others. Content is built when the section opens and taken down once it has closed, so keep what has to last in signals outside it. The height moves along the theme's timing and is there at once when the system asks for reduced motion. `header_view` replaces the header; a screen reader hears a button that says whether it is open.

```rust
use mara::prelude::*;
use mara::widgets::section;

pub fn view(cx: Scope) -> Element {
    // Sections that share this signal close one another.
    let shown = cx.signal(Some(0));
    let gift = cx.signal(false);
    let note = cx.signal(String::new());

    column()
        .padding(12.0)
        .child(section("Delivery", |_| text("Two to three days").padding(8.0)).grouped(shown, 0))
        .child(
            section("Note", move |_| {
                column().padding(8.0).child(text_input(note))
            })
            .grouped(shown, 1),
        )
        // On its own: open or closed whatever the others do.
        .child(section("Gift", |_| text("Wrapped in paper").padding(8.0)).open(gift))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Sections").size(320.0, 320.0), view)
        .run()
}
```

## Your own look

Every visible part of the controls can be your own element, and none of the behaviour has to be written again. A `<part>_view` method takes a function from the part's state to an element; the control gives that element its focus, keys, clicks and accessibility. Read the state inside `_rx` bindings and the look follows it: `checked()`, `selected()`, `hovered()`, `focused()` (the keyboard is there and should show), `disabled()`, and what belongs to the control, such as a slider's `share()` and `dragging()`.

A part of your own gets no look at all, so show where the keyboard is. How it moves is your element's `transition`, `enter` and `exit`. A part that the control puts things into (a switch's track, a toast, a tab under an indicator, a field's box) has to be a container. Panels that float are outside the themed part of the window, so set their text color and font.

| Control | Parts |
|---|---|
| `slider` | `track_view` `fill_view` `thumb_view` `mark_view` `bubble_view`, also `marks` and `vertical` |
| `checkbox`, `radio_group` | `box_view` `row_view` |
| `switch` | `track_view` `thumb_view` `row_view` |
| `tabs`, `segmented` | `tab_view` `indicator_view` `bar_view`, tabs also `panel_view` |
| `toast_layer` | `toast_view` `action_view` `close_view` `place_view` |
| `tooltip_view`, `dialog`, `confirm`, `popover` | the closure, `popup_view` |
| `select`, `combobox` | `option_view` `popup_view` `empty_view`, and `button_view`; a combobox also `frame_view` |
| `menu`, `context_menu`, `menu_bar` | `row_view` `popup_view` `separator_view` `heading_view` |
| `date_field` | `frame_view` `button_view` `popup_view` `calendar_view` |
| `time_field` | `frame_view` `button_view` `popup_view` `option_view` |
| `calendar`, `date_range` | `day_view` `weekday_view` `header_view` `title_view` `nav_view` |
| `color_picker` | `track_view` `thumb_view` `swatch_view` `preview_view` `field_view` |
| `button` | `prefix` `suffix`, or `custom_button` for the whole look |

`range_slider(from, to)` uses two ordered signals with independently focusable handles and fills the track between them. It shares the slider's orientation, steps and replaceable parts. Set `.min_distance(gap)` to keep space between the values, and use `.on_change(|from, to| ...)` to read both after a change. On either kind of slider, `.labeled_marks([(value, label), ...])` places text below the marks or to their left when upright. Leave space around the track for the labels.

A slider, a switch, tabs and a toast in one look:

```rust
use mara::prelude::*;
use mara::widgets::{Toasts, slider, switch, tabs, toast, toast_layer};

const INK: u32 = 0x22242b;
const LIME: u32 = 0xa9e34b;

pub fn view(cx: Scope) -> Element {
    let volume = cx.signal(0.4);
    let quiet = cx.signal(false);
    let page = cx.signal(0);
    let toasts = Toasts::new(cx);

    // A thin line, a square thumb that grows while you slide.
    let level = slider(volume)
        .track_view(|_| column().height(2.0).bg(Color::hex(0x868e96)))
        .fill_view(|_| column().height(4.0).bg(Color::hex(LIME)))
        .thumb_view(|state| {
            let side = move || if state.dragging() { 18.0 } else { 12.0 };
            column()
                .width_rx(side)
                .height_rx(side)
                .bg(Color::hex(LIME))
                .border_rx(move || {
                    let ring = if state.focused() { INK } else { LIME };
                    (2.0, Color::hex(ring))
                })
        })
        .width(240.0);

    // A square switch.
    let silent = switch(quiet)
        .label("Quiet")
        .track_view(|state| {
            row()
                .width(36.0)
                .height(20.0)
                .shrink(0.0)
                .bg_rx(move || Color::hex(if state.checked() { LIME } else { 0x868e96 }))
                .focus_visible(|s| s.border(2.0, Color::hex(INK)))
        })
        .thumb_view(|state| {
            column()
                .absolute()
                .top(2.0)
                .size(16.0)
                .left_rx(move || if state.checked() { 18.0 } else { 2.0 })
                .bg(Color::hex(INK))
        });

    // Capitals over a bar that glides to the open tab.
    let pages = tabs(page)
        .tab("Sound", move |_| {
            column()
                .gap(12.0)
                .child(text_rx(move || {
                    format!("Volume {:.0}%", volume.get() * 100.0)
                }))
                .child(button("Save").on_click(move || {
                    toasts.show(toast("Saved"));
                }))
        })
        .tab("About", |_| text("Version 1"))
        .tab_view(|tab| {
            let name = tab.title().to_uppercase();
            row()
                .padding((6.0, 12.0))
                .font_size(12.0)
                .focus_visible(|s| s.bg(Color::hex(LIME).with_alpha(0.3)))
                .child(text(name))
        })
        .indicator_view(|_| {
            column()
                .border_bottom(3.0, Color::hex(LIME))
                .transition(Transition::new(
                    [Prop::Inset, Prop::Width],
                    ms(160),
                    Ease::OUT,
                ))
        });

    // Messages as a dark strip in the middle of the bottom edge.
    let messages = toast_layer(toasts)
        .toast_view(|message, action, close| {
            row()
                .align(Align::Center)
                .gap(12.0)
                .padding((6.0, 14.0))
                .bg(Color::hex(INK))
                .color(Color::WHITE)
                .enter(|s| s.opacity(0.0).translate(0.0, -8.0))
                .exit(|s| s.opacity(0.0))
                .child(text(message.title()).grow(1.0))
                .child(action)
                .child(close)
        })
        .close_view(|_| text("OK").color(Color::hex(LIME)))
        .place_view(|stack| {
            column()
                .full()
                .padding(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(stack.width(240.0))
        });

    column()
        .padding(16.0)
        .gap(14.0)
        .align(Align::Start)
        .child(level)
        .child(silent)
        .child(pages)
        .child(messages)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Your own look").size(320.0, 320.0), view)
        .run()
}
```

## Lists

Use `.children(...)` for static iterators, `each(items, key, view)` for dynamic lists, and `virtual_list(items, estimated_height, key, view)` for large scrolling lists. Both `each` and `virtual_list` match items by key and hand each row its own `Scope` and `Signal<T>`. On a `virtual_list`, use `.reset_on(source)` to reset row heights and scroll position when switching datasets (such as chat channels), and `ScrollHandle::jump_to`, `jump_to_start`, and `jump_to_end` when you want an instant jump instead of a glide.

Use `cx.list_signal(items)` when a long list changes a few rows at a time. Both list views can use its changes directly. For example, an app that already knows the index of the selected message can edit it in place:

```rust
//! A long list that is told what changed, so one new or edited row costs one row.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let messages = cx.list_signal(
        (0..20_000)
            .map(|id| (id, format!("Message {id}")))
            .collect(),
    );
    let chat = virtual_list(
        messages,
        24.0,
        |message| message.0,
        |_, message| text_rx(move || message.with(|m| m.1.clone())),
    );
    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(button("Add").small().on_click(move || {
                    let id = messages.len();
                    messages.push((id, format!("Message {id}")));
                }))
                .child(button("Edit first").small().on_click(move || {
                    messages.update_at(0, |m| m.1.push('!'));
                })),
        )
        .child(chat.grow(1.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("List changes").size(420.0, 480.0), view)
        .run()
}
```

Use a stable key such as a message ID in the view. For inserts and removes, use `insert` and `remove`. To put an item at a new final index, use `move_item`. Use `update` or `set` for wholesale edits such as sorting the list.

```rust
//! Keyed dynamic lists with `each` and large lists with `virtual_list`.

use mara::prelude::*;

#[derive(Clone, PartialEq)]
struct Task {
    id: u32,
    title: String,
    done: bool,
}

fn task_row(_cx: Scope, item: Signal<Task>, tasks: Signal<Vec<Task>>) -> Element {
    let id = item.with_untracked(|t| t.id);
    row()
        .padding((6.0, 10.0))
        .gap(8.0)
        .align(Align::Center)
        .radius(6.0)
        .bg(Color::hex(0xf8fafc))
        .child(text_rx(move || {
            item.with(|t| if t.done { "[x]" } else { "[ ]" })
        }))
        .child(text_rx(move || item.with(|t| t.title.clone())).grow(1.0))
        .child(button("Toggle").small().on_click(move || {
            tasks.update(|list| {
                if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                    t.done = !t.done;
                }
            });
        }))
}

pub fn view(cx: Scope) -> Element {
    let tasks = cx.signal(vec![
        Task {
            id: 1,
            title: "Write docs".into(),
            done: false,
        },
        Task {
            id: 2,
            title: "Run checks".into(),
            done: true,
        },
    ]);
    let big_items = cx.signal(
        (0..10_000)
            .map(|i| format!("Item #{i}"))
            .collect::<Vec<_>>(),
    );
    let scroll = cx.scroll_handle();

    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(text("Small keyed list (each)").bold())
        .child(column().gap(6.0).child(each(
            tasks,
            |t| t.id,
            move |rcx, item| task_row(rcx, item, tasks),
        )))
        .child(divider())
        .child(
            row()
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(text("Large list (virtual_list)").bold())
                .child(
                    button("Jump to #500")
                        .small()
                        .on_click(move || scroll.scroll_to_index(500)),
                ),
        )
        .child(
            virtual_list(
                big_items,
                32.0,
                |name| name.clone(),
                |_, name| {
                    row()
                        .height(32.0)
                        .padding_x(10.0)
                        .align(Align::Center)
                        .child(text_rx(name))
                },
            )
            .grow(1.0)
            .min_height(0.0)
            .scroll_handle(scroll),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Lists").size(500.0, 440.0), view)
        .run()
}
```

A virtual list also says what can be seen and goes to a row wherever you want it:

- `.on_rows_in_view(|rows: RowsInView<K>| ...)` is called with the keys of the first and last row on
  screen, and where the first one starts, whenever that changes. `K` is what the list's `key`
  returns. Use it to mark exactly what was seen, or to stop work for what is off screen.
- `scroll.scroll_to_index_aligned(index, RowAlign::Center)` shows a row at the start, middle or end
  of the view and keeps it there while the rows around it are measured.
- To show a list as it was, keep the `RowsInView` it last reported and later call
  `scroll_to_index_aligned(index_of(rows.first), RowAlign::At(rows.first_top))`. Keys and `At` work
  when pixel offsets would not, because rows are measured only once they are on screen.

### Reordering by dragging

`Reorder::new(cx, order)` lets people drag rows into another order, where `order` names every row's
key from top to bottom. Wrap each row with `reorder.item(cx, key, row, preview)` and the list with
`reorder.area(list)`; the area draws a small preview at the pointer, a line where the row would land
and scrolls the list at its edges. A finger holds a row, then drags (letting go without moving opens
the row's context menu); the keyboard uses Ctrl+Shift+Space, the arrows, Enter and Escape, and
Ctrl+Alt+Up and Down to move a row by one place. The widget never changes your data:
`on_move(|Move { key, before }|)` says what was asked, and `can_drag` and `accepts(moved, before)`
say what may be picked up and where it may land. Build the preview from values that outlive the row,
since a long drag can scroll the row itself out of the list.

**Common mistake:** using `dynamic(...)` to render a list, or omitting a bounded height (`height(...)` or `grow(1.0)` with `min_height(0.0)`) on `virtual_list`. `dynamic` throws away every row's nodes and state on every update, and an unbounded `virtual_list` tries to measure every row.

## Text and rich text

Use `text(...)` for static strings, `text_rx(...)` for reactive values implementing `Display`, `rich_text([...])` for mixed styles, inline elements (`inline(...)`), and clickable links (`span(...).link(id)` plus `.on_link(...)`), and `rich_text_rx(...)` when the spans themselves react to signals. Use `.color_rx(...)` on a `TextRun` so theme switches update colors in place without rebuilding the paragraph. Add `.selectable()` to text or a container (and `.unselectable()` on buttons or avatars inside it) for cross-element selection and `Ctrl+C` copy.

```rust
//! Static text, reactive text, rich text spans, inline elements, and links.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let clicked = cx.signal(String::from("none"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(headline())
        .child(notes())
        .child(readings())
        .child(emphasis())
        .child(curved_label())
        .child(story())
        .child(text("Quiet tide").width(120.0).text_fit(TextFit::new(12.0, 32.0)))
        .child(
            text("Long paragraph truncated cleanly after two lines so the layout stays compact even on narrow windows.")
                .max_lines(2)
                .ellipsis(true)
                .line_height(1.4),
        )
        .child(
            rich_text([
                span("Read the ").color(Color::hex(0x475569)),
                span("release notes").bold().link(1).underline(),
                span(" "),
                inline(badge("new").tone(Tone::Accent)),
                span(" or ").color(Color::hex(0x475569)),
                span("changelog").italic().link(2).color(Color::hex(0x2563eb)),
                span("."),
            ])
            .on_link(move |id| {
                let label = if id == 1 { "release notes" } else { "changelog" };
                clicked.set(label.into());
            }),
        )
        .child(text_rx(move || format!("Last link: {}", clicked.get())))
}

/// Text filled with a gradient, outlined and shadowed.
fn headline() -> Element {
    let gold = linear_gradient(90.0, [Color::hex(0xfacc15), Color::hex(0xf97316)]);
    let blue = linear_gradient(90.0, [Color::hex(0x2563eb), Color::hex(0x7c3aed)]);
    column()
        .font_size(32.0)
        .font_weight(800)
        .child(rich_text([span("Read at "), span("night").fill(blue)]))
        .child(
            text("Outlined")
                .text_fill(gold)
                .text_stroke(TextStroke::new(3.0, Color::hex(0x1e293b)).behind())
                .text_shadow(Shadow::new(0.0, 3.0, 6.0, Color::rgba8(0, 0, 0, 90))),
        )
}

/// A wavy underline in its own color, a raised footnote mark and small capitals.
fn notes() -> Element {
    column()
        .child(rich_text([
            span("Search ").overline(),
            span("agian")
                .underline_with(
                    TextDecoration::new(DecorationStyle::Wavy)
                        .color(Color::hex(0x9c1760))
                        .thickness(1.5)
                        .offset(3.0),
                )
                .link(3),
            span("2").text_baseline(TextBaseline::Superscript),
        ]))
        .child(text("Small Capitals").small_caps(true))
}

/// A reading above two Japanese letters and a note below a letter.
fn readings() -> Element {
    rich_text([
        span("東京").ruby("とうきょう"),
        span(" in example "),
        span("A").ruby(Ruby::new("appendix").under()),
    ])
    .selectable()
}

/// Emphasis follows each visible grapheme, including joined letters.
fn emphasis() -> Element {
    text("Watch the tide").text_emphasis(TextEmphasis::new(EmphasisMark::Sesame).under())
}

/// A label centered on a curve.
fn curved_label() -> Element {
    let mut path = Path::new();
    path.move_to(Point::new(12.0, 60.0))
        .quad_to(Point::new(96.0, 12.0), Point::new(180.0, 60.0));
    let middle = Route::new(&path).length() * 0.5;
    text_on_path(
        "Harbor lights",
        path,
        PathText::new()
            .size(20.0)
            .start_offset(middle)
            .align(TextAlign::Center),
    )
    .width(192.0)
    .height(70.0)
}

/// A story in two columns with a big first letter, beside a mark as tall as its title.
fn story() -> Element {
    let letter = text("O")
        .font_size(41.0)
        .text_trim(TextTrim::Both)
        .margin_right(6.0);
    let title = text("Low tide").font_size(28.0).text_trim(TextTrim::Both);
    column()
        .gap(16.0)
        .child(
            row()
                .gap(10.0)
                .child(column().width(6.0).bg(Color::hex(0xf97316)))
                .child(title),
        )
        .child(
            rich_text([
                inline(letter).inline_align(InlineAlign::StartSide),
                span(
                    "nce the tide was out, the whole village walked over the wet sand to the old ",
                ),
                span("light\u{AD}house").bold(),
                span(", looked for shells and came back before dark."),
            ])
            .font_size(14.0)
            .line_height(LineHeight::Px(20.0))
            .text_trim(TextTrim::Top)
            .text_columns(TextColumns::min_width(160.0).at_most(2).gap(24.0))
            .selectable(),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Text").size(460.0, 480.0), view)
        .run()
}
```

Letters can be filled, outlined and shadowed. `.text_fill(...)` takes a color, gradient or picture and is inherited like
`color`; it fits the box of each text element, and a `.color(...)` set later or on a descendant wins again. `span(...).fill(...)`
does the same for one part of a paragraph, fitted to that part. `.text_stroke(...)` draws an outline centered on the letter's
edge, over the fill; `TextStroke::behind()` puts it under the fill, so letters keep their weight, and a transparent `color` leaves
only the outline. `.text_shadow(...)` takes one or several `Shadow`s, the first on top; `spread` and `inset` mean nothing for text
and are ignored. Color emoji keep their own colors. All three move with `transition` (`Prop::Color` for fill and outline,
`Prop::Shadow` for shadows), and changing them does not lay the text out again.

### Decorations and typography

Use `.underline()`, `.strikethrough()` or `.overline()` on text or on a span. The `_with` forms take a
`TextDecoration` so each line can have its own pattern, color, thickness and offset. `notes()` in the
example above has a wavy underline, a footnote mark and small capitals.

Patterns are `Solid`, `Double`, `Dotted`, `Dashed` and `Wavy`. Use `DecorationStyle::None` to turn
an inherited line off. Offsets are measured downward from the baseline in logical pixels.
By default a line is a tenth of the text size thick, sits where browsers put it and takes the text
fill. Underlines leave gaps around descenders; use `.skip_ink(false)` for a continuous one. A line set
on the whole text runs straight on past larger, smaller or raised spans.

- `.text_baseline(TextBaseline::Shift(px))` raises text for positive values and lowers it for negative
  values. `Superscript` and `Subscript` also reduce the font size. `Normal` restores the baseline.
- `.font_width(0.875)` requests a condensed face or width axis. `1.0` is normal width. Use
  `.font_variations([(*b"wght", 550.0), (*b"opsz", 24.0)])` for direct axis control and
  `.font_features([(*b"frac", 1), (*b"kern", 0)])` for OpenType features. An explicit `opsz` axis
  takes precedence over `.optical_sizing(true)`. `.small_caps(true)` uses the face's `smcp` feature
  when available and scales uppercase letters otherwise.
- `.word_spacing(px)` adds space between words. `.tab_width(px)` sets the distance between stops.
  `.text_indent(TextIndent::FirstLine(px))` or `TextIndent::Hanging(px)` sets the element's paragraph indent.
- `.text_case(TextCase::Uppercase)`, `Lowercase` and `Capitalize` change the display. Selection, links,
  search highlights, clipboard contents and accessibility use the original text and byte positions.
  `TextCase::Original` restores the source spelling on screen.

The element setters have `_rx` forms. Spans accept the same run styles. Canvas text can use an inherited
style or take a `TextStyle` through `DrawText::style`. Set `TextStyle::options` when constructing it
directly. Text fields and rich editors use these same layout styles.

`font_family` takes a CSS list of names. A font file names its family itself ("Inter Variable", not
"Inter"), so `font_families()` lists what the fonts given with `Window::font` are called. A name no
font has is reported once in `Ui::diagnostics` and on standard error in debug builds, unless the list
has a generic family such as `sans-serif`, which makes it a chain of fallbacks. A font you register
takes the place of an installed family of the same name.

Use `.font_size_adjust(FontSizeAdjust::XHeight)` to match a fallback face to the
primary face's x-height, when both report it. To size a particular face, use
`FontSizeAdjust::Family("Noto Sans Hebrew".into(), 1.2)`.

Use `.emoji_presentation(EmojiPresentation::Text)` or `Color` to choose a
presentation. Explicit presentation selectors in the source keep their meaning.
If a requested text glyph has only color layers, Mara can draw its alpha as a
monochrome silhouette. Use `.font_palette(FontPalette::new(0).with_colors([(7, Color::BLACK)]))`
to select a CPAL palette and replace individual entries.

**Common mistake:** calling `.child(...)` on a `text(...)` element. Text nodes cannot take normal children (it records a diagnostic and drops them); use `rich_text` with `inline(...)` instead.

### Readings over or under text

In a rich paragraph, call `.ruby("とうきょう")` on `span("東京")` to attach one
reading to both letters. `Ruby::new("appendix").under()` places it below the
base. A reading uses half the starting letter's size and takes up room when it
is wider than the base. Both use the text's fonts and color. The base is what
you select and copy. A screen reader gets the base and its reading together.
With `mara_text`, use `RichText::with_ruby` with a byte range of whole graphemes.

Use `.text_emphasis(TextEmphasis::new(EmphasisMark::Dot))` on an element or
`.emphasis(...)` on a span to place a sign over each non-space grapheme. Choose
`Circle`, `Sesame`, or `Custom("…".into())` for another sign, and `.under()` to
put it below. Annotations sit against the content em box and can use existing
line spacing. Emphasis leaves the copied and spoken text as it was.

Use `.hanging_punctuation(HangingPunctuation::Start)`, `End` or `Both` to allow eligible
quotes and brackets into the paragraph margins. `.text_autospace(true)` adds spacing
between adjoining Latin and East Asian graphemes. The source text retains its original bytes.

### Fit a paragraph to its width

Use `.text_fit(TextFit::new(12.0, 32.0))` on a text element with a known width.
This selects the largest size that fits on one line. Add `.lines(2)` to allow a
second line. If the minimum size still overflows, the element keeps that size
and its usual clipping or ellipsis settings apply.

### Text along a path

Use `text_on_path(text, path, options)` for a curve label or
`p.text_on_path(text, &path, &options)` inside a canvas. In `PathText`,
`.start_offset(px)` measures from the start of the path, `.align(...)` places an
edge or the center of the text at that offset, `.side(PathTextSide::Reverse)`
runs along the path from the other end, and `.spacing(px)` adds space between
shaped groups. The first line is drawn as glyphs using the selected fonts.
Its letters are drawing content. The element exposes the first line as its
accessible name. Inside a canvas, use `aria_label` on the canvas itself.

### Lines, columns and what stands beside the text

`story()` in the example above has a big first letter, two columns and a title as tall as the mark beside it.

- `.text_trim(TextTrim::Both)` takes away the space above the capitals of the first line and below the baseline of the
  last one. The element is then exactly as tall as its letters, and "g" reaches out of it. It goes by the numbers of the
  font, and a screen that rounds a letter up can draw it one pixel taller.
- `.text_columns(TextColumns::count(2).gap(24.0))` runs the text through columns of even height.
  `TextColumns::min_width(200.0)` makes as many as fit, and `.fill_height(px)` fills one before the next.
- `inline(element).inline_align(InlineAlign::StartSide)` puts an element at the side where lines start, `EndSide` where
  they end, and the text flows around it. Its margins keep the text away. Without them it touches.
  With the paragraph trimmed at the top, the element starts at the height of the capitals.
- `.line_breaks(LineBreaks::Anywhere)` breaks inside words, `KeepWords` never does, and `span(...).no_break()` keeps a
  part on one line. A soft hyphen (`\u{AD}`) shows only where a line breaks at it, and is not copied.
- `.hyphenator(Hyphenator::new(find_breaks))` lets the app provide discretionary
  breaks. The function receives a displayed word and returns UTF-8 byte offsets
  at grapheme boundaries inside it. Use a new callback when the language or
  patterns change. The breaks use the same layout as soft hyphens and leave the
  source text intact.

- `.text_ending(...)` ends cut text with your own words, a link or a `fade_out(px)`, and `.cut_to_height(true)` cuts
  after the last line that fits the element.

Selecting and copying follow the reading order through all of these. Text fields leave out columns and trimming. In
a text field, `.caret(Caret::new().shape(CaretShape::Block).blink(None))` changes the text cursor.

## Input and focus

Events capture down from the root and bubble back up. Clickable elements are focusable by default; other elements need `.focusable(true)`. Call `e.prevent_default()` in `on_key_down` or `on_wheel` when you handle an event so defaults (like Tab movement, Escape closing overlays, or container scrolling) do not also run. Move focus programmatically with `cx.focus_handle()` and `e.focus(handle)`. While nothing has focus, keys go to the root of the view: to the first element there that listens, looked for through boxes that only wrap one other, as `themed` does. Put shortcuts of the whole window there, as Ctrl+K below.

```rust
//! Keyboard shortcuts, prevent_default, FocusHandle, pointer capture, and paste.

use mara::prelude::*;
use mara::types::Key;

pub fn view(cx: Scope) -> Element {
    let draft = cx.signal(String::new());
    let log = cx.signal(String::from("Press Ctrl+K or click the box"));
    let input_focus = cx.focus_handle();

    column()
        .padding(20.0)
        .gap(12.0)
        .on_key_down(move |e| {
            let Some(k) = e.key() else {
                return;
            };
            if k.modifiers.control && matches!(&k.key, Key::Character(c) if c.as_str() == "k") {
                e.prevent_default();
                e.stop_propagation();
                e.focus(input_focus);
                log.set("Focused input with Ctrl+K".into());
            }
        })
        .child(
            text_input(draft)
                .placeholder("Type here...")
                .focus_handle(input_focus)
                .test_id("input")
                .on_key_down(move |e| {
                    if matches!(e.key().map(|k| &k.key), Some(Key::Escape)) {
                        e.prevent_default();
                        draft.set(String::new());
                        log.set("Cleared on Escape".into());
                    }
                }),
        )
        .child(
            row()
                .height(48.0)
                .padding(12.0)
                .radius(8.0)
                .bg(Color::hex(0xe2e8f0))
                .focusable(true)
                .on_pointer_down(move |e| {
                    e.capture_pointer();
                    let p = e.local_position();
                    log.set(format!("Pointer down at ({:.0}, {:.0})", p.x, p.y));
                })
                .on_wheel(move |e| {
                    e.prevent_default();
                    log.set(format!("Wheel dy={:.0}", e.delta().y));
                })
                .child("Drag or scroll pad"),
        )
        .child(text_rx(log))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Input").size(460.0, 260.0), view)
        .run()
}
```

When a focused element is built again, by `dynamic` or a rebuilt list row, the keyboard goes to the new one with the same `.focus_key(..)`, or else the same `test_id`, inside what stayed. So give such a button a key that is unique there: `dynamic(move |_| button(label()).focus_key("like"))`. Without a key, or with two elements sharing it, focus is not guessed.

Code with no event to hand, such as a menu action, a timer or a task, uses `mara::ui::focus(handle)` and `mara::ui::copy_to_clipboard(text)`. `mara::ui::set_zoom(1.25)` scales the whole window, text included. In a list that should be one Tab stop, give every row `.focusable(true)` and only one of them `.tab_stop(true)` (`.tab_stop_rx(..)`); arrow keys then move with `e.focus(handle)`. A handler of yours runs before a widget's own, so `e.prevent_default()` in `on_key_down` stops a text field from editing with that key. A picture on the clipboard comes with `e.request_paste_image()` and `.on_paste_image(..)` (with the `clipboard-image` feature).

**Common mistake:** expecting `on_key_down` to make an element focusable, or forgetting `e.prevent_default()` when intercepting keys like Space, arrows, Tab, or Escape. Also, `WheelDelta` uses positive `y` to scroll toward the top.

### The mouse pointer

`.cursor(CursorIcon::Grab)` picks one of the system's pointers, and children inherit it. `.cursor` also takes a picture of your own:

```rust
//! An own picture as the mouse pointer: a ring that shows the size of a brush.

use mara::prelude::*;
use mara::ui::CursorPicture;

/// A black ring with a white one around it, drawn for a screen with this scale.
fn ring(scale: f32) -> Image {
    let side = (24.0 * scale) as u32;
    let middle = side as f32 / 2.0;
    let pixel = |i: u32| {
        let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let from_middle = (x - middle).hypot(y - middle) / scale;
        // How much of the pixel lies within a line of this radius.
        let line = |radius: f32, width: f32| {
            let outside = (from_middle - radius).abs() - width / 2.0;
            (0.5 - outside * scale).clamp(0.0, 1.0)
        };
        let (black, both) = (line(9.0, 1.5), line(9.75, 3.0));
        let white = ((1.0 - black) * 255.0) as u8;
        [white, white, white, (both * 255.0) as u8]
    };
    let rgba: Vec<u8> = (0..side * side).flat_map(pixel).collect();
    Image::from_straight_rgba8(side, side, &rgba).expect("four bytes for each pixel")
}

pub fn view(_: Scope) -> Element {
    // The middle of the ring is what clicks.
    let brush = CursorPicture::new(ring(1.0), (12.0, 12.0))
        .for_scale(1.25, ring(1.25))
        .for_scale(2.0, ring(2.0))
        .or(CursorIcon::Crosshair);
    column()
        .full()
        .center()
        .bg(Color::hex(0xe0f2fe))
        .cursor(brush)
        .child("Paint here")
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Brush").size(320.0, 200.0), view)
        .run()
}
```

`CursorPicture::new(image, (x, y))` shows one image pixel for each logical pixel; `(x, y)` is the point that clicks. Screens with another scale get the picture you gave with `.for_scale`, or else a resized one. `.or(icon)` is what shows if the system cannot show the picture, such as one larger than 512 screen pixels. Mara makes the system's pointer once for each scale and gives it back when no element uses it.

**Common mistake:** making a new `Image` inside `.cursor_rx(...)`. Each is another picture to the system. Make the images once and clone them.

### A keyboard on the screen

On a tablet or a touch laptop a keyboard can slide over the lower part of the window. `mara::ui::safe_area()` is a reactive inset of what is covered; as padding it keeps the content in the free part. It is zero where nothing covers the window.

```rust
//! A form that stays usable while a keyboard on the screen covers part of it.

use mara::prelude::*;
use mara::ui::{keyboard_area, safe_area};
use mara::widgets::text_input;

pub fn view(cx: Scope) -> Element {
    let fields = column()
        .grow(1.0)
        .basis(0.0)
        .padding(16.0)
        .gap(12.0)
        .overflow(Overflow::Scroll)
        .children((1..=12).map(|i| {
            let value = cx.signal(String::new());
            text_input(value)
                .placeholder(format!("Answer {i}"))
                .test_id(format!("answer {i}"))
                .height(36.0)
                .shrink(0.0)
        }));
    column()
        .full()
        // The background reaches the edge, the content stays in what is free.
        .bg(Color::WHITE)
        .padding_rx(safe_area)
        .child(fields)
        .child(show(
            || keyboard_area().is_none(),
            |_| row().padding(16.0).child("Twelve questions"),
        ))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Questions").size(360.0, 480.0), view)
        .run()
}
```

The field that has the keyboard is scrolled into the free part by itself, in every scroll container around it, and a large text area shows the line being written. Dialogs move to the middle of what is left. `keyboard_area()` is the rectangle itself, for a program that puts something beside a small floating keyboard. In a test, `app.screen_keyboard(220.0)` covers the lowest 220 pixels.

Mara asks Windows for its touch keyboard, on computers with a touch screen. Programs on Linux are not told where one is: there the desktop may make the window smaller, which is an ordinary change of size. No system is asked about notches or round corners of the screen yet, so those sides stay zero.

**Common mistake:** leaving out the padding. The last field of a form then has no room to scroll up into, and stays under the keyboard.

## Touch, touchpad and pen

Views written for a mouse work under a finger without changes:

- A **tap** clicks. Focus, the on screen caret and text selection follow the tap, not the first contact, and nothing stays hovered afterwards.
- A **drag** scrolls what is under the finger, keeps the content under it, and glides on when it is lifted. It stops at the ends without a rubber band. Touching a glide only stops it.
- A **long press** (half a second) runs `on_long_press`; without one it acts as a right click, so context menus open; over selectable text or in a field it selects the word; otherwise it shows the tooltip. There are no selection handles yet: dragging on from the long press extends the selection by words.
- A **second finger** pinches: `on_pinch` gets `e.pinch_scale()` and the movement of the middle in `e.delta()`. Where nothing listens, two fingers scroll. A touchpad pinch on Windows (Ctrl+wheel) arrives the same way.
- Controls smaller than 44 by 44 pixels are also hit from just beside them. Nothing is drawn differently.

An element that captures the pointer keeps the finger, so dragging it does not scroll the page. Say which direction should still scroll with `touch_action`: the slider uses `TouchAction::PanY`, so sideways slides it and up and down scrolls past it.

```rust,ignore
// A row that a swipe scrolls past and a long press picks up.
row()
    .on_pointer_down(|e| {
        if e.pointer_type() == PointerType::Mouse {
            e.capture_pointer();
        }
    })
    .on_long_press(|e| e.capture_pointer())
```

Two things to mind in your own handlers. `on_wheel` also receives finger drags (with `e.pointer_type()` not `Mouse`), so a wheel handler that zooms should look at it. And start drags to other apps from `on_long_press` for fingers, not from `on_pointer_down`, or a swipe over the element starts a drag instead of scrolling.

Touchpads report exact pixels, which Mara follows without adding momentum to the system's, and a mostly straight swipe stays on its axis. A pen acts like a finger when it touches and like a mouse while it hovers; `e.pressure()` and `e.tilt()` give what the system reports.

| Platform | Touch | Pen |
| --- | --- | --- |
| Windows | Through winit's pointer messages | Type, pressure and tilt; barrel button and eraser are not passed on |
| X11 | XInput 2 touch events, no pressure | The system presents it as a mouse, without pressure or tilt |
| Wayland, macOS | Whatever winit reports, never run | Not supported |

All of this is tested with synthetic events (`app.tap`, `app.long_press`, `app.swipe`, `app.touch_down` and friends in `mara-testing`). No finger or pen has touched it yet.

A pinch zooms nothing by itself. To zoom the whole interface, pass it on to `set_zoom`:

```rust,ignore
let zoom = cx.signal(1.0_f32);
column().on_pinch(move |e| {
    zoom.set((zoom.get_untracked() * e.pinch_scale()).clamp(0.5, 3.0));
    mara::ui::set_zoom(zoom.get_untracked());
})
```

## Windows and their bar

`Window::new("Notes")` gets the bar of the system. On Windows that means the bar, its title and icon, its three buttons and its colors belong to Windows: it moves, maximizes and snaps the window, and your view starts below it. An app that wants something else up there, such as tabs or a search field, turns the bar off with `.frameless(true)` and draws its own:

```rust
fn main() -> mara::Result<()> {
    App::new()
        .window(
            Window::new("Notes")
                .size(760.0, 420.0)
                .min_size(480.0, 240.0)
                .frameless(true),
            view,
        )
        .run()
}
```

The bar is an ordinary row at the top of the view. Three functions tell the system what lies where:

```rust
/// One of the three buttons. `wash` is its color under the pointer.
fn bar_button(
    name: &'static str,
    icon: &'static str,
    wash: Color,
    run: fn(&WindowHandle),
) -> Element {
    // `None` in a test without a window, where the button then does nothing.
    let window = try_use_window();
    row()
        .width(46.0)
        .height(40.0)
        .center()
        .role(Role::Button)
        .aria_label(name)
        .hover(move |s| s.bg(wash).color(Color::WHITE))
        .active(move |s| s.bg(wash.mix(Color::BLACK, 0.2)).color(Color::WHITE))
        .on_click(move || {
            if let Some(window) = &window {
                run(window);
            }
        })
        // Filled, so that the icon takes the text color.
        .child(svg_path(icon).view_box(0.0, 0.0, 12.0, 12.0).size(12.0))
}

fn bar(search: Signal<String>, full: Signal<bool>) -> Element {
    const MINIMIZE: &str = "M1 6H11V7H1Z";
    const MAXIMIZE: &str = "M1 1H11V11H1Z M2 2V10H10V2Z";
    const CLOSE: &str = "M1.35 .65 6 5.3 10.65 .65 11.35 1.35 6.7 6 11.35 10.65 10.65 11.35 \
                         6 6.7 1.35 11.35 .65 10.65 5.3 6 .65 1.35Z";
    let gray = Color::hex(0x475569);
    let red = Color::hex(0xc42b1c);

    titlebar_drag(
        row()
            // Not taken away in full screen, but flat and hidden: see below.
            .height_rx(move || if full.get() { 0.0 } else { 40.0 })
            .visible_rx(move || !full.get())
            .shrink(0.0)
            .align(Align::Center)
            .bg(Color::hex(0xe2e8f0))
            .child(
                row()
                    .grow(1.0)
                    .basis(0.0)
                    .padding_left(14.0)
                    .child(text("Notes").font_weight(weight::SEMIBOLD)),
            )
            // Without the mark, a press in the field would move the window.
            .child(titlebar_interactive(
                row().width(220.0).child(
                    text_input(search)
                        .placeholder("Search")
                        .aria_label("Search")
                        .height(28.0)
                        .width(pct(100.0)),
                ),
            ))
            .child(
                row()
                    .grow(1.0)
                    .basis(0.0)
                    .justify(Justify::End)
                    .child(titlebar_interactive(bar_button(
                        "Minimize",
                        MINIMIZE,
                        gray,
                        WindowHandle::minimize,
                    )))
                    .child(titlebar_maximize(bar_button(
                        "Maximize or restore",
                        MAXIMIZE,
                        gray,
                        WindowHandle::toggle_maximize,
                    )))
                    .child(titlebar_interactive(bar_button(
                        "Close",
                        CLOSE,
                        red,
                        WindowHandle::close,
                    ))),
            ),
    )
}
```

- `titlebar_drag(element)`: pressing here moves the window, a double click maximizes or restores it.
- `titlebar_interactive(element)`: not here. Wrap every control in the bar with it: buttons, tabs, fields.
- `titlebar_maximize(element)`: a control as well, and the one place at which Windows may show its layouts. Only one element can have this mark. An app that does not want them leaves the mark away and uses `titlebar_interactive` for that button too; it works the same.

The marks follow the layout by themselves, and removing the last marked element clears its regions on the next frame. Each mark adds an invisible child to its element, so put them on a row, column or stack, not on a text. They do nothing outside a window, so a view with a bar also runs in a test.

**Common mistake:** a field or button inside `titlebar_drag` without its own mark. It looks right, but a press moves the window and never reaches it.

What still comes from the system:

| | Windows | Linux |
| --- | --- | --- |
| Shadow and round corners | as for other windows | none from Mara, that is up to the desktop |
| Resizing at the edges | its usual border, inside the window | 6 pixels inside the window |
| Moving | like its own bar, with snapping | the window manager moves it, and snaps if it does that |
| Layouts at the maximize button | where the mark is | do not exist, the mark only makes it a control |

The outermost pixels of the bar resize the window too, so leave a little room above small controls.

### Controlling a window

`use_window()` gives the handle of the window a view is mounted in. It panics outside one; `try_use_window()` returns `None` there and is the one for views that tests mount. Take the handle while building the view and clone it into your closures.

```rust
pub fn view(cx: Scope) -> Element {
    let search = cx.signal(String::new());
    // The window does not report full screen, so the program remembers it.
    let full = cx.signal(false);
    let window = try_use_window();
    let set_full = move |on: bool| {
        full.set(on);
        if let Some(window) = &window {
            window.set_fullscreen(on);
        }
    };
    column()
        .full()
        .on_key_down(move |e| {
            let Some(key) = e.key() else { return };
            let on = full.get_untracked();
            match key.code {
                KeyCode::Function(11) if !key.repeat => set_full(!on),
                KeyCode::Escape if on => set_full(false),
                _ => return,
            }
            e.prevent_default();
        })
        .child(bar(search, full))
        .child(
            column()
                .grow(1.0)
                .padding(24.0)
                .gap(12.0)
                .child(text_rx(move || match search.get().as_str() {
                    "" => "All notes".to_owned(),
                    words => format!("Notes with \"{words}\""),
                }))
                .child(text("F11 fills the screen, Esc goes back."))
                .child(row().child(second_window(cx, search))),
        )
}
```

| Call | What it does |
| --- | --- |
| `minimize()`, `toggle_maximize()`, `close()` | what the three buttons do |
| `set_fullscreen(bool)` | fills the screen the window is on, over the taskbar, and goes back |
| `set_title(title)` | the title in the bar of the system, the taskbar and the window list |
| `drag()` | moves the window with the press that is going on, for an area that decides by itself |
| `size()`, `bounds()`, `focused()`, `scale_factor()` | signals that follow the window |
| `maximized()`, `fullscreen()` | signals, `true` while maximized or filling the screen |
| `occluded()` | a signal, `true` while nobody can see the window |
| `on_close_requested(f)` | runs on OS close requests (close button, Alt+F4, window manager close). Return `CloseDecision::Prevent` to keep the window open or `CloseDecision::Allow` to close it. |

`fullscreen()` updates when the app calls `set_fullscreen(bool)` and when the window manager changes fullscreen state. In the example above, the view keeps its own signal because it also runs in `TestApp` without a window handle. `occluded()` is `true` for a minimized window, and on X11 also for one that the server reports as completely covered, which it seldom does where a compositor runs. On Windows a covered window counts as visible. Mara stops painting while it is `true`: use it to pause your own work, such as a download of previews.

`maximized()` follows what the system or the user does, such as snapping to the top. It does not yet change after `toggle_maximize()` or, on Linux, after a double click on your own bar. That is why the button above keeps one icon.

`window.close()` and `mara::close_window(id)` close immediately and bypass `on_close_requested`, so a "Discard" button in an unsaved-work prompt can call `window.close()` directly. Handlers registered with `on_close_requested` are removed automatically when their reactive scope is disposed.

### More than one window

`App::window` can be called several times. While the program runs, `open_window` opens another one from a handler, and `mara::close_window(id)` closes it:

```rust
/// A button that opens one more window, or closes it again.
fn second_window(cx: Scope, search: Signal<String>) -> Element {
    let opened = cx.signal(None);
    button("Show the search in a window")
        .on_click(move || {
            if let Some(id) = opened.get_untracked() {
                let _ = mara::close_window(id);
                return;
            }
            let window = Window::new("Search")
                .size(280.0, 120.0)
                .max_size(560.0, 240.0);
            // The signal is the same one: typing in one window shows in the other.
            match open_window(window, move |cx| {
                // Runs when the window closes, whoever closed it.
                cx.on_cleanup(move || {
                    opened.set(None);
                });
                column()
                    .padding(24.0)
                    .child(text_rx(move || format!("Searching: {}", search.get())))
            }) {
                Ok(id) => {
                    opened.set(Some(id));
                }
                Err(error) => eprintln!("no second window: {error}"),
            }
        })
        .into_element()
}
```

All windows live on the same thread, so they can share signals, as here. A signal belongs to the scope that made it: when the window of that scope closes, the other can no longer read it, so make what several windows need in the one that stays. A theme is not handed over; wrap the view of each window in `themed` with the same signal. The program ends when its last window is closed.

### Options of a window

- `.size(w, h)`, `.min_size(w, h)`, `.max_size(w, h)`: the content in logical pixels. `.resizable(false)` keeps the first.
- `.render_mode(RenderMode::LowRam)` paints on the processor and is the default: least memory, no graphics driver. `LowCpu` paints on the graphics card. It needs the `gpu` feature, otherwise `run()` and `open_window` return an error; a computer without a usable card falls back to the processor. `Auto` starts on the processor and moves to the card when the window shows something that only the card can draw.
- `.font(bytes)` adds a font from your program. `.system_fonts(false)` leaves out the installed ones: the text then looks the same everywhere, but what your fonts lack is missing.
- `.transparent(true)`, `.icon(icon)`, `.maximized(true)`, `.reduced_motion(bool)` and `.direction(direction)` do what they say. Where a window was last is under [The window itself](#the-window-itself), and overlays, docks and widgets under [Non-normal windows](#non-normal-windows).

## Several monitors

Sizes are logical pixels, so a window that moves to a monitor with another scale keeps its size in them and redraws sharp at the new scale. A maximized window keeps its physical pixels instead, and `use_window().size()` follows. Popups open inside the work area of the monitor that holds the middle of their anchor, painted at their window's scale.

A window that should come back where it was uses `bounds()` of its handle and `Window::bounds`, see [The window itself](#the-window-itself). The position there is in physical pixels of the whole desktop, so it also fits monitors of different scale, and one that no screen shows any more is ignored. `Window::position` takes logical pixels. To put a window at a corner or edge of a certain monitor, use `on_monitor` or `place_on_monitor` under [Non-normal windows](#non-normal-windows).

On X11 the scale is one value for the whole desktop on most setups (`Xft.dpi`), and a change is picked up where a settings daemon announces it (XSETTINGS, as GNOME and Xfce do); a change of the resource database alone is not noticed until the next start.

## Rich text editing with objects

`text_area` edits a `Signal<String>`. `rich_text_area` edits a `Signal<Document>`: text plus atomic objects such as mentions and custom emoji, each a `TextObject` with a kind, an id and a plain form. An object is one step for the caret and one unit for deletion, copies as its plain form and pastes back as itself. `object_view(...)` shows each one as any element or image.

Add `.resizable(AreaResize::Height)` to put a resize grip in the text area's bottom corner. Import `AreaResize` from `mara::widgets` and choose `Width` or `Both` for sideways resizing. Drag with the mouse or a finger, or Tab to the grip and use the arrow keys. Shift plus an arrow moves farther. A manual height stays fixed at or above the minimum set by `rows`. Double-click the grip to restore automatic sizing.

Four optional hooks, each for both kinds of area:

- `submit_on_enter(true)`: Enter sends, Shift+Enter breaks the line, never while an input method composes.
- `highlight(|paragraph| spans)`: styles while typing. It gets one paragraph and returns byte ranges in it, and is asked again only about paragraphs that changed (and about all of them when the theme changes).
- `completion(sign, |query| suggestions)`: a popup at the caret after `@`, `#`, `:` or any other sign. Arrows move, Enter and Tab choose, Escape closes. `completion_at_start` is for slash commands. Return `Suggestions::later(...)` to answer from a thread or task; answers to an older query are dropped. `suggestion_view(...)` draws your own rows.
- `spell_check(checker)`: wavy underlines, with corrections on right click or Shift+F10. A checker runs on its own thread after typing rests, only on changed paragraphs. Mara brings no dictionary.

```rust
//! A message composer: objects, styles while typing, completion and spelling.

use mara::prelude::*;
use mara::reactive::signal;
use mara::ui::{Span, SpanStyle};
use std::ops::Range;

/// The `kind` of a mention in the draft.
const PERSON: u32 = 1;

/// Words between stars are bold; the stars stay.
fn bold_words(paragraph: &str) -> Vec<Span> {
    let at: Vec<usize> = paragraph.match_indices('*').map(|(i, _)| i).collect();
    at.as_chunks::<2>()
        .0
        .iter()
        .map(|&[open, close]| Span {
            range: open..close + 1,
            style: SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            },
        })
        .collect()
}

struct Typos;

impl SpellCheck for Typos {
    fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
        paragraph
            .match_indices("teh")
            .map(|(at, word)| at..at + word.len())
            .collect()
    }

    fn suggestions(&self, _word: &str) -> Vec<String> {
        vec!["the".into()]
    }
}

fn people(query: &str) -> Vec<Suggestion> {
    ["Maya", "Sam"]
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_lowercase().starts_with(&query.to_lowercase()))
        .map(|(id, name)| {
            Suggestion::new(*name).object(TextObject::new(PERSON, id as u64, format!("@{name}")))
        })
        .collect()
}

/// Names that a slow search finds on another thread.
fn files(query: &str) -> Suggestions {
    let query = query.to_owned();
    Suggestions::later(move |reply| {
        std::thread::spawn(move || {
            let found = Suggestion::new(format!("{query}.txt"));
            reply.send(vec![found]);
        });
    })
}

pub fn view(_cx: Scope) -> Element {
    let draft = signal(Document::default());
    let sent = signal(String::new());
    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_rx(move || format!("Sent: {}", sent.get())))
        .child(
            rich_text_area(draft)
                .placeholder("Try @, #, a *bold* word or teh")
                .rows(1, 5)
                .submit_on_enter(true)
                .on_submit(move |plain| {
                    sent.set(plain.to_owned());
                    draft.set(Document::default());
                })
                .highlight(bold_words)
                .completion('@', people)
                .completion('#', files)
                .spell_check(Typos),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Composer").size(460.0, 320.0), view)
        .run()
}
```

The chat example (`crates/mara/examples/chat/composer.rs`) uses all of it, with a small Markdown highlighter.

To reach a field from code, give it a handle: `let field = cx.text_handle();` and `rich_text_area(draft).handle(field)` (every kind of field has `handle`). Then an emoji picker or a "mention" button can type at the caret with `field.insert("...")` or `field.insert_object(object)` and hand the keyboard back with `field.focus()`. `field.selection()` and `field.set_selection(3..8)` count bytes of the plain text, and reading the selection in a view or an effect follows the caret. What a handle types reaches the signal and `on_change`, keeps to `max_length` and can be undone.

**Common mistake:** appending to the draft signal (`draft.update(|d| d.push_str(..))`) for a picker. That writes at the end and moves the caret there.

Only the paragraph you type in is laid out again, so a long message stays quick. A single enormous paragraph is shaped whole on each key.

**Common mistake:** writing signals inside `highlight`. It runs during layout.

## Animation

Mara supports style transitions (`Transition::new`, `Transition::spring`), mount and unmount animations (`enter`, `exit`), reactive smoothing (`animated(source, timing)`), and scripts (`Keyframes`). Interrupted animations keep their current value and velocity.

```rust
//! Transitions, springs, enter/exit styles, `animated`, and `Keyframes`.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let expanded = cx.signal(false);
    let level = cx.signal(0.25_f32);
    let smooth_level = animated(level, Spring::new(220.0, 26.0));
    let spin = Keyframes::new(ms(1200), [(0.0, 0.0), (1.0, 360.0)])
        .forever()
        .play();

    column()
        .padding(24.0)
        .gap(14.0)
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(
                    column()
                        .size(24.0)
                        .radius(6.0)
                        .bg(Color::hex(0x6366f1))
                        .rotate_rx(spin),
                )
                .child(
                    button("Toggle panel")
                        .primary()
                        .on_click(move || expanded.update(|v| *v = !*v)),
                )
                .child(button("Boost bar").on_click(move || {
                    level.update(|v| *v = if *v > 0.7 { 0.25 } else { 0.9 });
                })),
        )
        .child(
            row()
                .height(10.0)
                .width(pct(100.0))
                .radius(5.0)
                .bg(Color::hex(0xe2e8f0))
                .child(
                    column()
                        .height(10.0)
                        .radius(5.0)
                        .bg(Color::hex(0x16a34a))
                        .width_rx(move || pct(smooth_level.get() * 100.0)),
                ),
        )
        .child(show(expanded, |_| {
            column()
                .padding(14.0)
                .radius(10.0)
                .bg(Color::hex(0xf1f5f9))
                .transition(Transition::new(
                    [Prop::Opacity, Prop::Transform],
                    ms(180),
                    Ease::OUT,
                ))
                .enter(|s| s.opacity(0.0).translate(0.0, -8.0))
                .exit(|s| s.opacity(0.0).translate(0.0, 8.0))
                .child("Animated panel content")
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Animation").size(460.0, 280.0), view)
        .run()
}
```

### Grids without holes and lines that stack upward

```rust
//! A wall of tiles without holes, and tags that pile up from the bottom.

use mara::prelude::*;

const TAGS: [&str; 7] = [
    "sea",
    "mountains",
    "winter",
    "city",
    "at night",
    "people",
    "food",
];

pub fn view(_cx: Scope) -> Element {
    let wall = grid()
        .grid_columns(4)
        .grid_auto_rows([48.0])
        .gap(6.0)
        // Small tiles move up into the holes that wide ones leave.
        .grid_dense(true)
        .children((0..24_usize).map(|i| {
            row()
                .grid_column(grid_span([3, 2, 1, 1][i % 4]))
                .radius(6.0)
                .center()
                .bg(Color::oklch(0.8, 0.09, i as f32 * 40.0))
                .child(format!("{}", i + 1))
        }));
    let tags = row()
        // The first line is the lowest one.
        .wrap_reverse(true)
        .gap(6.0)
        .children(TAGS.map(|tag| {
            text(tag)
                .padding((2.0, 8.0))
                .radius(8.0)
                .bg(Color::hex(0xe2e8f0))
        }));
    column()
        .full()
        .padding(12.0)
        .gap(12.0)
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                // At its end, whatever is around it stays where it is.
                .contain_scroll(true)
                .test_id("wall")
                .child(wall.shrink(0.0)),
        )
        .child(tags)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Wall").size(260.0, 320.0), view)
        .run()
}
```

- `grid_dense(true)` fills the holes that wide items leave with smaller ones from further down in the code. `wrap_reverse(true)` wraps like `wrap(true)`, with every new line above the last one, or in a column before it.
- Only the picture changes. Tab, screen readers and selecting text go through the elements in the order of the code, so use both where that order does not matter much to the reader.
- `order(n)` gives a single child of a row, column or grid another place among its siblings: they stand from the lowest number to the highest, 0 is the default, and equal ones stand as in the code. `order(-1)` moves it to the front, `order(1)` to the end, and `order_rx` lets it change. Where siblings overlap, the later one is on top. This too changes only the picture. If the meaning changes with the order, change the code instead, for example with a sorted `each`.

### Sizes that follow the content

A transition of `Prop::Width` or `Prop::Height` also glides when one end is `auto()`: the element moves to the size layout gives it and ends exactly there. If the content changes on the way, it turns to the new size from where it is, at the speed it has. This works for enter and exit styles too, such as `.enter(|s| s.height(0.0))`. Give the element `overflow(Overflow::Hidden)`, and its content `shrink(0.0)` if it must not be squeezed meanwhile.

An element that already is `auto` follows its content at once. For a text field that should grow smoothly, or a list that gains rows, add `Prop::Content`: then every change of its size glides. It is not part of `Prop::All`, a resized window does not start it, and it is meant for elements sized by their content, not for stretched ones.

Layout runs one extra time when such a glide starts and whenever its goal may have changed, and not otherwise.

### One element turning into another

Give two elements the same name with `.shared(name, timing)`. When the one goes away and the other appears in the same update, as when a list becomes a page about one of its items, the new one starts where the old one was and moves to its own place. Here the picture and the name of a place do so, each on its own:

```rust
use mara::prelude::*;

const PLACES: [(&str, u32); 6] = [
    ("Lake", 0x0f766e),
    ("Dunes", 0xb45309),
    ("Harbor", 0x1d4ed8),
    ("Forest", 0x15803d),
    ("Dusk", 0xbe185d),
    ("Ridge", 0x475569),
];

fn picture(i: usize) -> Element {
    row()
        .bg(Color::hex(PLACES[i].1))
        .shared(format!("picture-{i}"), Spring::new(260.0, 28.0))
}

fn name(i: usize) -> Element {
    text(PLACES[i].0).shared(format!("name-{i}"), Spring::new(260.0, 28.0))
}

fn list(open: Signal<Option<usize>>) -> Element {
    grid()
        .grid_columns(3)
        .gap(16.0)
        .children((0..PLACES.len()).map(|i| {
            column()
                .gap(6.0)
                .align(Align::Start)
                .on_click(move || open.set(Some(i)))
                .child(picture(i).width(pct(100.0)).height(90.0).radius(8.0))
                .child(name(i))
        }))
}

fn detail(open: Signal<Option<usize>>, i: usize) -> Element {
    column()
        .gap(12.0)
        .align(Align::Start)
        .on_click(move || open.set(None))
        .child(picture(i).width(pct(100.0)).height(220.0).radius(20.0))
        .child(name(i).font_size(30.0))
        .child("Click to go back. You can do so while it still moves.")
}

pub fn view(cx: Scope) -> Element {
    let open = cx.signal(None);
    column()
        .padding(24.0)
        .child(dynamic(move |_| match open.get() {
            Some(i) => detail(open, i),
            None => list(open),
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Places").size(520.0, 400.0), view)
        .run()
}
```

- It starts with the place, size, round corners, background, border color, shadow, opacity and turn of the old one. What is in the box is scaled and fades from the old picture to the new one. Text with text in both grows with its letters, and the same image is fitted into the box anew instead of fading. Where both hold the same content, it is shown once: it is laid out in every frame for the size shown, and letters keep their size.
- `timing` is a duration, `(ms(300), Ease::OUT)` or a `Spring`. The element that appears decides. Going back before it has arrived starts from where it is, at the speed it has.
- While it moves it lies above everything else in its window, and no scroll container cuts it off. Clicks and screen readers find it at its final place from the start.
- A name belongs to one element at a time. If two have it at once, only the first moves and `Ui::diagnostics` says so. An element that was not on screen has no place to start from, so the new one is simply there.
- With reduced motion the new one is at its place at once. An element turned in space (3D) does not move either.

For an element that stays and only gets another place or size, as in a sorted list or a grid with more columns, `.glide(timing)` does it without a name. What is in it is laid out in every frame for the size shown: a label stays in its middle or corner, text breaks anew, letters keep their size. Only a canvas is stretched, and a virtual list has the layout of the end from the start. The box stays inside its parent and is clicked where it is seen, and a resized window does not start it. Use `Prop::Position` instead where only the place should glide.

### Scripts under control

`Keyframes::play_on(handle)` plays a script that a `Playback` handle controls. Create the handle with `cx.playback()`; it is `Copy`. `pause`, `resume`, `seek(time)`, `reverse`, `set_speed(factor)` and `restart` do what they say, `is_paused()` and `ended()` are reactive. The handle is the clock of its scripts: several scripts on one handle stay in step, and it ends when the longest one does. A paused script draws one last frame, on whole pixels, and then costs nothing. `seek` also works while paused, so a slider can drive a script by hand.

`ease` sets the curve of every part between two stops. `ease_at(offset, curve)` gives the part around that offset its own. `Ease::steps(n)` and `Ease::steps_start(n)` jump in equal steps, as `steps()` does in CSS.

### Blending inside a group

`isolate(true)` makes descendant blend modes use a transparent group. The group's own background is part of the group, and its own blend mode still controls how the finished group goes over the scene. The reactive form is `isolate_rx`.

Use `filter(Filter::Sepia(amount))` to recolor the element and its contents, or `backdrop_filter(Filter::Sepia(amount))` to recolor pixels behind it. The amount ranges from 0 to 1. The filter preserves alpha and can transition through `Prop::Filter` or `Prop::BackdropFilter`.

`filter(Filter::Matrix(RgbaMatrix::new(rows)))` mixes the channels freely, as SVG `feColorMatrix` does in sRGB: each row holds the shares of red, green, blue and alpha and an offset, for colors that are not multiplied by alpha. It works on `backdrop_filter` too and has transitions.

### Lines in gaps, captions and corner shapes

```rust
//! A ticket with a caption in its border, lines between its facts and scooped corners.

use mara::prelude::*;

const LINE: Color = Color::rgb8(0x94, 0xa3, 0xb8);

fn fact(name: &'static str, value: &'static str) -> Element {
    column()
        .grow(1.0)
        .child(text(name).font_size(12.0).color(Color::hex(0x475569)))
        .child(text(value).bold())
}

pub fn view(cx: Scope) -> Element {
    let price_first = cx.signal(false);
    let facts = row()
        .gap(24.0)
        // In the middle of the gaps, and never at the edges.
        .gap_lines(GapLine::new(1.0, LINE).style(BorderStyle::Dashed))
        .child(fact("From", "Pier 4"))
        .child(fact("Departs", "09:40"))
        // Only the picture changes: Tab and screen readers still find it last.
        .child(fact("Price", "12 EUR").order_rx(move || if price_first.get() { -1 } else { 0 }));
    let ticket = column()
        .role(Role::Group)
        .aria_label("Ferry")
        .padding(16.0)
        .border(1.0, LINE)
        .radius(12.0)
        .corner_shape(CornerShape::Scoop)
        .bg(Color::WHITE)
        // The padding keeps the line away from the letters.
        .border_caption(Align::Center, text("Ferry").padding((0.0, 8.0)).bold())
        .child(facts);
    let waves = stack()
        .height(64.0)
        .child(
            column()
                .child(row().grow(1.0).bg(Color::hex(0x38bdf8)))
                .child(row().grow(1.0).bg(Color::hex(0x1d4ed8))),
        )
        // Everything in the box shows only inside these letters.
        .cut_to(
            text("ISLAND")
                .font_size(56.0)
                .line_height(1.0)
                .text_align(TextAlign::Center)
                .bold(),
        );
    column()
        .full()
        .padding(16.0)
        .gap(16.0)
        .bg(Color::hex(0xf1f5f9))
        .child(waves)
        .child(ticket)
        .child(
            row()
                .align_self(Align::Start)
                .padding((6.0, 14.0))
                .radius(8.0)
                .corner_shape(CornerShape::Cut)
                .bg(Color::hex(0x1e293b))
                .color(Color::WHITE)
                .role(Role::Button)
                .focusable(true)
                .on_click(move || price_first.update(|first| *first = !*first))
                .child("Move the price"),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Ticket").size(380.0, 260.0), view)
        .run()
}
```

- `gap_lines` draws a line in the middle of every gap of a row, column, wrapped row, grid or masonry, `row_lines` and `column_lines` only one kind of them. They take `(width, color)` or a `GapLine` with a `BorderStyle`, need no room of their own and lie behind the children. An item of a grid that covers several columns or rows has no line through it.
- `border_caption(align, element)` stands in the upper border, at the start, center or end of the content, and the border has a gap there, whatever is behind the box. What is in the box begins below the caption. If the content should scroll, put a scrolling element inside.
- `corner_shape` says how a corner looks within its `radius`: `Cut`, `Scoop`, `Notch`, `Squircle` or `Superellipse(k)`, where 1 is round, 0 a straight cut and -1 a scoop. `[top left, top right, bottom right, bottom left]` gives each corner its own. Border, outline, shadow, clipping and clicks follow.
- `cut_to(element)` shows a box with everything in it only where that element is painted. It works with text, paths and canvases, and what is in the box can move, be a picture or play a video. For letters filled with one color, gradient or picture, `text_fill` is lighter.
- `order` is described with the grids above.

### Cutting, adding and masks

- **Between elements:** `blend(BlendMode::Erase)` takes an element out of what is below it, `Keep` leaves only what it covers, `In` and `Out` show the element only where something or nothing was below, `Atop` keeps it on what is there, `Xor` removes the overlap, and `PlusLighter` adds both as two lights do. Put the parts into an element with `isolate(true)`: otherwise they also cut what lies behind, down to the window itself. `In`, `Out` and `Keep` clear the whole group, also where the element is empty, out of view or has an opacity of 0.
- **In a canvas:** `p.group(BlendMode::Erase, |p| ...)` works on the group around it, or on the whole drawing, and never on what lies behind the canvas. `DrawGroup::new().isolate(true)` makes a group for the other modes.
- **Between backgrounds:** `BgLayer::blend(mode)` mixes a background with those after it in the list. What lies behind the element is not part of that, and the last one has nothing to mix with.
- **Masks:** `mask` takes the same list of `BgLayer`s with sizes, places and repetitions. Together they show what any of them covers. `.blend(BlendMode::In)` keeps what a mask has in common with the ones after it, `Out` cuts these out of it and `Xor` leaves the overlap out. `.by_brightness()` reads a mask by how bright it is instead of how opaque.

```rust
//! Effects: a lit ball, a recolored picture, a mask of parts, an eraser and mixed backgrounds.

use mara::prelude::*;

/// The light comes from the upper left.
fn ball() -> Element {
    let blues = [Color::WHITE, Color::hex(0x3b82f6), Color::hex(0x172554)];
    row().size(64.0).radius(32.0).bg(radial_gradient(blues)
        .circle_radius(34.0)
        .focus(pct(35.0), pct(30.0)))
}

fn sunset() -> Background {
    linear_gradient(180.0, [Color::hex(0xf97316), Color::hex(0x7c3aed)]).into()
}

/// Red and blue trade places while `on`.
fn recolored(on: Signal<bool>) -> Element {
    let swapped = RgbaMatrix::new([
        // Shares of red, green, blue and alpha, then an offset.
        [0.0, 0.0, 1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0, 0.0],
    ]);
    row()
        .size(64.0)
        .bg(sunset())
        .filter_rx(move || {
            if on.get() {
                Filters::from(Filter::Matrix(swapped))
            } else {
                Filters::default()
            }
        })
        .transition(Transition::new([Prop::Filter], ms(300), Ease::OUT))
}

/// Dots that fade out: only what both masks have in common is kept.
fn dotted() -> Element {
    let clear = Color::TRANSPARENT;
    let dot = radial_gradient([(px(3.0), Color::BLACK), (px(4.0), clear)]);
    row().size(64.0).bg(sunset()).mask([
        BgLayer::new(dot)
            .size(8.0, 8.0)
            .repeat(Repeat::Tile)
            .blend(BlendMode::In),
        BgLayer::new(linear_gradient(180.0, [Color::BLACK, clear])),
    ])
}

/// `isolate` keeps the eraser from reaching what is behind.
fn bitten() -> Element {
    stack().size(64.0).isolate(true).child(ball()).child(
        row()
            .absolute()
            .right(-8.0)
            .top(-8.0)
            .size(32.0)
            .radius(16.0)
            .bg(Color::BLACK)
            .blend(BlendMode::Erase),
    )
}

/// Each background mixes with those below it in the list.
fn mixed() -> Element {
    let stripes = linear_gradient(
        90.0,
        [
            (px(0.0), Color::hex(0x64748b)),
            (px(8.0), Color::hex(0x64748b)),
            (px(8.0), Color::WHITE),
            (px(16.0), Color::WHITE),
        ],
    );
    row().size(64.0).bg([
        BgLayer::new(stripes.repeat()).blend(BlendMode::Multiply),
        BgLayer::new(sunset()),
    ])
}

pub fn view(cx: Scope) -> Element {
    let on = cx.signal(false);
    column()
        .padding(24.0)
        .gap(16.0)
        .child(
            row()
                .gap(16.0)
                .child(ball())
                .child(recolored(on))
                .child(dotted())
                .child(bitten())
                .child(mixed()),
        )
        .child(button("Swap red and blue").on_click(move || on.update(|v| *v = !*v)))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Effects").size(440.0, 170.0), view)
        .run()
}
```

### A card with two faces

Give the faces the same box and vanishing point. `perspective_origin(x, y)` uses fractions of the box and defaults to `transform_origin`. `backface_hidden(true)` removes a face and its children from drawing and pointer hits when it turns away. The value also has a reactive setter. The example offsets the rear face by 180 degrees so it appears as the front turns away.

```rust
//! Two faces with the same hinge and vanishing point.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let flipped = cx.signal(false);
    let face = |title, color, turn: f32| {
        column()
            .size(128.0)
            .absolute()
            .left(0.0)
            .top(0.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .bg(color)
            .radius(12.0)
            .perspective(320.0)
            .perspective_origin(0.25, 0.4)
            .backface_hidden(true)
            .rotate_y_rx(move || turn + if flipped.get() { 180.0 } else { 0.0 })
            .transition(Transition::new([Prop::Transform], ms(450), Ease::IN_OUT))
            .child(text(title).color(Color::WHITE))
    };
    column()
        .padding(24.0)
        .gap(16.0)
        .child(
            stack()
                .size(128.0)
                .child(face("Front", Color::hex(0x155e75), 0.0))
                .child(face("Back", Color::hex(0x854d0e), 180.0)),
        )
        .child(button("Flip card").on_click(move || flipped.update(|v| *v = !*v)))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Flip card").size(224.0, 240.0), view)
        .run()
}
```

### Movements that add up

`translate`, `scale` and `rotate` say where an element is, and the last call wins. `add_translate`, `add_scale` and `add_rotate` all count, on top of that and of each other: shifts and turns are added, scales multiplied. Transitions move the first three and leave what is added alone. So put the place on `translate_rx` with a transition, and the shake on `add_translate_rx`.

`skew(x, y)` shears both axes in degrees. The x angle shifts x with y, and the y angle shifts y with x. `affine(Affine::new(a, b, c, d, e, f))` maps a point to `(a*x + c*y + e, b*x + d*y + f)`. Both have `_rx` setters and follow `Prop::Transform`. A transition interpolates skew angles and matrix coefficients. It starts from zero angles or the identity matrix when no value is set.

The setters combine in a fixed order. A point starts relative to `transform_origin`, goes through `transform` and the tilt, then the affine matrix, skew, scale, rotation and translation. The origin is added back at the end. The `add_*` calls combine with their respective steps. The same geometry moves the drawing, clips, focus rings and pointer targets.

`Route::new(&path)` measures a path, and `.along_rx(&route, fraction)` moves an element along it, at an even speed however the path bends. The path counts from the element's own place, and it is added in the same way. With `Route::new(&path).turning()` the element turns into the direction it moves. `route.at(fraction)` and `route.direction(fraction)` give the numbers, for a canvas for example.

```rust
//! Heights that follow the content, scripts under control, movements that add
//! up, and movement along a path.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let open = cx.signal(false);
    let away = cx.signal(false);

    // One handle drives both scripts, so they stay in step.
    let play = cx.playback();
    let lap = Keyframes::new(ms(2400), [(0.0, 0.0), (1.0, 1.0)])
        .ease(Ease::IN_OUT)
        .play_on(play);
    let count = Keyframes::new(ms(2400), [(0.0, 0.0), (1.0, 12.0)])
        .ease(Ease::steps(12))
        .play_on(play);
    let way = Route::new(&Path::circle(Point::new(-30.0, 0.0), 30.0)).turning();

    // Up slowly, down fast, for as long as the view stands.
    let hop = Keyframes::new(ms(700), [(0.0, 0.0), (0.6, -8.0), (1.0, 0.0)])
        .ease_at(0.0, Ease::OUT)
        .ease_at(0.6, Ease::IN)
        .forever()
        .play();

    let details = column()
        .shrink(0.0)
        .overflow(Overflow::Hidden)
        .bg(Color::hex(0xf1f5f9))
        .height_rx(move || if open.get() { auto() } else { px(0.0) })
        .transition(Transition::new([Prop::Height], ms(220), Ease::OUT))
        .child(text("As high as it needs to be, however long this text gets.").padding(12.0));

    column()
        .padding(24.0)
        .gap(14.0)
        .child(button("Details").on_click(move || open.update(|v| *v = !*v)))
        .child(details)
        .child(
            row()
                .size(24.0)
                .bg(Color::hex(0x16a34a))
                .translate_rx(move || (if away.get() { 180.0 } else { 0.0 }, 0.0))
                .transition(Transition::new([Prop::Transform], ms(600), Ease::OUT))
                // Hops while it glides: what is added counts on top.
                .add_translate_rx(move || (0.0, hop.get())),
        )
        .child(button("Over there and back").on_click(move || away.update(|v| *v = !*v)))
        .child(
            row()
                .height(80.0)
                .align(Align::Center)
                .padding_x(70.0)
                .child(
                    row()
                        .width(20.0)
                        .height(12.0)
                        .bg(Color::hex(0x6366f1))
                        .along_rx(&way, lap),
                ),
        )
        .child(text_rx(move || format!("Step {:.0} of 12", count.get())))
        .child(
            row()
                .gap(8.0)
                .child(button("Pause").on_click(move || play.pause()))
                .child(button("Go on").on_click(move || play.resume()))
                .child(button("Turn around").on_click(move || play.reverse()))
                .child(button("Again").on_click(move || play.restart())),
        )
        .child(show(move || play.ended(), |_| text("Arrived")))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Movement").size(420.0, 460.0), view)
        .run()
}
```

What a script, a transition or `animated` moves stands between pixels while it moves and on whole pixels once it rests. Text moves as one piece in the steps text can be drawn in, a quarter pixel across and a whole one down, so its letters never shift against each other.

### Reduced motion and high contrast

Both follow the system while the window is open. With reduced motion, transitions and springs arrive at once, a finite script shows its end and a repeating one its first value; nothing to do for an app. A script paused through its handle still shows the place `seek` puts it. To offer your own switch, call `mara::ui::set_reduced_motion(Some(true))` or `Some(false)`; `None` follows the system again. Each window is told for itself, so set it from an `effect` where the window is built.

`mara::ui::reduced_motion()` and `high_contrast()` are reactive. Read the second one where you pick colors: in high contrast mode, use the strongest text and line colors your surfaces allow. The built-in widget themes do not switch by themselves.

In a test, `app.window_event(WindowEvent::HighContrastChanged(true))` does what the system would.

### Accent color, text size and less transparency

The user also sets these in the system, and a program decides whether it follows them. Nothing changes by itself.

```rust
//! A window that takes its accent color, text size and glass from the system.

use mara::prelude::*;
use mara::types::ColorScheme;
use mara::ui::{accent_color, less_transparency, text_scale};

pub fn view(cx: Scope) -> Element {
    // `None` only in a test, which has no real window.
    let window = try_use_window();
    let theme = cx.signal(Theme::light());
    cx.effect(move || {
        let scheme = window.as_ref().map(|w| w.color_scheme().get());
        let base = match scheme {
            Some(ColorScheme::Dark) => Theme::dark(),
            _ => Theme::light(),
        };
        let sized = base.with_text_scale(text_scale());
        theme.set(match accent_color() {
            Some(color) => sized.with_accent(color),
            None => sized,
        });
    });

    themed(theme, |_| {
        let t = use_theme();
        let plain = move || less_transparency().then(|| t.with(|t| t.colors.raised));
        column()
            .full()
            .center()
            .bg(linear_gradient(
                135.0,
                [Color::hex(0x7dd3fc), Color::hex(0xf0abfc)],
            ))
            .child(
                column()
                    .gap(12.0)
                    .padding(20.0)
                    .radius(14.0)
                    .backdrop_blur(16.0)
                    .bg_rx(move || t.with(|t| t.colors.raised.with_alpha(0.7)))
                    .solid_rx(plain)
                    .child(text("Looks like the system"))
                    .child(button("Save").primary()),
            )
    })
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("System look").size(360.0, 220.0), view)
        .run()
}
```

`mara::ui::accent_color()` is `None` where the system has no accent color, `text_scale()` is 1.0 for normal text, and `less_transparency()` is `true` when the user turned transparency effects off. All three are reactive and change while the window is open.

- `Theme::with_accent(color)` makes buttons, links, badges, the focus ring and the selection fit any color. If the color cannot be read on the theme's surfaces, it is shifted until it can.
- `Theme::with_text_scale(scale)` multiplies the text sizes of the theme and makes controls higher to match. Checkboxes, switches, radio buttons, sliders and icons grow along with it (`theme.symbol(16.0)` gives your own marks the same factor). Trees, tables and select lists keep their `row_height`. Sizes you set yourself need the factor too: `.font_size_rx(|| 20.0 * text_scale())`.
- `.solid_rx(|| less_transparency().then_some(color))` after the glass turns an element into a plain area of `color`. With `None` the glass is back. It knows nothing about the text on it, so pick a color the text reads on.

Where the values come from: on Windows the settings of the user, known before the first frame. On Linux the desktop portal, which answers a moment after the start, so the first frame has the values of a system without these settings. The text size comes from GNOME's setting, other desktops do not report one, and no Linux desktop reports less transparency. They are read only once your code calls one of the three.

In a test, `TestApp::builder().accent_color(color).text_scale(1.5).less_transparency(true)` starts on such a system, and `app.window_event(WindowEvent::TextScaleChanged(2.0))` changes it.

**Common mistake:** calling `animated(...)` or `Keyframes::play()` inside an event handler, or asserting `app.assert_idle()` while a `Keyframes::forever()` animation is mounted.

## Overlays

Overlays render above the window content with collision-aware placement. Use `overlay(open, options, view)` for declarative popovers and dialogs, `cx.node_ref()` to anchor to a specific element, and `.tooltip(...)` for delayed hover/focus hints. Anchored overlays follow their opener's visibility (hidden when the opener is hidden, scrolled away, or clipped, and closed when an anchor unmounts). Escape and outside presses dismiss popovers and dialogs automatically by setting `open` to `false`.

```rust
//! Popovers anchored to a NodeRef, modal dialogs, and tooltips.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let anchor = cx.node_ref();
    let menu_open = cx.signal(false);
    let dialog_open = cx.signal(false);
    let chosen = cx.signal(String::from("none"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(
                    button("Actions")
                        .node_ref(anchor)
                        .on_click(move || menu_open.update(|v| *v = !*v))
                        .tooltip(|_| {
                            row()
                                .padding((4.0, 8.0))
                                .radius(6.0)
                                .bg(Color::hex(0x0f172a))
                                .color(Color::WHITE)
                                .font_size(12.0)
                                .child("Open menu")
                        }),
                )
                .child(
                    button("Delete...")
                        .danger()
                        .on_click(move || dialog_open.set(true)),
                ),
        )
        .child(text_rx(move || format!("Action: {}", chosen.get())))
        .child(overlay(
            menu_open,
            Overlay::popover()
                .anchor(anchor)
                .placement(Placement::BottomStart)
                .match_anchor_width(true),
            move |_| {
                column()
                    .padding(6.0)
                    .gap(2.0)
                    .radius(8.0)
                    .bg(Color::WHITE)
                    .border(1.0, Color::hex(0xcbd5e1))
                    .shadow(Shadow::new(0.0, 6.0, 18.0, Color::rgba8(0, 0, 0, 35)))
                    .child(button("Rename").ghost().on_click(move || {
                        chosen.set("Rename".into());
                        menu_open.set(false);
                    }))
                    .child(button("Duplicate").ghost().on_click(move || {
                        chosen.set("Duplicate".into());
                        menu_open.set(false);
                    }))
            },
        ))
        .child(overlay(dialog_open, Overlay::dialog(), move |_| {
            column()
                .width(320.0)
                .padding(20.0)
                .gap(12.0)
                .radius(12.0)
                .bg(Color::WHITE)
                .shadow(Shadow::new(0.0, 12.0, 32.0, Color::rgba8(0, 0, 0, 60)))
                .child(text("Confirm delete").bold().font_size(16.0))
                .child(text("This removes the item permanently."))
                .child(
                    row()
                        .gap(8.0)
                        .justify(Justify::End)
                        .child(button("Cancel").on_click(move || dialog_open.set(false)))
                        .child(button("Confirm").danger().on_click(move || {
                            chosen.set("Deleted".into());
                            dialog_open.set(false);
                        })),
                )
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Overlays").size(480.0, 320.0), view)
        .run()
}
```

**Common mistake:** expecting a dismissed dialog to vanish in zero milliseconds. Dialogs fade out, so tests should call `app.advance(400)` before asserting the dialog text is gone.

### Popups past the window edge

A menu, submenu, select, popover or tooltip that does not fit its window leaves it, in a small window of its own. The app writes nothing for this: it stays one view, with one focus, keyboard, theme and set of signals. A drag may start on an element in a popup, and a file or text dropped on a popup reaches it like any other. The popup never takes focus from the window, and it closes on a press outside, Escape, or when the window moves, is minimized or loses focus. Dialogs and toasts belong to the window and never leave it.

Opt out where an overlay must stay on the window, for example because it is drawn over something inside it:

```rust,ignore
overlay(open, Overlay::popover().anchor(anchor).inside_window(), view)
```

| Platform | Popups |
| --- | --- |
| Windows | Owned layered windows, translucent shadow |
| X11 with a compositor | Override-redirect windows, translucent shadow |
| X11 without a compositor | The same, clipped to their shape: no shadow |
| Wayland, macOS | Not yet: overlays stay inside the window |

Popups are painted by the CPU renderer at the scale of their main window, so a custom shader of the `gpu` feature does not draw in them.

A host of your own that wraps another `WindowContent` forwards `popup_content`, or its overlays stay inside:

```rust,ignore
fn popup_content(&mut self) -> Option<&mut dyn PopupContent> {
    self.inner.popup_content()
}
```

To test them, give `TestApp` a screen larger than the window:

```rust,ignore
let mut app = TestApp::builder()
    .size(260.0, 150.0)
    .screen(Rect::new(-300.0, -200.0, 1280.0, 720.0)) // relative to the window
    .build(view);
app.click(role_name(Role::Button, "File"));
assert_eq!(app.popups().len(), 1);
let (pixels, window_at) = app.screen_pixels(Color::hex(0x286e8c));
```

`app.move_window()`, `app.focus_window(false)` and `app.set_screens(..)` do what the system would.

## Async work and threads

`Signal<T>` is `!Send`. To update UI state from a worker thread, call `signal.sender()` to get a `Send + Clone` `SignalSender<T>` and call `.set(value)`. For async state machines on the UI thread, call `cx.spawn(future)`. There is no built-in async runtime or sleep helper; any standard `Future` that wakes its `Waker` works, and disposing the scope cancels the task.

```rust
//! Background threads with `Signal::sender()` and UI-thread futures with `cx.spawn`.

use mara::prelude::*;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;

type Slot<T> = Arc<Mutex<(Option<T>, Option<Waker>)>>;

struct OnceChannel<T> {
    state: Slot<T>,
}

impl<T> OnceChannel<T> {
    fn new() -> (Self, Slot<T>) {
        let state = Arc::new(Mutex::new((None, None)));
        (
            Self {
                state: state.clone(),
            },
            state,
        )
    }
}

impl<T> Future for OnceChannel<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let Ok(mut guard) = self.state.lock() else {
            return Poll::Pending;
        };
        if let Some(value) = guard.0.take() {
            Poll::Ready(value)
        } else {
            guard.1 = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

pub fn view(cx: Scope) -> Element {
    let status = cx.signal(String::from("Idle"));
    let async_status = cx.signal(String::from("No task yet"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_rx(status))
        .child(button("Run worker thread").primary().on_click(move || {
            status.set("Working...".into());
            let sender = status.sender();
            thread::spawn(move || {
                let sum: u64 = (1..=100).sum();
                sender.set(format!("Thread result: {sum}"));
            });
        }))
        .child(text_rx(async_status))
        .child(button("Run UI task").on_click(move || {
            async_status.set("Waiting...".into());
            let (rx, slot) = OnceChannel::new();
            thread::spawn(move || {
                let value = 42u32;
                if let Ok(mut guard) = slot.lock() {
                    guard.0 = Some(value);
                    if let Some(waker) = guard.1.take() {
                        waker.wake();
                    }
                }
            });
            cx.spawn(async move {
                let value = rx.await;
                async_status.set(format!("Async result: {value}"));
            });
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Async").size(420.0, 240.0), view)
        .run()
}
```

**Common mistake:** trying to move a `Signal<T>` into `std::thread::spawn`, or expecting `sender.update(...)` to exist. `SignalSender<T>` only exposes `set(value)`.

## Custom drawing with canvas

`canvas(|p, size| ...)` runs in a reactive effect with a `Painter` and the element's logical size. Whenever the box resizes or a signal read inside the closure changes, it repaints. Import `Path` from `mara::scene::Path` (the prelude only exports the `path()` element constructor).

```rust
//! Custom 2D vector drawing with `canvas`, `Painter`, and `Path`.

use mara::prelude::*;
use mara::scene::Path;

pub fn view(cx: Scope) -> Element {
    let progress = cx.signal(0.65_f32);

    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            canvas(move |p, size| {
                let p_val = progress.get().clamp(0.0, 1.0);
                let bg_rect = Rect::new(0.0, 0.0, size.width, size.height);
                p.fill_rounded(bg_rect, 12.0, Color::hex(0xf1f5f9));

                // Draw a reactive bar.
                let bar = Rect::new(16.0, 24.0, (size.width - 32.0) * p_val, 16.0);
                p.shadow(
                    bar,
                    8.0,
                    Shadow::new(0.0, 2.0, 6.0, Color::rgba8(37, 99, 235, 70)),
                );
                p.fill_rounded(
                    bar,
                    8.0,
                    linear_gradient(90.0, [Color::hex(0x2563eb), Color::hex(0x38bdf8)]),
                );

                // Draw a sparkline path.
                let mut line = Path::new();
                line.move_to(Point::new(16.0, 100.0))
                    .line_to(Point::new(76.0, 72.0))
                    .line_to(Point::new(136.0, 86.0))
                    .line_to(Point::new(size.width - 16.0, 56.0));
                p.stroke_path(line, 2.5, Color::hex(0x0f766e));
                p.circle(
                    Point::new(size.width - 16.0, 56.0),
                    5.0,
                    Color::hex(0x0f766e),
                );
            })
            .width(320.0)
            .height(120.0),
        )
        .child(slider(progress).range(0.0, 1.0).width(320.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Canvas").size(400.0, 220.0), view)
        .run()
}
```

Every fill and line takes a color, a gradient, an `Image` or a repeating `Pattern`. What a call can do beyond the short form is in one options value:

- **Nesting**: `p.translate(..)`, `p.rotate(degrees, around, ..)`, `p.scale(..)` and `p.transform(affine, ..)` move what their closure draws, `p.clip_rect`, `p.clip_rounded` and `p.clip_path` cut it, and `p.group(options, |p| ...)` puts it on the picture as a whole. A group takes an opacity (`0.5`), a `BlendMode`, a `Filter`, or a `DrawGroup` with several of them and a mask. They nest freely and end with their closure.
- **Lines and holes**: `p.fill_path_rule(path, FillRule::EvenOdd, fill)` leaves holes. `p.stroke_fixed` draws a line that is as wide at every zoom.
- **No smoothing**: what is drawn in `p.hard_edges(|p| ...)` has hard edges, for pixel art and technical drawings: each pixel gets all of a shape, line or picture, or nothing. Text and shadows stay smooth. Lines thinner than a device pixel get gaps.
- **Pictures**: `p.image_with(image, rect, DrawImage::new().part(source).sharp())` shows a part of a picture, in its own pixels, with hard pixels. `.opacity` and `.radius` are there too. `Pattern::new(image).transform(affine)` repeats a picture, laid out from the origin of the drawing.
- **Text**: `p.text("12:45", point)` draws in the inherited text style with the top left at the point. `DrawText` changes the size, weight, fill, width and which side of the text is on the point, for example `DrawText::new().center().baseline()`. `p.measure(text, &options)` returns the size and the baseline. Text in a drawing cannot be selected and is not read aloud, so describe the drawing with `aria_label`.

A drawing has no elements inside, so a click finds its shape by asking the paths: take `e.local_position()`, undo the transform the drawing was made with, and ask `Path::contains`, or `Path::stroke_contains` for a line, from the top shape down. `local_position` counts from the corner of the element, so subtract its padding if it has any.

```rust
//! A drawing that is zoomed, labeled and clicked shape by shape.

use mara::prelude::*;
use mara::scene::Path;

struct Room {
    name: &'static str,
    outline: Path,
    label: Point,
    color: Color,
}

fn rooms() -> Vec<Room> {
    let room = |name, outline, x, color| Room {
        name,
        outline: Path::from_svg(outline).expect("a valid path"),
        label: Point::new(x, 14.0),
        color: Color::hex(color),
    };
    vec![
        room("Hall", "M0 0H60V40H30V80H0Z", 24.0, 0x93c5fd),
        room("Studio", "M64 0H140V80H34V44H64Z", 102.0, 0xfcd34d),
    ]
}

/// From the coordinates of the plan to those of the canvas.
fn placed(zoom: f32) -> Affine {
    Affine::translate(20.0, 20.0) * Affine::scale(zoom, zoom)
}

pub fn view(cx: Scope) -> Element {
    let zoom = cx.signal(1.5_f32);
    let picked = cx.signal("Nothing");
    let pipe = Path::from_svg("M10 70 L50 30 L130 70").expect("a valid path");
    let (drawn_pipe, mut water) = (pipe.clone(), Stroke::new(4.0));
    water.cap = LineCap::Round;
    let drawn_water = water.clone();

    let plan = canvas(move |p, _| {
        p.transform(placed(zoom.get()), |p| {
            for room in rooms() {
                let chosen = picked.get() == room.name;
                p.group(if chosen { 1.0 } else { 0.6 }, |p| {
                    p.fill_path(room.outline.clone(), room.color);
                });
                // As wide at every zoom.
                p.stroke_fixed(room.outline.clone(), Stroke::new(1.5), Color::hex(0x334155));
                let label = DrawText::new().center().middle().size(9.0).weight(600);
                p.text_with(room.name, room.label, label);
            }
            let flow = linear_gradient(90.0, [Color::hex(0x0ea5e9), Color::hex(0x7c3aed)]);
            p.stroke(drawn_pipe.clone(), drawn_water.clone(), flow);
        });
    })
    .width(260.0)
    .height(170.0)
    .aria_label("Floor plan")
    .on_pointer_down(move |e| {
        // Back through the transform the plan was drawn with.
        let Some(back) = placed(zoom.get_untracked()).inverse() else {
            return;
        };
        let at = back.transform_point(e.local_position());
        // What was drawn last lies on top, so it is asked first. The line may be missed by 3.
        let hit = if pipe.stroke_contains(at, &water, 3.0) {
            Some("Pipe")
        } else {
            let mut found = rooms().into_iter().rev();
            found
                .find(|room| room.outline.contains(at, FillRule::NonZero))
                .map(|room| room.name)
        };
        picked.set(hit.unwrap_or("Nothing"));
    });

    column()
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .child(plan)
        .child(text_rx(move || format!("Picked: {}", picked.get())))
        .child(slider(zoom).range(0.5, 1.6).width(260.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Floor plan").size(300.0, 270.0), view)
        .run()
}
```

**Common mistake:** leaving a `canvas` without an explicit width/height or `grow(1.0)`. Its intrinsic size is zero, so the closure never runs.

## Own effects

An effect is a small program of your own that runs for every pixel of an element. It can paint the background, change how the element and everything in it looks, or change what is behind it. Turn on the feature `effects`, and `gpu` as well to run it on the graphics card:

```toml
mara = { version = "0.1", features = ["effects", "gpu"] }
```

The program is written in WGSL, and it is one function: `paint` gets the place of a pixel and returns its color, with straight alpha. Make the effect once and use it wherever you like.

```rust
//! Own effects: a background, a wave over a card, and a pane that changes what is behind it.

use mara::prelude::*;
use mara::ui::{Effect, EffectPixel};

/// One function in WGSL paints every pixel. This one only needs to know where it is.
fn fade() -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            return vec4<f32>(at.uv.x, 0.4, at.uv.y, 1.0);
        }",
    )
}

/// The same with a parameter, moving the picture of the element, and with a version for
/// windows that the processor paints.
fn wave() -> Effect {
    fn paint(at: &EffectPixel<'_>) -> Color {
        let shift = (at.pos.y * 0.3).sin() * at.number("strength");
        at.picture(Point::new(at.pos.x + shift, at.pos.y))
    }
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let shift = sin(at.pos.y * 0.3) * params.strength;
            return picture(at.pos + vec2<f32>(shift, 0.0));
        }",
    )
    .param("strength", 0.0)
    .reach(8.0)
    .cpu(paint)
}

/// Turns everything behind a pane to one tint. Its WGSL is in a file next to this one. Where
/// it cannot run, a plain color shows.
fn tint() -> Effect {
    mara::effect_file!("guide_tint.wgsl")
        .param("color", Color::hex(0xfbbf24))
        .stand_in(Color::rgba8(0xfb, 0xbf, 0x24, 0x80))
}

pub fn view(cx: Scope) -> Element {
    let strong = cx.signal(false);
    let wave = wave();

    let card = column()
        .padding(16.0)
        .radius(12.0)
        .bg(Color::hex(0x2563eb))
        .color(Color::WHITE)
        .test_id("card")
        .effect_rx(move || wave.with("strength", if strong.get() { 8.0 } else { 0.0 }))
        .transition(Transition::new([Prop::Effect], ms(300), Ease::OUT))
        .on_click(move || strong.update(|on| *on = !*on))
        .child("Click to make waves");

    let pane = row()
        .absolute()
        .left(70.0)
        .top(20.0)
        .size(60.0)
        .radius(30.0)
        .backdrop_effect(tint());

    column().padding(24.0).gap(16.0).child(card).child(
        stack()
            .width(200.0)
            .height(100.0)
            .radius(12.0)
            .bg_effect(fade().stand_in(linear_gradient(
                90.0,
                [Color::hex(0x006680), Color::hex(0xff6680)],
            )))
            .child(pane),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Own effects").size(260.0, 240.0), view)
        .run()
}
```

`at` tells where the pixel is: `at.pos` in logical pixels from the corner of the element, `at.uv` the same from 0 to 1, `at.size` the size of the element and `at.scale` the device pixels per logical pixel. They belong to the element, so an effect is scrolled, turned and scaled with it.

- **`.bg_effect(..)`** paints the background within the rounded corners, over the color of `.bg(..)`.
- **`.effect(..)`** changes the element with its children. `picture(pos)` is what it looks like at a position, so an effect that reads somewhere else moves the picture. To fill a text or an icon, keep the alpha of `picture(at.pos)` and change only the color. Clicks still go where the element is.
- **`.backdrop_effect(..)`** changes what is behind the element. There `picture(pos)` is what lies behind it.

**Parameters.** `.param(name, value)` declares a number, a `Point`, a `Color` or an array of one of them, and WGSL reads it as `params.name`. `.with(name, value)` gives the same effect with another value. Put it in the `_rx` setter to follow a signal or a script, and use `Prop::Effect` in a transition. In WGSL all arrays hold `vec4<f32>`: `params.weights[2].x`, `params.corners[0].xy`.

**Reach.** `.reach(px)` says how far from a pixel the effect reads. An effect over an element may also paint this far outside of it. `picture` never reads further, and this much around a change is painted again, so keep it small.

**Time and pointer.** After `.timed()`, `at.time` counts the seconds the element has been on screen. While nothing shows it the clock stands still and nothing wakes: scrolled out of view, transparent, in a hidden or covered window, or where motion is reduced. After `.follows_pointer()`, `at.pointer` is where the pointer is, measured like `at.pos`, and `at.hover` is 1 while it is over the element. The element is only painted again when the pointer moves over it. In popups the pointer is not told to effects.

**Pictures.** `.image(picture)` adds a picture that the effect can read, up to four, and `image(0, uv)` is the first one at a place from 0 to 1. `EffectImage::new(picture)` with `.sharp()` shows each of its pixels as a hard square, and with `.repeat()` it goes on beside itself. `.with_image(0, other)` swaps one. A picture is read at its own size, so make one that is shown much smaller smaller first.

**Helpers.** `pixel_step(steps)` says how far a step of whole pixels on the screen is in the measure of `at.pos`, to read the neighbors of a pixel sharply also where the element is turned. `blend(a, b, t)` and `over(top, bottom)` mix colors without dark edges, `premultiplied(c)` and `straight(c)` convert, `random(cell)`, `noise(p)` and `turbulence(p, layers)` give numbers from 0 to 1.

**Without a graphics card.** `.cpu(paint)` takes the same program as a Rust function. It gets an `EffectPixel` with the same fields, and `number`, `point`, `color` and `picture` in place of `params` and `picture`; the helpers are in `mara::scene::effect`. A window without a graphics card uses it. If there is no such function, the color or gradient of `.stand_in(..)` is shown, and without that the element stays as it is and a message says so once. `use_window().graphics_card()` is a signal that says whether the card paints the window. A window with `RenderMode::Auto` starts on the processor and moves to the card when it shows an effect without a function.

**From a file.** `mara::effect_file!("tint.wgsl")` takes the WGSL from a file, with a path from the source file as in `include_str!`. The text is compiled in. With the `dev` feature the file is also watched, and saving it changes the running effect within a moment:

```wgsl
fn paint(at: Place) -> vec4<f32> {
    let light = dot(picture(at.pos).xyz, vec3<f32>(0.3, 0.6, 0.1));
    return blend(vec4<f32>(0.0, 0.0, 0.0, 1.0), params.color, light);
}
```

**Mistakes.** If the WGSL has a mistake, the element is shown without the effect, or with its stand-in, and a message names the effect, the line in your WGSL and what is wrong with it. It is told once, and nothing is tried again until the source changes.

**Finished effects.** `mara::ui::effects` has a few to use or to copy: each is a short file with the WGSL and the same function in Rust. All have a version for the processor.

- `ripple(strength)`: a ring that runs through the element. Move `radius` outward; `center` and `width` are parameters too.
- `dissolve()`: falls apart into specks as `amount` goes from 0 to 1. `size` is that of the specks, `edge` a color for their rim.
- `distort(strength)`: bent by turbulent noise with bumps of `size`. With `.timed()` it flows, `speed` bumps a second.
- `streak(sigma)`: a blur in the direction `angle` only.
- `grow(pixels, color)`: the silhouette of the element and its children grows in `color`, an outline around any shape or text. Below 0 it shrinks, and `color` shows at the rim; a transparent one only makes it thinner. Move `by`; `round` at 0 keeps corners square. Meant for some pixels: its cost grows with the square of `by`.
- `relief(height, soft)`: light from afar on the element, whose alpha is its height. Its edges slope over about twice `soft` and are lit or in the shade; below 0 it is pressed in. Move `angle` (degrees clockwise from the right) and `elevation`; `diffuse`, `shine`, `sharpness` and `color` are the light on the colors, the highlight, how small that is, and the color of the light. Its cost grows with the square of `soft`.
- `lamp(height, soft, above)`: the same with a lamp `above` pixels over the point `light`, measured from the corner of the element.
- `mesh_gradient([((x, y), color), ..])`: a background whose colors flow into each other. `points` and `colors` can be moved.

## 3D scenes

A scene is an element that shows shapes in 3D. It sits in a layout like any other: it has a size, a background, round corners, and ordinary elements can lie on top of it. Turn on the feature `3d`, and `gpu` with it, because 3D is drawn by the graphics card:

```toml
mara = { version = "0.1", features = ["3d", "gpu"] }
```

Everything for it is in `mara::space`:

```rust
use mara::prelude::*;
use mara::space::{Camera, Light, Material, Mesh, Orbit, Turn, group, node, scene3d};
```

Start with one box:

```rust
/// A box. There is a camera and light already, so this is all it takes.
fn first() -> Element {
    scene3d()
        .node(node(Mesh::cube(1.0)).material(Color::hex(0x2563eb)))
        .size(200.0)
        .into_element()
}
```

`node(mesh)` is a shape that stands in the scene. `Mesh::cube`, `ball`, `plane` and `cylinder` make the common ones, around the middle of the scene. X points right, y up and z toward you, and the unit is yours to choose.

**Moving things.** A node has a place (`.at((x, y, z))`), a turn (`.turn(Turn::y(degrees))`) and a size (`.size(2.0)`, or three numbers). Each has an `_rx` form that follows a signal, and `animated` and scripts work as everywhere else:

```rust
/// The same box, turned by a signal. Only this element is painted again.
fn turning(cx: Scope) -> Element {
    let open = cx.signal(false);
    let angle = move || if open.get() { 120.0 } else { 30.0 };
    let angle = animated(angle, (ms(500), Ease::OUT));
    scene3d()
        .node(
            node(Mesh::cube(1.0))
                .material(Color::hex(0x2563eb))
                .turn_rx(move || Turn::y(angle.get()))
                .cursor(CursorIcon::Pointer)
                .on_click(move || open.update(|on| *on = !*on)),
        )
        .size(200.0)
        .into_element()
}
```

The scene is drawn again when something in it changes, and at no other time. Only the numbers of what changed are sent to the graphics card. To turn something smoothly, animate the angle as above. `Vec3` and `Camera` can be animated directly.

**Groups.** `group()` holds other nodes. Their places count from the group, so moving or turning it takes them along. A lid turns around its hinge if it is in a group that stands at the hinge. `.children_rx(|| ..)` makes nodes from a signal, for lists that change.

**Camera.** `Camera::new(at, target)` stands at one place and looks at another. `.angle(degrees)` is how much it sees from the bottom to the top; `.flat(height)` has no perspective, for boards and plans. An `Orbit` holds a camera that people can move: drag to turn it, drag with the right button or Shift to move it, use the wheel or two fingers to zoom. With the keyboard the arrows turn, Shift and the arrows move, plus and minus zoom, and Home goes back.

Code can move an `Orbit` too, for buttons or a tour: `orbit.turn_by(right, up)` in degrees, never over the top; `orbit.zoom_by(1.25)` comes nearer and `zoom_by(0.8)` goes back, within the limits of `.zoom(least, most)`; `orbit.move_by(right, up)` moves it in parts of the height seen, so `0.5` is half a picture. `orbit.set(camera)` puts it anywhere and `orbit.camera()` reads it. They jump; to glide, animate a number and call `set` in an effect.

Here is a small stage with all of it:

```rust
/// Light, shadow, groups, and a camera that people can move.
fn stage(_: Scope) -> Element {
    let orbit = Orbit::new(Camera::new((3.0, 2.5, 5.0), (0.0, 0.5, 0.0)).angle(35.0));
    let gold = Material::new(Color::hex(0xffcf70)).metal(1.0).rough(0.3);
    let glass = Material::new(Color::hex(0x38bdf8).with_alpha(0.35)).rough(0.1);

    let trophy = group()
        .at((-0.7, 0.0, 0.0))
        .child(node(Mesh::cylinder(0.5, 0.2)).at((0.0, 0.1, 0.0)))
        .child(node(Mesh::ball(0.4)).at((0.0, 0.6, 0.0)).material(gold));

    scene3d()
        .orbit(orbit)
        .light(Light::sun((-1.0, -2.0, -1.0)).strength(0.9).shadow())
        .light(Light::around(Color::hex(0xdbe7ff), Color::hex(0x8a7f72)).strength(0.4))
        .node(
            node(Mesh::plane(6.0, 6.0))
                .material(Material::new(Color::hex(0xe7e5e4)).rough(0.9))
                .no_shadow(),
        )
        .node(trophy)
        .node(node(Mesh::cube(0.8)).at((0.8, 0.4, 0.4)).material(glass))
        .stand_in(|_| text("This picture needs a graphics card."))
        .aria_label("A trophy, turn it with the arrow keys")
        .width(360.0)
        .height(240.0)
        .radius(16.0)
        .bg(Color::hex(0xf1f5f9))
        // An ordinary button on top.
        .child(
            row()
                .absolute()
                .right(10.0)
                .top(10.0)
                .child(button("Reset view").on_click(move || orbit.reset())),
        )
        .into_element()
}
```

**Materials.** A color is enough. `Material::new(color)` adds `.metal(1.0)` for bare metal, `.rough(0.0 to 1.0)` from polished to chalk, `.picture(image)`, `.glow(color, strength)`, `.two_sided()` for shapes that are open, and `.unlit()` to show exactly the color. A see-through color makes glass. Glass is drawn after everything else, the farthest node first, so two panes that cut through each other do not mix correctly.

**Light.** A scene without lights gets a sun and a soft sky. With the first light of your own they go. `Light::sun(direction)` is parallel light and the only one that throws a shadow, with `.shadow()` or `.soft(0.0 to 1.0)`. `Light::point(at)` shines to all sides up to its `.reach(distance)`, and a scene takes eight of them. `Light::around(sky, ground)` is the soft light from everywhere, without which shadows are black. The shadow is as sharp as its map allows, and the map spans everything that throws one, so give a large floor `.no_shadow()`.

**Clicks.** Nodes have `.on_click`, `.on_pointer_enter`, `.on_pointer_leave`, `.on_pointer_down`, `.on_pointer_up`, `.on_pointer_move` and `.cursor`. The nearest shape under the pointer gets the event, then the groups around it. `.on_click_event(|hit| ..)` tells the place on the shape (`hit.local`) and in the scene (`hit.at`). Keyboards and screen readers do not reach nodes, so offer the same with a button or a list as well.

**Your own shapes.** `Mesh::new(vertices, indices)` takes triangles, counterclockwise seen from the front, each `Vertex` with its place, normal and place in the picture. `Mesh::from_points(points, triangles)` works out flat faces. Make a mesh once and clone it: clones are kept on the graphics card once, and equal shapes of one kind are drawn together. `examples/model.rs` builds a lamp shade this way.

**Without a graphics card.** `.stand_in(|cx| ..)` gives an element to show instead. Without one there is a gray box, and a message says so once. A window with `RenderMode::Auto` starts on the processor and moves to the card when it shows a scene. Exported pictures are painted by the processor and have the gray box. So are the snapshots of `mara-testing`, which show the stand-in if you turn on its feature `3d`.

**What it costs.** A scene keeps its finished picture, so hovering a button on top of it does not draw it again. Drawing needs 32 bytes per pixel for depth and smooth edges, shared by scenes of one size and freed after a while without use, and the shadow 1 to 16 MB. A scene that is removed or hidden frees its own memory at once. Turning or scaling the *element* stretches the finished picture; to come closer, move the camera.

**Your own shaders.** Below the scene lies a plain description of meshes and WGSL, `mara::scene::Space`, which a `leaf` can paint without using nodes at all. See the chapter on 3D pictures in [ARCHITECTURE.md](ARCHITECTURE.md).

## Models from files

Programs such as Blender save models as glTF 2.0, in one `.glb` file or as a `.gltf` with others beside it. With the feature `gltf` a scene shows them. It needs no further packages.

```toml
mara = { version = "0.1", features = ["gltf", "gpu"] }
```

```rust
use mara::prelude::*;
use mara::space::{Camera, Light, ModelExt, ModelState, Orbit, Play, Spot, model, pin, scene3d};
```

This chest comes from a file of 5 KB that is built into the program. Its lid opens, and a label stays over it:

```rust
/// A chest whose lid opens, with a label that stays over it.
fn chest(cx: Scope) -> Element {
    let file = cx.load_model(include_bytes!("support/chest.glb"));
    let orbit = Orbit::new(Camera::new((2.0, 2.0, 4.0), (0.0, 0.6, 0.0)).angle(35.0));
    // As soon as it is there, all of it is in the picture, with room for the open lid.
    cx.effect(move || {
        if let Some(file) = file.file() {
            let (low, mut high) = file.bounds();
            high.y += 1.4;
            orbit.set(untrack(|| orbit.camera()).frame((low, high)));
        }
    });

    let open = cx.signal(false);
    let lid = cx.playback();
    lid.pause();
    let toggle = move || {
        open.update(|open| *open = !*open);
        lid.set_speed(if open.get() { 1.0 } else { -1.0 });
        lid.resume();
    };

    let top = Spot::new();
    let chest = model(file)
        .play(Play::new("Open").once().on(lid))
        .surface("Wood", Color::hex(0x7c2d12))
        .part("Lid", move |part| {
            part.spot(top).cursor(CursorIcon::Pointer).on_click(toggle)
        });
    let label = row()
        .padding_x(8.0)
        .padding_y(4.0)
        .radius(6.0)
        .bg(Color::hex(0x111827))
        .color(Color::WHITE)
        .child("Old maps");

    column()
        .gap(12.0)
        .child(
            scene3d()
                .orbit(orbit)
                .light(Light::sun((-1.0, -2.0, -1.0)).strength(0.9).shadow())
                .light(Light::around(Color::WHITE, Color::hex(0x8a7f72)).strength(0.5))
                .node(chest)
                // At the front edge of the lid, counted from its hinge.
                .pin(
                    pin(top, label)
                        .at((0.0, 0.3, 1.2))
                        .above(8.0)
                        .click_through(),
                )
                .stand_in(move |_| {
                    text_rx(move || match file.state() {
                        ModelState::Loading => "Loading".to_owned(),
                        ModelState::Ready(_) => "This picture needs a graphics card.".to_owned(),
                        ModelState::Failed(error) => error.to_string(),
                    })
                })
                .aria_label("A chest, turn it with the arrow keys")
                .width(420.0)
                .height(260.0)
                .radius(16.0)
                .bg(Color::hex(0xf1f5f9)),
        )
        .child(row().child(button("Open or close").on_click(toggle)))
}
```

**Loading.** `cx.load_model(source)` reads a path, bytes or `include_bytes!` in the background. `.state()` says whether it is loading, ready or failed, and why; `.file()` is the model once it is there. `model("robot.glb")` alone loads too, shows nothing until then and prints an error. `ModelFile::open` waits for the result. One file opened many times is kept once, and freed when nobody shows it. Files are not trusted: a broken one is an error, one that asks for too much memory is refused, and a `.gltf` can only name files in its own folder.

**Placing it.** `model(..)` is a node, with `.at`, `.turn`, `.size`, `.on_click` and the rest. `camera.frame(file.bounds())` moves a camera so that all of it is seen. The cameras and lights of the file are an offer: `file.cameras()` and `file.lights()`, for a model that stands in the middle.

**Parts.** What a 3D program calls an object is a part: `.part("Lid", |part| ..)` gives you a group around its content. Place, turn and size come on top of those in the file, `.color(..)` and `.material(..)` go to all shapes in it, `.shown_rx` hides it, and nodes you add with `.child` move along, such as a sword in a hand. `.surface("Wood", color)` recolors everything that has the material of this name and keeps its pictures; `.surface_rx("Wood", signal)` follows a signal. `file.parts()` and `file.surfaces()` list the names, and a wrong name prints them.

**Movements.** `.play("Walk")` plays a movement of the file over and over. `Play::new("Walk")` takes `.once()`, `.on(playback)` to pause it, set its speed or move it to a time, and `.mix(share)`: give two movements shares that add up to 1 and animate them, and one passes over into the other. `file.clips()` lists them. Nodes, bones and shape keys move. Frames are asked for only while something moves, and a movement without an end waits while the scene is out of view.

**Labels and buttons at a place.** `.pin(pin(spot, element))` sticks any element to a node: make a `Spot::new()`, give it to the node with `.spot(spot)`, and name a place on the node with `.at(..)`. Three numbers instead of a spot are a place in the scene. The element is centered there, or moved with `.offset(x, y)` or `.above(gap)`. `.hide_behind()` hides it while something is in front, `.smaller_beyond(distance)` makes far ones smaller, and `.click_through()` lets the pointer reach the scene. It is an ordinary element, so clicks, focus and screen readers work, and moving the camera lays nothing out.

**What is read.** Meshes with normals, tangents, one set of picture coordinates per material, and colors of corners; metal and rough surfaces with pictures, normal maps, occlusion and glow; solid, cut out, see-through, two sided and unlit surfaces; PNG, JPEG and WebP pictures. `file.notes()` lists what looks different from what the file asks for, such as spot lights, coats of varnish, or pictures that should end at their edges instead of repeating. Meshes compressed with Draco or meshopt and KTX pictures are refused with an error, so export without them. Shadows of cut out leaves are those of the whole shape. A scene bends at most 1280 bones.

## Images

`mara_scene::Image` stores tightly packed, top-down, **premultiplied BGRA8** pixels packed numerically as `0xAARRGGBB` (blue in the low byte, alpha in the high byte, no row padding).

Pick the constructor that matches what you have:

- **`Image::from_straight_rgba8(width, height, bytes)`**: raw `[R, G, B, A]` bytes with unpremultiplied (straight) alpha, such as decoded PNGs, clipboard images, or canvas readbacks. Validates size with checked arithmetic, converts once into premultiplied `0xAARRGGBB` directly into the final `Arc<[u32]>`, derives `opaque` from the alpha channel, and assigns a fresh `ImageId`.
- **`Image::from_premul_bgra8(width, height, pixels)`**: an existing `Arc<[u32]>` already in premultiplied `0xAARRGGBB` layout. Validates size, shares the `Arc` without copying, derives `opaque`, and assigns a fresh `ImageId`.
- **`Image::new(id, (width, height), revision, pixels)`**: when you already manage your own `ImageId` and `revision` (for example, an image decoder or procedural texture that updates in place). `pixels` must already be tightly packed, top-down, premultiplied `0xAARRGGBB`, and `opaque` defaults to `false` unless you call `.with_opaque(true)`.

Casting raw RGBA8 bytes directly to `u32` words for `Image::new` swaps red and blue (little-endian reads `[R, G, B, A]` as `0xAABBGGRR`), while unpremultiplied `0xAARRGGBB` words keep the right hue but produce bright or dark fringes around translucent edges because renderers expect color channels already multiplied by alpha. Setting `.with_opaque(true)` on an image that contains any pixel with alpha below 255 lets renderers skip blending and corrupts the background behind it.

## Video

For calls and clips. Mara has no codec: the app decodes, wraps the decoder's buffers in a `VideoFrame` without copying them, and pushes it into a `VideoSource`. A `video(&source)` element shows the newest picture.

- `VideoFrame::nv12`, `i420`, `bgra` or `shared` check the size and every plane against its stride and refuse a frame that does not fit. `with_color` picks BT.601 or BT.709 and limited or full range, `with_rotation` turns it, `with_timestamp` lets a source refuse frames that arrive late.
- `source.push` is `Send`, never blocks on the screen and keeps one picture, not a queue. `source.stats()` counts pushed, shown, dropped and late.
- The box is 320 by 180 unless styled and never depends on the picture, so a stream that changes size moves nothing. `fit`, `radius`, `mirror` (own camera) and `placeholder` work on it; a border is drawn over the edge of the picture.
- A new picture repaints only that box. A video that is hidden, scrolled away or in a minimized window causes no work, and `source.is_visible()` lets a producer pause or ask for a smaller stream.
- `video_rx` follows a signal, for "whoever is speaking".

```rust
//! A video tile: frames pushed from a thread, a placeholder while the camera
//! is off, and a border as the speaking line.

use mara::prelude::*;
use mara::ui::{ImageFit, VideoFrame, VideoPlane, VideoSource};
use std::thread;
use std::time::Duration;

/// One gray picture, as a decoder would hand it over: NV12 planes.
pub fn frame(level: u8) -> Option<VideoFrame> {
    let (width, height) = (320, 180);
    let luma = VideoPlane::new(vec![level; 320 * 180], 320);
    let chroma = VideoPlane::new(vec![128; 320 * 90], 320);
    VideoFrame::nv12(width, height, luma, chroma).ok()
}

pub fn view(cx: Scope) -> Element {
    let camera = VideoSource::new();
    let speaking = cx.signal(false);
    let source = camera.clone();
    let off = camera.clone();

    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            video(&camera)
                .fit(ImageFit::Cover)
                .width(320.0)
                .height(180.0)
                .radius(12.0)
                .bg(Color::hex(0xe2e8f0))
                .mirror(true)
                .placeholder(column().grow(1.0).center().child("Camera off"))
                .border_rx(move || match speaking.get() {
                    true => (2.0, Color::hex(0x2fd39a)),
                    false => (2.0, Color::TRANSPARENT),
                }),
        )
        .child(button("Start camera").primary().on_click(move || {
            let producer = source.clone();
            speaking.set(true);
            thread::spawn(move || {
                // Pushing never blocks on the screen: the newest picture wins.
                for level in (40..200).step_by(4) {
                    let Some(picture) = frame(level) else { return };
                    producer.push(picture);
                    thread::sleep(Duration::from_millis(33));
                }
            });
        }))
        .child(button("Turn camera off").on_click(move || {
            speaking.set(false);
            off.clear();
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Video").size(368.0, 320.0), view)
        .run()
}
```

### How far each tier goes

The CPU tier costs about 7.5 ns per pixel shown, whatever the size of the source (one core of a Ryzen 7 5700X3D). At 30 pictures a second that is under 10 % of a core up to about 850x480 of video on screen, 20 % for 1280x720 and 45 % for 1920x1080. Full screen at 2560x1440 takes 28 ms a frame, so it tops out around 34 a second. For a few small tiles the CPU tier is fine; for a full-screen call, many tiles or 60 pictures a second use the `gpu` feature and `RenderMode::LowCpu`. `RenderMode::Auto` does not promote for video alone, only for shared textures. The Windows software rasterizer (WARP) is not an option for video.

### Textures from a hardware decoder

`VideoFrame::shared` takes a texture the GPU already holds, so nothing passes through main memory. Only the GPU tier can show it, and not inside a popup window, which is painted by the CPU renderer.

- Windows: a D3D11 NT handle of an NV12 or BGRA texture on the same adapter, synchronized by a keyed mutex, a fence, or by the producer finishing before it pushes.
- Linux: dma-buf planes (one for BGRA, two for NV12, each with its offset and stride). wgpu cannot import a multi-planar image as one, wait on a producer's sync_file or take ownership from another queue family, so the producer must have finished writing before it pushes. This path has only been tried with buffers that must be refused, never with a real decoder.

## Testing

`mara_testing::TestApp` mounts a view headless with embedded OFL test fonts, a fake clock, automatic damage verification (compares every incremental frame with `Damage::Full`), and PNG snapshots. Use `app.settle()` to run animations and near-future timers (within 5 s) until idle; it fails loudly after 600 frames or 10 s on endless animations or short intervals.

```rust
//! Headless testing with `TestApp`, queries, actions, and `assert_idle`.

use mara::prelude::*;
use mara_testing::{TestApp, role_name, test_id, text_contains};

pub fn view(cx: Scope) -> Element {
    let name = cx.signal(String::new());
    let saved = cx.signal(String::from("Unsaved"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_input(name).placeholder("Name").test_id("name-input"))
        .child(button("Save").primary().on_click(move || {
            saved.set(format!("Saved: {}", name.get_untracked()));
        }))
        .child(text_rx(saved))
}

pub fn run_headless() {
    let mut app = TestApp::builder().size(360.0, 200.0).scale(1.0).build(view);

    app.click(test_id("name-input"));
    app.type_text("Ada");
    app.click(role_name(Role::Button, "Save"));

    assert!(app.find(text_contains("Saved: Ada")).is_some());
    app.advance(500);
    app.assert_idle();
    let _dump = app.tree();
}

fn main() -> mara::Result<()> {
    run_headless();
    App::new()
        .window(Window::new("Testing").size(360.0, 200.0), view)
        .run()
}
```

**Common mistake:** importing `mara_testing::query::text` alongside `mara::prelude::*` (it collides with `mara_ui::text`), or querying ambiguous text like `"Done"` instead of `role_name(Role::Tab, "Done")`.

## Performance and memory

Inspect `Ui::stats()` (live node count, restyles, layout passes, paint passes, fragments rebuilt), `Runtime::stats()` (scopes, reactive nodes, tasks, subscriptions), `app.last_damage()`, and in renderer code `CpuRenderer::memory()` (`MemoryStats`). Keep updates narrow: bind `_rx` setters to specific nodes instead of wrapping large trees in `dynamic`, and use `virtual_list` for long lists.

```rust
//! Measuring layout, paint, reactive counts, and frame damage.

use mara::prelude::*;
use mara::reactive::Runtime;
use mara_testing::{Damage, TestApp};

pub fn view(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .padding(20.0)
        .gap(10.0)
        .child(text_rx(move || format!("Count: {}", count.get())))
        .child(
            button("Increment")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        )
}

pub fn run_headless() {
    let mut app = TestApp::builder().size(320.0, 160.0).build(view);
    app.assert_idle();

    let before_ui = app.stats();
    let before_rt = Runtime::stats();
    app.click("Increment");
    let after_ui = app.stats();
    let after_rt = Runtime::stats();

    assert_eq!(after_rt.nodes, before_rt.nodes);
    assert!(after_ui.paint_passes >= before_ui.paint_passes);
    assert_ne!(*app.last_damage(), Damage::Full);
    app.advance(500);
    app.assert_idle();
}

fn main() -> mara::Result<()> {
    run_headless();
    println!("ui: {:?}", mara::reactive::Runtime::stats());
    Ok(())
}
```

**Common mistake:** creating a `memo` or `effect` inside a frequently re-run closure without owning it in a child scope, which inflates `Runtime::stats().nodes`, or leaving an unguarded `backdrop_blur` / `filter` over an animated region, which expands damage rects to include the blur radius.

`Window::on_after_present` runs on the UI thread after a new frame is handed to the OS.
The frame may become visible on screen later. An unchanged frame or a failed submission
doesn't call the hook. This example reports startup to first submission and the p99
render-to-submit time for each batch of 100 submitted frames.

```rust
use mara::prelude::*;
use std::{cell::RefCell, time::Instant};

fn main() -> mara::Result<()> {
    let startup = Instant::now();
    let samples = RefCell::new(Vec::with_capacity(100));
    let window = Window::new("Home").on_after_present(move |frame| {
        if frame.frame_number == 1 {
            println!(
                "startup to first present: {:?}",
                frame.submitted_at - startup
            );
        }
        let mut samples = samples.borrow_mut();
        samples.push(frame.submitted_at - frame.started_at);
        if samples.len() == 100 {
            samples.sort_unstable();
            println!("p99 frame time: {:?}", samples[98]);
            samples.clear();
        }
    });
    App::new().window(window, |_| text("Home")).run()
}
```

### Export an element or a window as a picture

Enable the `export` feature. `export::element(view, UiConfig)` mounts a fresh tree offscreen and draws it with the CPU renderer at the configured logical size and scale. The returned `Image` holds premultiplied pixels. `export::png(&image)` encodes PNG bytes, and `export::clipboard_image(&image)` converts the image to straight RGBA8 for clipboard APIs.

`WindowHandle::export_picture(options, callback)` captures the next painted content frame. The callback receives the result on the UI thread. The live window keeps its size and scale. Export replays its current geometry at the requested scale, including rasterizing glyphs there. Native decorations, embedded native views and popups in separate windows are outside the content frame. Use a transparent clear color to keep uncovered pixels transparent. Backgrounds painted by the view still show.

```rust
//! Make a transparent picture from a view and save the current window as PNG.

use mara::export::{self, Options};
use mara::prelude::*;
use mara::ui::UiConfig;

pub fn thumbnail() -> Result<Image, export::Error> {
    export::element(
        |_| {
            column()
                .padding(8.0)
                .child(row().size(40.0).radius(10.0).bg(Color::hex(0x155e75)))
        },
        UiConfig {
            size: Size::new(56.0, 56.0),
            scale: 1.25,
            clear: Color::TRANSPARENT,
            ..UiConfig::default()
        },
    )
}

pub fn view(cx: Scope) -> Element {
    let status = cx.signal(String::new());
    let window = mara::try_use_window();
    let preview = match thumbnail() {
        Ok(picture) => image(picture).size(56.0),
        Err(error) => text(error.to_string()),
    };
    column()
        .padding(16.0)
        .gap(12.0)
        .child(preview)
        .child(button("Save window picture").on_click(move || {
            if let Some(window) = &window {
                window.export_picture(
                    Options {
                        scale: 1.25,
                        clear: Some(Color::TRANSPARENT),
                    },
                    move |picture| {
                        let outcome = picture
                            .and_then(|picture| export::png(&picture))
                            .map_err(|error| error.to_string())
                            .and_then(|png| {
                                std::fs::write("window.png", png).map_err(|error| error.to_string())
                            });
                        status.set(match outcome {
                            Ok(()) => "Saved window.png".into(),
                            Err(error) => error,
                        });
                    },
                );
            }
        }))
        .child(text_rx(status))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Export a picture").size(240.0, 152.0), view)
        .run()
}
```

### Pictures and memory

With the `media` feature, `picture(source)` takes a file path, encoded bytes or an `Image`, and `animated_picture(source)` plays a GIF or WebP.

**Size before pixels.** A picture without a size of its own in the layout takes its natural size, capped to the width it has. For bytes that size is read from the header when the picture is mounted. A file is not read on the UI thread: it is asked for when the picture comes into view, tells its size from the header first, and is remembered for the next time it is mounted. Until then it has a box of one pixel. A `virtual_list` can keep its row estimate for a tiny new row while the file header is pending. It uses the measured height as soon as the size is known.

**Decoding.** Pictures are decoded off the UI thread, at the size they are shown, when they are first seen. A header that lies changes nothing for long: what the decode says counts, and a picture that fails to decode shows its `.error(..)` view.

**The budget.** The capacity of the media context's cache, 32 MiB unless you say otherwise, is the budget for decoded picture pixels: `provide_image_cache(cx, bytes)`, `MediaContext::with_cache_bytes(bytes)`, or `use_media_context().set_cache_capacity_bytes(bytes)`. Under it, nothing is ever dropped. Over it, decodes that no picture holds go first, then pictures out of view give up their pixels, the one seen longest ago first. They keep their box, so nothing moves, and are decoded again when they are seen, without fading in a second time; what is still cached shows at once. While one is on its way back it shows its `.placeholder_color(..)` or `.placeholder(..)`, which then takes no room of its own. This also holds on a long page that is not virtual.

The budget is a target and not a hard limit:

- Pictures in view are never dropped, even if they alone are more.
- It is looked at when new pixels arrive or the budget changes, not on a timer, so nothing wakes an idle app. What counts as in view is where the last frame painted each picture, and "seen longest ago" is as of those looks.
- Nothing is asked for ahead of time: a picture is decoded once it is in view, not while it is only near it.
- An `Image` you made yourself, and a `.preview(..)`, belong to your app and are neither counted nor dropped.
- A picture hidden with `visible(false)` but still laid out on screen counts as in view. `show` unmounts instead.
- Animated pictures keep their frames as long as they are mounted and are not counted. Put long lists of them in a `virtual_list`.

## Build speed

Most of a rebuild after a one-line edit is the linker. Two things make it cheaper: a faster linker,
and linking less. `tools/compare build mara mara-dynamic` records the numbers below.

### The linker

On ARM64 Linux `rustc` links with GNU ld, which needs several times the work of lld for a Mara app.
Apps made by `mara-ship new` already use lld when it is installed (the `lld` package of your
distribution), and link as before when it is not: `.cargo/config.toml` names the script
`.cargo/linker.sh` as the linker.

An existing app gets the same from Mara's copy of the script, run in the app's folder:

```sh
mkdir -p .cargo
cp /path/to/mara/scripts/linker .cargo/linker.sh
chmod +x .cargo/linker.sh
```

Then add to `.cargo/config.toml`:

```toml
[target.aarch64-unknown-linux-gnu]
linker = ".cargo/linker.sh"
```

`readelf -p .comment target/debug/your-app` names `LLD` when it worked.

Other hosts:

- **x86-64 Linux:** `rustc` already links with lld, so there is nothing to do.
- **Windows (MSVC):** nothing to do. The linker is a small part of a rebuild there: a one-line edit
  took 2.35 s with `link.exe`, 2.10 s with the toolchain's own `rust-lld.exe` and 2.14 s with
  `dynamic`. The generated `.cargo/config.toml` includes the optional `rust-lld.exe` linker
  configuration as a comment if you want to enable it.
- A project made by `mara-ship new` on Windows has no `linker.sh`, also when it is later built on
  ARM64 Linux. Add it as above.

### The `dynamic` feature

With `dynamic`, Mara is built once as a shared library and a rebuild links only your code against it.
Use it while editing an app in debug builds, and switch it on from the command line, so that it never
reaches a release:

```sh
cargo run --features mara/dynamic
cargo build --features mara/dynamic
cargo test --features mara/dynamic
```

The first such build compiles the library. Leaving the flag out gives the usual, self-contained
program again. Pictures and the rest of the `media` feature work the same with it.

What does not work with it:

- **Release builds.** `cargo build --release --features mara/dynamic` stops with
  ``the `dynamic` feature of `mara` is for debug builds``. The same goes for a profile with
  `panic = "abort"`. Do not add the feature to the `mara` dependency in `Cargo.toml`, or every
  release build stops there.
- **Starting the program by hand.** `cargo run` and `cargo test` find the shared libraries, a shell
  or another tool does not. On ARM64 Linux:

  ```sh
  LD_LIBRARY_PATH="target/debug:$(rustc --print target-libdir)" target/debug/your-app
  ```

- **Handing it to someone else.** The program needs those two libraries from your build folder and
  toolchain.

It has been built and run on ARM64 Linux under X11 only, also together with `desktop` and `dev`
(not under `mara-dev run`). For Windows a debug build cross-compiled from Linux links, but has never
been run; the library there exports about 40,800 symbols of the 65,535 a DLL can have. x86-64 Linux,
macOS and Wayland are unproven, and so are `gpu`, `headless` and `webview` together with it.

### Optimized dependencies

Mara's pixel loops are very slow without optimization. New apps optimize their dependencies in debug
builds and drop their debug info to keep the build folder small. An existing app needs:

```toml
[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.dev.package]
# Only run while the app is built (macros and build helpers): optimizing them costs more
# build time than it saves.
syn = { opt-level = 0 }
proc-macro2 = { opt-level = 0 }
quote = { opt-level = 0 }
unicode-ident = { opt-level = 0 }
synstructure = { opt-level = 0 }
displaydoc = { opt-level = 0 }
yoke-derive = { opt-level = 0 }
zerofrom-derive = { opt-level = 0 }
zerovec-derive = { opt-level = 0 }
bytemuck_derive = { opt-level = 0 }
thiserror-impl = { opt-level = 0 }
wayland-scanner = { opt-level = 0 }
cc = { opt-level = 0 }
pkg-config = { opt-level = 0 }
vcpkg = { opt-level = 0 }
version_check = { opt-level = 0 }
cfg_aliases = { opt-level = 0 }
# Windows, clipboard and protocol glue. It moves messages, not pixels.
winit = { opt-level = 0 }
x11rb = { opt-level = 0 }
x11rb-protocol = { opt-level = 0 }
x11-dl = { opt-level = 0 }
wayland-client = { opt-level = 0 }
wayland-backend = { opt-level = 0 }
wayland-protocols = { opt-level = 0 }
wayland-protocols-plasma = { opt-level = 0 }
wayland-protocols-wlr = { opt-level = 0 }
smithay-client-toolkit = { opt-level = 0 }
calloop = { opt-level = 0 }
sctk-adwaita = { opt-level = 0 }
arboard = { opt-level = 0 }
wl-clipboard-rs = { opt-level = 0 }
tree_magic_mini = { opt-level = 0 }
petgraph = { opt-level = 0 }
nom = { opt-level = 0 }
rustix = { opt-level = 0 }
```

The second list is what makes the first debug build cheap: for a small counter app it needs a third
fewer instructions (1,716,680 M against 1,140,445 M, `perf stat` around a clean `cargo build` on
ARM64 Linux). Scrolling and resizing a debug build stay within 1.3 percent of the instructions they
took before. The debug program and build folder grow (18 to 24 MB, 517 to 557 MB), release builds
are not affected. Leave out any package your app does heavy work with itself.

## Desktop integration

Images on the clipboard are opt-in, because they bring in the `image` crate: enable the
`clipboard-image` feature of `mara`. Without it, clipboard image requests do nothing and say so once
on standard error.

Enable the optional `desktop` feature on `mara` to access `mara::desktop` (crate `mara-desktop`):

```toml
mara = { path = "../mara/crates/mara", features = ["desktop"] }
```

Create event channels with `event_channel(cx)` and bind handlers with `rx.on_event(cx, |ev| ...)` so OS background threads wake the UI thread through `SignalSender` without dropping events:

```text
let (tray_tx, tray_rx) = event_channel(cx);
let tray = TrayIcon::new(config, tray_tx)?;
tray_rx.on_event(cx, |ev| match ev {
    TrayEvent::Click => window.bring_to_front(),
    TrayEvent::MenuToggle { id, checked } => { /* toggle setting */ }
    _ => {}
});
```

Available modules: `TrayIcon` (menu with check items and separators, badge/overlay, tooltip, click and double click), `Notifier` (title, body, image, buttons, inline reply where supported, grouping, silent), `Taskbar` (badge, progress, flash), `SingleInstance` (with argv forwarding), `deeplink` (per-user URL schemes), `autostart`, `GlobalShortcuts` (with key-up for push-to-talk), `system_idle_time`, `prevent_display_sleep`, and `window_state` (`list_monitors`, `clamp_to_monitors`, `save_placement`, `load_placement`). See `crates/mara/examples/desktop.rs` for a complete runnable app.

Platform summary:
- **Windows:** `Shell_NotifyIconW`, WinRT Toast (`AppUserModelID`), `ITaskbarList3` + `FlashWindowEx`, named mutex + pipe, `HKCU` registry, `RegisterHotKey` (plus temporary `WH_KEYBOARD_LL` only while a push-to-talk key is held), `GetLastInputInfo`, `SetThreadExecutionState`, `EnumDisplayMonitors`.
- **Linux:** custom zero-dependency D-Bus v1 wire client for `StatusNotifierItem` + `dbusmenu`, `org.freedesktop.Notifications` (inline reply when daemon advertises `inline-reply`), `com.canonical.Unity.LauncherEntry`, `org.freedesktop.ScreenSaver`, `org.gnome.Mutter.IdleMonitor`, and `org.freedesktop.portal.GlobalShortcuts` (Wayland, compositor dependent); X11 fallback via `x11rb` for global shortcuts (with key-up and auto-repeat filtering), idle time, and RandR monitor listing; Unix socket for single instance; XDG `.desktop` files for deep links and autostart.

**Common mistake:** dropping the `TrayIcon`, `SingleInstance`, `GlobalShortcuts`, or `SleepGuard` handle immediately after creating it. Each handle owns the OS registration and tears it down on `Drop`.

The blocks below are from `crates/mara/examples/guide_desktop.rs`. `APP_ID` there is `"com.example.notes"`; use one name of your own everywhere.

### Starting with the system

```rust
/// A switch in the settings. The system keeps the answer, not the app.
fn start_with_system(cx: Scope) -> Element {
    let on = cx.signal(autostart::is_autostart_enabled(APP_ID).unwrap_or(false));
    switch(on)
        .label("Start when I sign in")
        .on_change(move |wanted| {
            let done = std::env::current_exe().map_err(Into::into).and_then(|exe| {
                autostart::set_autostart(APP_ID, "Notes", &exe, &["--in-tray"], wanted)
            });
            if let Err(error) = done {
                eprintln!("autostart: {error}");
                on.set(!wanted);
            }
        })
        .into_element()
}
```

`set_autostart(id, name, exe, arguments, on)` writes an entry for this user only: a value under `Run` in the registry on Windows, a `.desktop` file in the `autostart` folder on Linux. `is_autostart_enabled(id)` says whether the entry is there. It does not see that somebody turned the app off in the Task Manager or in the settings of the desktop. The entry holds the path of the program, so write it again after the program moved. The argument is yours: read it at the start to stay in the tray.

### Links that open the app

```rust
/// Opens `notes://tea` links, also while the app already runs.
/// `None` means that another one runs and got the link: then end this one.
fn follow_links(cx: Scope, open: impl Fn(&str) + 'static) -> Result<Option<SingleInstance>> {
    let (sender, later) = event_channel::<Vec<String>>(cx);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(only) = SingleInstance::acquire(APP_ID, &args, sender)? else {
        return Ok(None);
    };
    if !deeplink::is_scheme_registered("notes")? {
        deeplink::register_scheme("notes", "Notes", &std::env::current_exe()?)?;
    }
    let follow = move |args: Vec<String>| {
        // Anybody can write a link, so it only ever names something to show.
        if let Some(name) = args.iter().find_map(|a| a.strip_prefix("notes://")) {
            open(name);
        }
    };
    follow(args);
    later.on_event(cx, follow);
    Ok(Some(only))
}
```

The system starts the program with the whole link as an argument. With `SingleInstance` a second start hands its arguments to the first one and ends, so both ways lead to `follow`. Keep the returned handle as long as the app runs, for example with `cx.provide_context(Rc::new(only))`.

`register_scheme(scheme, name, exe)` is for this user, `unregister_scheme(scheme)` takes it back, and `is_scheme_registered(scheme)` says whether there is an entry, not whether it leads to this program. On Linux `register_scheme` also asks `xdg-mime` to make the app the default, and does not report when that fails. Browsers may add a slash at the end of a link.

**Common mistake:** doing what a link says. Every web page can send one, so let it open something, and ask before anything else.

### A tray icon that changes

```rust
/// A tray icon that follows the app.
fn tray(cx: Scope, unread: Signal<u32>, paused: Signal<bool>) -> Result<()> {
    let menu = |paused: bool| {
        vec![
            MenuItem::action("read", "Mark all as read"),
            MenuItem::Separator,
            MenuItem::check("pause", "Pause", paused),
        ]
    };
    let blue = RgbaIcon::solid(32, Color::hex(0x2563eb));
    let gray = RgbaIcon::solid(32, Color::hex(0x64748b));
    let (sender, events) = event_channel(cx);
    let icon = TrayIcon::new(
        TrayConfig {
            id: APP_ID.into(),
            title: "Notes".into(),
            tooltip: "Notes".into(),
            icon: blue.clone(),
            overlay_icon: None,
            badge: None,
            menu: menu(false),
        },
        sender,
    )?;
    events.on_event(cx, move |event| match event {
        TrayEvent::MenuClick(id) if id == "read" => {
            unread.set(0);
        }
        TrayEvent::MenuToggle { id, checked } if id == "pause" => {
            paused.set(checked);
        }
        _ => {}
    });
    // The effect owns the icon, so it stays as long as the view.
    cx.effect(move || {
        let (unread, paused) = (unread.get(), paused.get());
        let _ = icon.set_icon(if paused { gray.clone() } else { blue.clone() });
        let _ = icon.set_badge(Some(unread).filter(|n| *n > 0));
        let _ = icon.set_tooltip(&format!("Notes, {unread} unread"));
        let _ = icon.set_menu(menu(paused));
    });
    Ok(())
}
```

`set_icon`, `set_tooltip` and `set_menu` replace what was given at the start. `set_menu` takes the whole menu. A check item flips by itself when it is clicked and then sends `MenuToggle` with its new state. `set_badge(Some(n))` puts a mark for unread things on the icon and `set_overlay_icon(Some(icon))` a small picture of your own, which wins over the badge; `None` takes them away. On Linux the desktop draws the icon, and some leave out the overlay. GNOME shows tray icons only with an extension.

### The button in the taskbar

```rust
/// A number and a progress bar on the button in the taskbar.
fn taskbar(cx: Scope, hwnd: Option<isize>, unread: Signal<u32>, done: Signal<f32>) -> Result<()> {
    let bar = Rc::new(Taskbar::new("com.example.notes.desktop", hwnd)?);
    let badge = bar.clone();
    cx.effect(move || badge.set_badge(Some(unread.get())));
    cx.effect(move || match done.get() {
        share if share < 1.0 => bar.set_progress(ProgressState::Normal, share),
        _ => bar.set_progress(ProgressState::None, 0.0),
    });
    Ok(())
}
```

`Taskbar` shows a number with `set_badge`, and a bar with `set_progress(state, share)`, whose states are `Normal`, `Paused`, `Error`, `Indeterminate` and `None`. `flash(times)` and `clear_flash()` ask for attention; for that, `request_attention` on the window handle is simpler.

- **Windows** needs the native `HWND` as an `isize`. Use `window.hwnd()` on `WindowHandle`, or call `window.taskbar(desktop_id)` (with feature `desktop`) to pass it automatically on Windows and `None` on Linux. Without an `HWND`, `Taskbar::new` returns an error. The badge is a red dot with one digit, and a plus sign from ten on.
- **Linux** needs the name of the app's `.desktop` file. Only docks that know the launcher protocol of Unity show anything, and none of them says so. All states but `None` look the same there.

### The window where it was last

```rust
/// Writes down where the window is, once it has rested there for half a second.
fn remember_place(cx: Scope, file: &'static Path) {
    let window = use_window();
    let (bounds, maximized) = (window.bounds(), window.maximized());
    let mut waiting: Option<TimerHandle> = None;
    cx.effect(move || {
        let (now, maximized) = (bounds.get(), maximized.get());
        if let Some(earlier) = waiting.take() {
            earlier.cancel();
        }
        waiting = Some(cx.timeout(ms(500), move || {
            // Without a position, as on Wayland, the size is still worth keeping.
            let (x, y) = now.position.unwrap_or_default();
            let text = format_placement(&WindowPlacement {
                x,
                y,
                width: now.size.width.round() as u32,
                height: now.size.height.round() as u32,
                maximized,
            });
            if let Err(error) = std::fs::write(file, text) {
                eprintln!("window place: {error}");
            }
        }));
    });
}

/// The window as it was last, or as on the first day.
fn window(file: &Path) -> Window {
    let window = Window::new("Notes").size(760.0, 480.0);
    let text = std::fs::read_to_string(file).unwrap_or_default();
    match parse_placement(&text) {
        Some(place) => window
            .bounds(WindowBounds {
                position: Some((place.x, place.y)),
                size: Size::new(place.width as f32, place.height as f32),
            })
            .maximized(place.maximized),
        None => window,
    }
}
```

`format_placement` and `parse_placement` turn a place into one line of text and back, for a settings file of your own; `save_placement(path, &place)` and `load_placement(path)` write and read a file. What cannot be read counts as no place. `Window::bounds` keeps the size and drops a position that no screen shows, so `clamp_to_monitors` is only for windows that you place by other means.

### The window itself

`use_window()` gives the handle of the window a view is mounted in.

```rust
use mara::prelude::*;

fn home(cx: Scope) -> Element {
    let window = use_window();
    // Save this and `window.maximized()` whenever they change.
    let bounds = window.bounds();
    cx.effect(move || println!("window at {:?}", bounds.get()));
    let incoming = window.clone();
    column()
        .padding(24.0)
        .gap(8.0)
        .child(text("Come back").on_click(move || window.bring_to_front()))
        .child(text("Ring").on_click(move || incoming.request_attention(Attention::Urgent)))
}

fn main() -> mara::Result<()> {
    // As loaded from your own settings file.
    let saved = WindowBounds {
        position: Some((120, 80)),
        size: Size::new(960.0, 640.0),
    };
    App::new()
        .window(Window::new("Home").bounds(saved), home)
        .run()
}
```

`bring_to_front` is for what the user just asked for: a tray click, a notification click or a second
launch (`SingleInstance` reports every later launch, also one without arguments). The system has the
last word. Windows marks the taskbar button instead if the app has no right to the foreground, an X11
window manager applies its own rules, and Wayland only lets an app ask for attention.

`bounds` is the window's place while it is neither maximized, fullscreen nor minimized, so saving it
together with `maximized` is all that is needed (mind [its limits](#controlling-a-window)). The position is in physical desktop pixels and is
`None` on Wayland. `Window::bounds` uses a saved position only if a screen still shows the title bar.

### Non-normal windows

Overlays, docked bars, notification stacks, and desktop widgets are built by combining six
independent window blocks on `Window` (and changed at runtime on `WindowHandle`):

- `click_through(ClickThrough::Normal | All | Regions(rects))` or the `click_region(element)` helper
  to let clicks pass through transparent areas. On Windows, click regions use `SetWindowRgn`, which
  also cuts off drawing outside the regions (such as shadows and glows), so it is reported as
  `Support::Partial`. Per-pixel alpha hit testing is reported as unsupported because X11 SHAPE
  operates on rectangles and Windows swapchain/softbuffer windows do not use `UpdateLayeredWindow`.
- `focus_policy(FocusPolicy::Never)` to prevent a window from taking keyboard focus when shown or
  clicked.
- `show_in_taskbar(false)` to keep a window out of the taskbar and Alt+Tab.
- `layer(WindowLayer::Desktop | Normal | AlwaysOnTop)` to stack behind or above ordinary windows.
  `always_on_top(bool)` remains supported as before.
- `edge_reserve(EdgeReserve::top(40.0))` (or `bottom`, `left`, `right`) to reserve a strip in
  logical pixels so maximized windows keep clear of it. Uses `_NET_WM_STRUT_PARTIAL` on X11 and
  `SHAppBarMessage` on Windows, updated on monitor or scale changes. On X11, the X server removes
  strut properties on close or crash. On Windows, `ABM_REMOVE` releases the reservation on close;
  automatic shell cleanup after a crash is intended but not yet verified on a live Windows machine.
- `on_monitor(MonitorPlacement::new(Anchor::TopRight).offset(16.0, 16.0).in_work_area(true))` and
  `window.monitors()` to inspect monitor ids, `_px` physical bounds/work areas, and scales.
  "Stable" means: on Windows, the device interface path from
  `EnumDisplayDevicesW(EDD_GET_DEVICE_INTERFACE_NAME)` (falling back to slot name `\\.\DISPLAYn`,
  then `HMONITOR` hex); on X11, the RandR output name from winit (falling back to
  `pos:<x>,<y>:<w>x<h>`); on Wayland, the output name when exposed (falling back to
  `pos:<x>,<y>:<w>x<h>`). Duplicate ids are disambiguated with `#2`, `#3`, and so on.

On the handle the same blocks can be changed while the window is open:

| On `Window` | On the handle |
| --- | --- |
| `click_through(mode)` | `set_click_through(mode)` |
| `focus_policy(policy)` | `set_focus_policy(policy)` |
| `show_in_taskbar(bool)` | `set_show_in_taskbar(bool)` |
| `layer(layer)` | `set_layer(layer)` |
| `edge_reserve(reserve)` | `set_edge_reserve(Some(reserve))`, `None` gives the strip back |
| `on_monitor(placement)` | `place_on_monitor(placement)`, moves it once |

```rust,ignore
// A small player that stays on top while the switch is on.
let window = use_window();
cx.effect(move || {
    window.set_layer(if pinned.get() {
        WindowLayer::AlwaysOnTop
    } else {
        WindowLayer::Normal
    });
});
```

`monitors()` asks for the list on its first call and then follows it. `refresh_monitors()` asks again,
which is seldom needed. An element in `click_region` sets the click-through regions by itself, so do
not mix it with `set_click_through`.

Check `window.capabilities().get()` to see what the active backend supports (`Supported`, `Partial`,
or `Unsupported` with a reason). Unsupported requests log a message and update
`window.unsupported_setting()`. On Wayland, winit exposes monitor listing and a best-effort
`AlwaysOnTop` hint; everything else reports unsupported without adding a layer-shell dependency.
Normal windows open no extra X11 connections, threads, timers, or wakeups. See
`crates/mara/examples/desk.rs` for a docked bar, click-through overlay, and desktop widget built
from these blocks.

## Live reload

Mara uses **hot restart** instead of dynamic libraries. Run your app through `mara-dev`:

```text
cargo run -p mara-dev -- run -p my-app
cargo run -p mara-dev -- run -p mara --example chat
```

`mara-dev` watches source files with inotify on Linux, `ReadDirectoryChangesW` on Windows, or a polling fallback (`--poll` or `MARA_DEV_POLL=1`). Target directories, `.git`, and editor temporary files are ignored, and saves are debounced into one batch. When a source file changes, `mara-dev` rebuilds in the background while your current window stays open, starts the new process at the same position and size, and only closes the old process after the new one presents its first frame (passing focus only if the old window had it).

If a package defines a `dev` feature, `mara-dev` enables it automatically (pass `--no-dev-feature` to opt out). On `mara` itself, the `dev` feature enables `cx.keep`, `mara::tweak!`, `mara::live`, and the build error overlay. Without the `dev` feature, `cx.keep` compiles to `cx.signal`, `mara::tweak!` expands directly to its literal, `mara::live` returns the view as-is, and no `mara-dev` code or strings are linked into the binary.

```rust
//! Live reload with kept state, tweakable literals, and live views.

use mara::prelude::*;

#[derive(Clone, Debug, PartialEq)]
struct Filter {
    query: String,
    only_open: bool,
}
mara::keep_struct!(Filter { query, only_open });

pub fn view(cx: Scope) -> Element {
    let count = cx.keep("count", 0i32);
    let filter = cx.keep(
        "filter",
        Filter {
            query: String::new(),
            only_open: false,
        },
    );
    column()
        .padding(mara::tweak!(20.0))
        .gap(mara::tweak!(10.0))
        .bg_rx(move || mara::tweak!(Color::hex(0xf8fafc)))
        .child(text_rx(move || format!("Count: {}", count.get())))
        .child(
            button("Increment")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        )
        .child(text_input(cx.keep("draft", String::new())).test_id("draft"))
        .child(text_rx(move || {
            format!("Open only: {}", filter.with(|f| f.only_open))
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(
            Window::new("Live Reload").size(480.0, 320.0),
            mara::live(view),
        )
        .run()
}
```

### Keeping state across restarts
- `cx.keep("name", initial)` returns a `Signal<T>` whose value survives restarts. Built-in support covers numbers, `bool`, `char`, `String`, `SharedStr`, `Option`, `Vec`, and tuples up to 6 elements. For structs, use `mara::keep_struct!(MyStruct { field_a, field_b });`. If a type or struct shape changes between builds, `cx.keep` logs a warning and falls back to `initial`.
- Scroll offsets, focus, and non-empty `TextInput` contents marked with `.test_id(...)` carry over automatically across restarts.

### Changing values without compiling
- `mara::tweak!(literal)` supports numbers, `bool`, string literals, and `Color::hex(0xRRGGBB)`.
- Inside a reactive closure (`bg_rx`, `text_rx`, canvas) or a `mara::live(view)` view, saving a changed literal updates the running window in place within one frame without running cargo.
- Outside a reactive closure and outside `mara::live`, `mara-dev` restarts the existing binary without rebuilding so the new value still shows immediately.

### Error and crash overlay
- On a build error, the last good window stays alive and displays the first compiler error (file, line, readable plain-text body) in a dismissable overlay. The next good build clears it automatically.
- If the new build panics or exits before showing its first frame, `mara-dev` keeps the last good window open and shows the panic message in the same overlay.

### Keeping the loop fast
The workspace `[profile.dev]` uses `debug = "line-tables-only"` with `opt-level = 2` and `debug = false` for dependencies, keeping incremental rebuilds small while pixel loops stay fast. On Linux, selecting `lld` (`RUSTFLAGS="-C link-arg=-fuse-ld=lld"`) dominates the win because linking is most of a small edit: on `chat` (`--features dev`) a one-line edit dropped from **3.75 s** (default linker) to **1.10 s** (with `lld`) at load ~4.2, and `tweak!` updates in **~1.3 ms** with no compile. Handoff from finished build to new pixels takes **~50-60 ms**.

**Common mistake:** reusing the same `cx.keep` name for two live signals at once (for example inside `each` without including the item ID in the name). Only one value survives a restart per name.

## Accessibility (screen readers)

`mara-ui` always tracks roles, names, values, states, bounds, and actions for its own tests and keyboard navigation. To expose that tree to OS screen readers:

- **Windows (on by default):** `mara-platform` enables `accesskit_windows` automatically on Windows with no extra feature flag needed and zero D-Bus crates. A lightweight `WM_GETOBJECT` subclass ([access_win.rs](../crates/mara-platform/src/access_win.rs)) avoids calling `UIAutomationCore` (`UiaLookupId`) until an assistive tool requests the UIA root, and returns the initial tree synchronously on that first request so `FromHandle` never sees a placeholder pane.
- **Linux (opt-in feature):** enable `access` on `mara` to include `accesskit_unix` (AT-SPI). It stays off by default on Linux because `accesskit_unix` pulls in **+88 crates** (`zbus`, `atspi`, `async-io`) and **+5.44 MiB** debug binary size on `counter`. At rest, a zero-dependency, zero-thread `org.a11y.Status` watcher ([access_status.rs](../crates/mara-platform/src/access_status.rs)) keeps overhead at **+0 threads**, **+108 kB** anonymous memory, and **0** idle CPU until `IsEnabled` or `ScreenReaderEnabled` becomes `true`.

```toml
mara = { path = "../mara/crates/mara", features = ["access"] }
```

With `access` enabled:

- **Lazy and incremental:** nothing is converted or cached until an assistive tool connects and requests the initial tree. After that only changed nodes are sent, and deactivating drops the cached snapshot. Idle CPU stays at 0.
- **Covered semantics:** window title, focus following, text fields with caret/selection/value and `SetTextSelection`, multiline inputs, composer autocomplete popups (`aria_controls`, `aria_selected`, `aria_active_descendant`), spelling marks (`Invalid::Spelling` text runs), mentions and emoji as readable text inside `value`, virtual lists (`position_in_set`, `size_of_set`, and `ScrollToIndex` inside `mara-ui`), menus, dialogs, modal state, toasts (`Role::Status` mapped to polite live regions), disabled and hidden nodes, and actions (click, focus, set value, scroll, increment/decrement).
- **Passwords stay local:** nodes marked with `aria_secret(true)` are exposed as `Role::PasswordInput` (`IsPassword = true` on UIA) with no value, no text selection, and no child text runs.

**Common mistake:** using `text(...)` inside a secret container without `aria_secret(true)` on the field, or forgetting that AccessKit itself has no `ScrollToIndex` action (screen readers navigate mounted items via `ScrollIntoView` or container scroll actions).

## Dragging data out

Start an outgoing OS drag-and-drop operation from a pointer handler using `Event::start_drag` with a `DragRequest` carrying files, UTF-8 text, or a straight-alpha RGBA8 image (optionally with a drag preview bitmap and hotspot):

```text
row()
    .on_pointer_down(move |e| {
        let req = DragRequest::text("Dragged note").with_image(preview_img.clone());
        e.start_drag(req);
    })
    .on_drag_end(|e| {
        if e.drag_result() == Some(DragResult::Completed) {
            // drop target accepted the payload
        }
    })
```

To receive dragged text, images, or files dropped between Mara windows, attach `on_data_drop_enter`, `on_data_drop_over`, `on_data_drop_leave`, and `on_data_drop`, and read `e.data_drop()` or `e.drag_data()`. File drops from external applications continue to arrive through `on_file_drop_*`.

Platform status:
- **Linux X11:** XDND v5 source using `x11rb` (`text/uri-list`, `UTF8_STRING` / `text/plain`, `image/png` / `image/x-rgba`) with an override-redirect preview window and in-process Mara-to-Mara `LocalDrop` routing.
- **Linux Wayland:** `winit 0.30.13` only exposes `xdg_toplevel()` and does not expose `wl_seat`, `wl_data_device_manager`, or the button-press serial required by `wl_data_device.start_drag`, so external drag-out logs a one-time warning and returns `DragResult::Cancelled`.
- **Windows:** OLE `DoDragDrop` with `IDataObject` (`CF_HDROP`, `CF_UNICODETEXT`, `PNG`, `CF_DIB`), `IDropSource`, `IDragSourceHelper` preview bitmap, and an `IDropTarget` wrapper that keeps `winit`'s `CF_HDROP` file drops while adding text and image drops (for both external and Mara-to-Mara drags).

**Common mistake:** expecting `on_data_drop` to receive external OS file drops. External files arrive on `on_file_drop`; `on_data_drop` carries intra-app `DragData` payloads between Mara windows.

## Ship your app

The `mara-ship` crate (CLI + tiny `build.rs` helper) and runtime modules in `mara-desktop` cover everything between running locally and shipping a user install: project scaffolding, icons, Windows PE metadata and manifests, per-user installers, Linux packages, signed updates, crash reports, and code-signing hooks. No external resource compilers (`rc.exe`, `windres`), `dpkg-deb`, NSIS, or WiX toolchains are required.

### Start a new app

```text
mara-ship new field-notes --mara-path /path/to/mara --company "Northwind"
```

This creates a project that builds and passes its tests immediately:
- `Cargo.toml` with the workspace-recommended dev and release profiles (`debug = "line-tables-only"`, optimized dependencies, `lto = "thin"`, `panic = "abort"`, `strip = true`). Mara is not on crates.io yet, so pass `--mara-path` or `--mara-git`.
- `.cargo/config.toml` and, when made on Linux or macOS, `.cargo/linker.sh`, which links with lld on ARM64 Linux where it is installed (see [Build speed](#build-speed)).
- `mara-ship.toml` holding display name, binary name, `app_id`, version, company, description, icon path, optional deep-link scheme, update manifest settings, and optional code-signing command.
- `build.rs` calling `mara_ship::build::run()` to embed Windows resources automatically on Windows targets (and do nothing on Linux).
- `assets/icon.svg`, `src/lib.rs`, `src/main.rs`, `tests/app.rs` (a `TestApp` test asserting `app.lint().is_clean()`), and a `.gitignore` that excludes `*.key` and `update-signing.key`.

### Icons, version info, and Windows manifests

From a single `.svg` or `.png` source, `mara-ship` generates:
- **Windows:** multi-size `.ico` (`16, 24, 32, 48, 64, 128, 256` PNG frames), binary `VS_VERSIONINFO` (`CompanyName`, `FileDescription`, `FileVersion`, `InternalName`, `OriginalFilename`, `ProductName`, `ProductVersion`), and a UTF-8 XML application manifest enabling **Per-Monitor DPI v2**, **long paths**, **UTF-8 active code page**, **Common Controls v6 visual styles**, and `asInvoker` (no UAC prompt).
- **Direct COFF emission:** `mara-ship` writes `.rsrc$01` (sorted resource directory + `ADDR32NB` relocations) and `.rsrc$02` (aligned payloads) straight into a linkable `.obj` file. Both `link.exe` and `lld-link` consume it natively, so cross-building on Linux for Windows works with zero external tools.
- **Linux:** hicolor PNGs (`16` to `512`, plus `scalable/` SVG), freedesktop `.desktop` entry (including `MimeType=x-scheme-handler/...` when configured), and AppStream `.metainfo.xml`.

```text
mara-ship icon --input assets/icon.svg --out-ico dist/app.ico --out-linux-dir dist/icons --app-id dev.mara.app
mara-ship resources --config mara-ship.toml --arch x86_64 --out-res dist/app.res --out-coff dist/app.obj
mara-ship inspect-pe target/x86_64-pc-windows-msvc/release/app.exe
```

For the runtime window and taskbar icon on X11 and Windows, pass `Window::new(...).icon(WindowIcon::from_rgba(...))`.

### Installers and packages

- **Windows per-user installer (self-made stub vs MSI):** MSI requires either WiX on Windows (blocking Linux cross-builds) or hand-encoding Microsoft's compound binary OLE file and relational SQL database. Instead, `mara-ship` appends a deflate-compressed, SHA-256-verified `MARA_INST_V1` payload to the tiny `mara-setup-stub` executable. It installs under `%LOCALAPPDATA%\Programs\<Name>` without admin rights, registers the Start Menu `.lnk` shortcut (encoded directly in pure Rust), `HKCU\...\Uninstall\<app_id>`, optional deep-link scheme, and optional autostart through `mara_desktop::install`, and uninstalls cleanly with user choice to keep or remove user data. Pass `--fake-root <dir>` during automated tests to route all registrations into a temporary directory.
- **Linux:** `mara-ship linux` produces both a per-user `.tar.gz` bundle (with POSIX `install.sh` and `uninstall.sh --remove-data`) and a pure-Rust `.deb` archive (`!<arch>\n`, `debian-binary`, `control.tar.gz`, `data.tar.gz`). Plain `.tar.gz` avoids AppImage's FUSE2 runtime requirement and external `appimagetool`.

```text
mara-ship linux --config mara-ship.toml --binary target/release/app --arch x86_64 --out-dir dist/linux
mara-ship windows-installer --config mara-ship.toml --binary target/x86_64-pc-windows-msvc/release/app.exe --stub target/x86_64-pc-windows-msvc/release/mara-setup-stub.exe --out dist/app-setup.exe
```

### Signed updates (opt-in, no TLS unless requested)

Mara runs no update server and makes no background network calls on its own. Enable the optional `update` feature (`mara = { ..., features = ["update"] }` or `mara-desktop = { ..., features = ["update"] }`), which pulls in audited `ed25519-dalek` (`verify_strict`) and `sha2` crates; apps without `update` pay zero crypto compile time or binary size. An app opts in by creating an `Updater` (`mara_desktop::update`) with its own HTTPS manifest URL and embedded Ed25519 public key:

```text
mara-ship keygen --out secrets/
mara-ship sign --key secrets/update-signing.key --app dev.mara.app --version 0.2.0 --platform windows-x86_64 --url https://example.com/app-0.2.0.exe --file dist/app.exe --notes "Bug fixes" --out dist/manifest.txt
```

**Never commit `update-signing.key`** (on Unix `keygen` writes it with mode `0600`). At runtime:
1. Call `begin_launch(&state_dir, &current_exe)` at startup before opening the window. If a newly swapped update failed to reach its first frame twice in a row, it restores the backup binary and returns `LaunchStatus::RolledBack`.
2. After presenting the first frame, call `mark_first_frame(&state_dir)`.
3. Call `updater.check()` explicitly; if newer, `updater.download_in_background(info, on_progress)` streams into a `.part` file, verifies byte size and SHA-256, and returns a `StagedUpdate`.
4. Call `updater.stage_swap(&current_exe, &staged)` to back up the current binary, swap in the new one (moving the running executable aside on Windows), and arm the rollback watchdog.

HTTP goes through the small `HttpClient` trait so apps can bring their own transport with zero TLS overhead. Enable the optional `update-http` feature (`mara = { ..., features = ["update-http"] }` or `mara-desktop = { ..., features = ["update-http"] }`) to use the built-in `UreqHttpClient` backed by OS TLS (Schannel on Windows, OpenSSL on Linux). Redirects are followed manually and rejected if any hop leaves `https://`.

### Crash reports

Install the panic hook once at startup with `mara_desktop::crash::install_hook(CrashConfig::new(name, version, dir))`. It chains with any existing panic hook and writes a small readable `.txt` report containing app name, version, OS, architecture, thread, panic location/message, and backtrace (no user data, no environment variables, and home directory paths shortened to `~`). On the next launch, call `pending_reports(&dir)` to offer sending or clearing them via `dismiss_report` or `clear_reports`. POSIX fatal signals (`SIGSEGV`/`SIGABRT`) are intentionally not formatted in-handler because `Backtrace` capture is not async-signal-safe.

### Measured sizes (stripped release, Linux aarch64 / Windows x86_64)

| Artifact | Size |
| --- | --- |
| `mara-setup-stub` (Linux aarch64 / Windows x86_64 with COFF resources) | 453 KB / 283 KB |
| `counter` binary / `.tar.gz` / `.deb` / setup bundle | 7.0 MB / 3.2 MB / 3.2 MB / 3.6 MB |
| `chat` binary / `.tar.gz` / `.deb` / setup bundle | 8.3 MB / 3.8 MB / 3.8 MB / 4.1 MB |
| `mara_desktop::update` delta (no TLS, `ed25519-dalek` + `sha2`) | +64 KB (+65,544 bytes) |
| `mara_desktop::update` + `update-http` delta (`ureq` + native TLS) | +704 KB vs base (+640 KB for HTTP + TLS) |

### Code signing and SmartScreen

Configure `[signing]` in `mara-ship.toml` (or pass `--sign-cmd`):

```toml
[signing]
command = "signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 /a {file}"
```

`mara-ship windows-installer` runs this command on the app executable and again on the finished setup executable (replacing `{file}` / `{path}` with the target path). An **unsigned** Windows installer triggers Microsoft Defender SmartScreen ("Windows protected your PC" / "Unknown publisher"), requiring users to click "More info" and "Run anyway", and browsers may warn before downloading. For public Windows releases, sign with an Authenticode certificate (OV/EV certificate or Azure Trusted Signing).



## Web view

Enable the facade feature `webview` to use `webview("https://…")` or
`webview(Source::html(markup))`. The element takes normal layout styles.
Keep its `handle()` to navigate, observe `status()`, send a string to an
allowed origin, or request `clear_data()`. Use `on_event` for navigation,
titles, messages, and the result of clearing data. Windows MSVC uses the
installed WebView2 Runtime with a statically linked loader. Linux and
Windows without a usable runtime provide an **Open in browser** button.
[WebView2 distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)

A page that talks with the app, from `crates/mara/examples/guide_web_view.rs`:

```rust
pub fn view(cx: Scope) -> Element {
    let said = cx.signal(String::from("Nothing yet"));
    let shop = Origin::parse("https://shop.example.com").expect("an address");
    let page = webview("https://shop.example.com/cart")
        // Both directions: only this origin may send, and only it gets something.
        .allow_messages_from(shop.clone())
        .navigation_policy(move |to| match Origin::parse(to.url) {
            Ok(origin) if origin == shop => Decision::Allow,
            // A click on a link to elsewhere. What the page does by itself stays away.
            _ if to.user_initiated => Decision::OpenOutside,
            _ => Decision::Deny,
        })
        .permission_policy(|_, wanted| wanted == Permission::Location)
        .document_start("document.documentElement.dataset.inApp = 'yes';")
        .on_event(move |event| match event {
            WebViewEvent::Message { text, .. } => {
                said.set(text);
            }
            WebViewEvent::Failed(error) => eprintln!("page: {error}"),
            _ => {}
        });
    let handle = page.handle();
    let outside = handle.clone();
    column()
        .full()
        .child(
            row()
                .padding(12.0)
                .gap(12.0)
                .align(Align::Center)
                .child(button("Empty the cart").on_click(move || {
                    if let Err(error) = handle.post_message("empty") {
                        eprintln!("not sent: {error}");
                    }
                }))
                .child(button("Open in browser").on_click(move || {
                    if let Err(error) = outside.open_outside() {
                        eprintln!("not opened: {error}");
                    }
                }))
                .child(text_rx(said)),
        )
        .child(page.grow(1.0).min_height(0.0))
}
```

In the page, messages are strings in both directions:

```js
chrome.webview.postMessage("3 things in the cart");
chrome.webview.addEventListener("message", (e) => {
  if (e.data === "empty") emptyCart();
});
```

`post_message` returns an error while the page loads, without an embedded browser, and when the page shown is not from an allowed origin. Send the first message after `WebViewEvent::NavigationFinished` or after the page said hello. A page from `Source::html` has no such origin, so it can neither send nor receive. Messages hold at most 64 KB.

Set these on `webview(..)` while building it:

| Call | Without it | What it does |
| --- | --- | --- |
| `allow_messages_from(origin)` | nobody | lets pages of this origin send and receive; call it once for each |
| `navigation_policy(\|to\| ..)` | pages and frames load, popups do not | `Allow`, `Deny` or `OpenOutside` for each address. Other addresses than HTTP and HTTPS are always refused |
| `permission_policy(\|origin, wanted\| ..)` | all refused | `true` allows camera, microphone, location or notifications. Anything else stays refused |
| `document_start(script)` | none | runs before the scripts of every page and frame, also foreign ones |
| `allow_downloads(true)` | canceled | lets WebView2 download files |
| `dev_tools(true)` | off | developer tools and browser shortcuts, in debug builds only |
| `muted(true)` | sound | no sound from the page |
| `user_agent(text)` | that of WebView2 | how the browser calls itself |
| `zoom(factor)`, `background(color)` | 1, white | size of the page from 0.25 to 5, and the color before it is there |

`open_outside()` on the handle opens the source given last in the system browser, if the navigation policy lets it, and not the page that people have clicked their way to. All of the table is for the embedded browser on Windows. Elsewhere the element shows its button, and only `navigation_policy` has a say in what that opens.

**Common mistake:** expecting a message on Linux. `status()` tells whether there is an embedded page: `Availability::External` means there is none.

The local example runs with
`cargo run -p mara --features webview --example webview_local`.

Windows starts with a private temporary profile. Its directory is removed
when WebView2 reports that its process has released the files. A crash or
forced termination can leave temporary files. Use
`Profile::Persistent(app_data.join("web"))` for a dedicated absolute path
when the app needs sessions across restarts. Clearing data affects the
current WebView2 profile. Set permissions and message origins explicitly.
Navigation policies cover top-level pages, frames and popup attempts.
Approved, user-initiated popups open in the system browser. Web messages are
strings from an explicitly allowed HTTP(S) origin. HTML strings have an
opaque origin. Treat received strings as untrusted and keep document-start
scripts free of secrets, since they run in every document and frame.
[WebView2 security guidance](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/security)

The system browser manages its own profile, permissions and navigation. Mara
cannot report its page title, loading state, navigation events or messages,
and cannot dispose of its data. Inline HTML in the fallback uses a one-shot,
sandboxed loopback page. For an OAuth provider that supports a loopback
redirect, the app can use its own OAuth library and pass the authorization
URL to `open_in_browser`. The library owns the callback, state and PKCE.
Sign-in providers can require the external browser.
[RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html)

Click inside the Windows web view to type, edit, or use IME in the page.
Click the Mara window outside the page to return keyboard focus to Mara.
Tab at the edge of the page's tab order moves focus between the web view
and Mara controls. While the page has focus, WebView2 also reports F1
through F24, Esc, and Ctrl or Alt accelerators to Mara's keyboard handlers
when it raises its accelerator event. AltGr text input and Alt+F4 stay on
their normal system paths. The page still receives its usual input.
WebView2 reports accelerators before DOM dispatch, so a page handler's
`preventDefault()` cannot cancel the copy already sent to Mara.

On Windows, a live native child covers ordinary Mara pixels at its position.
When an in-window overlay overlaps it, Mara hides the child and uses a
snapshot of the page if capture succeeds. The snapshot is static while the
overlay is open. An OS popup can sit above the child as its own window.
Rotation and 3D projection hide the live child. Native rounded clipping uses
a pixel region. CSS effects applied by Mara to neighboring elements do not
sample the WebView2 surface.
