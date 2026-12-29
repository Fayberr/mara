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
