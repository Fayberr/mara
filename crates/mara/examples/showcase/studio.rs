mod editor;

use std::collections::{HashMap, HashSet};

use mara::prelude::*;
use mara::widgets::{PaneSize, TreeData, menu_bar, pane, split_column, split_row, tree, tree_data};

use crate::style::*;

/// The open file, shown in the editor when the page is first visited.
const SAMPLE: &str = include_str!("studio/sample.rs.txt");

/// The generated readings under `fixtures/generated`, which is where the thousands live.
const GENERATED: u32 = 3;
const FIRST_GENERATED: u32 = 1000;
const GENERATED_FILES: u32 = 10_000;

/// Folders as (id, parent, name). A parent comes before its folders.
const FOLDERS: [(u32, Option<u32>, &str); 8] = [
    (0, None, "src"),
    (1, Some(0), "capture"),
    (2, Some(0), "export"),
    (4, None, "config"),
    (5, None, "docs"),
    (6, None, "tests"),
    (7, None, "fixtures"),
    (GENERATED, Some(7), "generated"),
];

/// Files as (id, parent, name).
const FILES: [(u32, Option<u32>, &str); 26] = [
    (10, Some(0), "main.rs"),
    (11, Some(0), "tides.rs"),
    (12, Some(0), "station.rs"),
    (13, Some(0), "forecast.rs"),
    (14, Some(0), "harmonics.rs"),
    (15, Some(0), "datum.rs"),
    (16, Some(0), "units.rs"),
    (20, Some(1), "gauge.rs"),
    (21, Some(1), "buoy.rs"),
    (22, Some(1), "radar.rs"),
    (30, Some(2), "chart.rs"),
    (31, Some(2), "almanac.rs"),
    (32, Some(2), "csv.rs"),
    (40, Some(4), "stations.toml"),
    (41, Some(4), "datum.toml"),
    (42, Some(4), "logging.toml"),
    (50, Some(5), "overview.md"),
    (51, Some(5), "chart-datum.md"),
    (52, Some(5), "field-guide.md"),
    (60, Some(6), "reduce.rs"),
    (61, Some(6), "forecast.rs"),
    (62, Some(6), "archive.rs"),
    (70, Some(7), "north-pier.csv"),
    (71, Some(7), "outer-reef.csv"),
    (80, None, "Cargo.toml"),
    (81, None, "README.md"),
];

#[derive(Clone, PartialEq)]
struct File {
    id: u32,
    name: String,
    folder: bool,
}

#[derive(Clone, Copy)]
pub struct Studio {
    files: TreeData<File, u32>,
    selected: Signal<HashSet<u32>>,
    tabs: Signal<Vec<u32>>,
    current: Signal<u32>,
    doc: Signal<Document>,
    edits: Signal<HashMap<u32, Document>>,
    horizontal: Signal<Vec<PaneSize>>,
    vertical: Signal<Vec<PaneSize>>,
    hide_terminal: Signal<bool>,
    terminal: Signal<Vec<String>>,
    prompt: Signal<String>,
}

impl Studio {
    pub fn new(cx: Scope) -> Self {
        let files = tree_data(cx, |f: &File| f.id);
        let entry = |id, name: &str, folder| File {
            id,
            name: name.to_owned(),
            folder,
        };
        for (id, parent, name) in FOLDERS {
            if id == GENERATED {
                files.add_later(parent.as_ref(), entry(id, name, true));
            } else {
                files.add(parent.as_ref(), entry(id, name, true));
            }
        }
        for (id, parent, name) in FILES {
            files.add(parent.as_ref(), entry(id, name, false));
        }
        files.open(&0);
        Self {
            files,
            selected: cx.signal(HashSet::from([11])),
            tabs: cx.signal(vec![11, 12]),
            current: cx.signal(11),
            doc: cx.signal(Document::from(SAMPLE.trim_end())),
            edits: cx.signal(HashMap::new()),
            horizontal: cx.signal(vec![PaneSize::Px(195.0), PaneSize::Share(1.0)]),
            vertical: cx.signal(vec![PaneSize::Share(1.0), PaneSize::Px(154.0)]),
            hide_terminal: cx.signal(false),
            terminal: cx.signal(vec![
                "Tidebook workspace ready".into(),
                "$ check".into(),
                "3 station fixtures loaded · 0 diagnostics".into(),
            ]),
            prompt: cx.signal(String::new()),
        }
    }

    fn open(self, id: u32) {
        let previous = self.current.get_untracked();
        if previous == id || self.files.get(&id).is_none_or(|f| f.folder) {
            return;
        }
        self.edits.update(|docs| {
            docs.insert(previous, self.doc.get_untracked());
        });
        let name = self.name(id);
        let doc = self.edits.with_untracked(|docs| docs.get(&id).cloned()).unwrap_or_else(|| {
            if id == 11 { Document::from(SAMPLE.trim_end()) }
            else { Document::from(format!("// {name}\n// Port Meridian observation pipeline\n\npub fn station_name() -> &'static str {{\n    \"North pier\"\n}}\n")) }
        });
        self.doc.set(doc);
        self.tabs.update(|tabs| {
            if !tabs.contains(&id) {
                tabs.push(id);
            }
        });
        self.current.set(id);
        self.selected.set(HashSet::from([id]));
    }

    fn close(self, id: u32) {
        let next = self
            .tabs
            .with_untracked(|tabs| tabs.iter().copied().find(|&open| open != id));
        if let Some(next) = next {
            if self.current.get_untracked() == id {
                self.open(next);
            }
            self.tabs.update(|tabs| tabs.retain(|&open| open != id));
        }
    }

    fn name(self, id: u32) -> String {
        self.files
            .get(&id)
            .map_or_else(|| "Untitled".into(), |f| f.name)
    }

    fn path(self, id: u32) -> String {
        self.files.parent(&id).map_or_else(
            || self.name(id),
            |parent| format!("{}/{}", self.name(parent), self.name(id)),
        )
    }

    fn command(self, input: &str) {
        let input = input.trim();
        if input.is_empty() {
            return;
        }
        self.terminal.update(|log| {
            if input == "clear" {
                log.clear();
                return;
            }
            log.push(format!("$ {input}"));
            log.push(match input {
                "check" => "3 station fixtures loaded · 0 diagnostics".to_owned(),
                "help" => "Available commands: check, status, clear".to_owned(),
                "status" => format!(
                    "Editing {} · {} open files",
                    self.name(self.current.get_untracked()),
                    self.tabs.with_untracked(Vec::len)
                ),
                _ => format!("Unknown command: {input}. Type help to see available commands."),
            });
            if log.len() > 40 {
                log.drain(..log.len() - 40);
            }
        });
        self.prompt.set(String::new());
    }
}

fn generated() -> impl Iterator<Item = File> {
    (0..GENERATED_FILES).map(|n| File {
        id: FIRST_GENERATED + n,
        name: format!("reading-{:05}.csv", n + 1),
        folder: false,
    })
}

pub fn view(cx: Scope, studio: Studio, toasts: Toasts) -> Element {
    let explorer = column()
        .grow(1.0)
        .min_height(0.0)
        .bg_rx(tone(|p| p.surface))
        .child(
            row()
                .height(40.0)
                .shrink(0.0)
                .padding_x(12.0)
                .align(Align::Center)
                .child(kicker("EXPLORER").grow(1.0))
                .child(muted("10,000 files").font_size(10.0)),
        )
        .child(files(studio));
    let editor = split_column()
        .grab(26.0)
        .sizes(studio.vertical)
        .pane(
            pane(editor::view(cx, studio))
                .share(1.0)
                .min(180.0)
                .label("Editor"),
        )
        .pane(
            pane(terminal(cx, studio))
                .size(154.0)
                .min(92.0)
                .collapsible(studio.hide_terminal)
                .label("Terminal"),
        )
        .grow(1.0)
        .min_height(0.0);
    let workbench = split_row()
        .grab(26.0)
        .sizes(studio.horizontal)
        .pane(
            pane(explorer)
                .size(195.0)
                .min(145.0)
                .max(340.0)
                .label("Explorer"),
        )
        .pane(pane(editor).share(1.0).min(380.0).label("Workspace"))
        .grow(1.0)
        .min_height(0.0);
    let view = column()
        .grow(1.0)
        .min_height(0.0)
        .min_width(0.0)
        .child(workbench)
        .child(
            row()
                .height(28.0)
                .shrink(0.0)
                .padding_x(10.0)
                .gap(15.0)
                .align(Align::Center)
                .font_size(11.0)
                .bg_rx(tone(|p| p.surface))
                .child(glyph(
                    "M5 5V15Q5 20 9 20H19 M5 10H15L19 6",
                    14.0,
                    tone(|p| p.accent_text),
                ))
                .child(text("main"))
                .child(
                    text_rx(move || {
                        format!("{} lines", studio.doc.with(|d| d.text().lines().count()))
                    })
                    .grow(1.0),
                )
                .child(muted("Rust"))
                .child(muted("UTF-8"))
                .child(muted("Spaces: 4")),
        );
    column().grow(1.0).min_width(0.0).min_height(0.0).child(
        menu_bar()
            .menu(
                "File",
                menu_items()
                    .item(menu_item("Save").shortcut("Ctrl+S").on_select(move || {
                        toasts.show(
                            toast(format!(
                                "Saved {}",
                                studio.name(studio.current.get_untracked())
                            ))
                            .success(),
                        );
                    }))
                    .item(
                        menu_item("Close tab")
                            .shortcut("Ctrl+W")
                            .on_select(move || studio.close(studio.current.get_untracked())),
                    ),
            )
            .menu(
                "View",
                menu_items()
                    .item(
                        menu_item("Toggle terminal")
                            .shortcut("Ctrl+J")
                            .on_select(move || studio.hide_terminal.update(|v| *v = !*v)),
                    )
                    .item(
                        menu_item("Reveal active file").on_select(move || {
                            studio.files.reveal(&studio.current.get_untracked())
                        }),
                    ),
            )
            .menu(
                "Run",
                menu_items().item(
                    menu_item("Check workspace")
                        .shortcut("Ctrl+Enter")
                        .on_select(move || {
                            studio.hide_terminal.set(false);
                            studio.command("check");
                        }),
                ),
            )
            .content(view)
            .grow(1.0)
            .min_height(0.0),
    )
}

fn files(studio: Studio) -> Element {
    tree(studio.files, |f| f.name.clone())
        .label("Project files")
        .row_height(26.0)
        .guides(true)
        .selection(studio.selected)
        .item_view(move |_, file| {
            let data = file.get_untracked();
            let id = data.id;
            let name = data.name;
            let accent = tone(|p| p.accent_text);
            let ink = tone(|p| p.text_muted);
            let entry = row()
                .gap(6.0)
                .height(25.0)
                .align(Align::Center)
                .min_width(0.0)
                .child(glyph(
                    if data.folder {
                        "M3 6H10L12 8H21V19H3Z"
                    } else {
                        "M5 3H14L19 8V21H5Z M14 3V8H19"
                    },
                    14.0,
                    move || if data.folder { accent() } else { ink() },
                ))
                .child(text(name).font_size(12.0).ellipsis(true).min_width(0.0));
            if data.folder {
                entry
            } else {
                context_menu(entry)
                    .item(menu_item("Open file").on_select(move || studio.open(id)))
                    .item(
                        menu_item("Copy path")
                            .on_select(move || mara::ui::copy_to_clipboard(studio.path(id))),
                    )
                    .into_element()
            }
        })
        .on_activate(move |id| studio.open(id))
        .on_load(move |id| {
            if id == GENERATED {
                studio.files.load(&id, generated());
            }
        })
        .can_drop(|from, _, _| *from >= 10)
        .on_move(move |from, to, place| studio.files.move_to(&from, &to, place))
        .test_id("studio-tree")
        .border(0.0, Color::TRANSPARENT)
        .radius(0.0)
        .bg(Color::TRANSPARENT)
        .grow(1.0)
        .min_height(0.0)
        .into_element()
}

fn terminal(cx: Scope, studio: Studio) -> Element {
    let tail = cx.scroll_handle();
    column()
        .grow(1.0)
        .min_height(0.0)
        .bg_rx(tone(|p| p.surface))
        .child(
            row()
                .height(30.0)
                .shrink(0.0)
                .align(Align::Center)
                .gap(8.0)
                .padding_x(12.0)
                .child(kicker("TERMINAL").grow(1.0))
                .child(
                    action("Hide terminal", CLOSE, move || {
                        studio.hide_terminal.set(true)
                    })
                    .size(26.0),
                ),
        )
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .scroll_handle(tail)
                .stick_to_end(true)
                .padding_x(12.0)
                .gap(2.0)
                .selectable()
                .child(dynamic(move |_| {
                    column()
                        .gap(3.0)
                        .children(studio.terminal.get().into_iter().map(|line| {
                            let command = line.starts_with('$');
                            text(line)
                                .font_family("JetBrains Mono")
                                .font_size(11.0)
                                .color_rx(tone(if command {
                                    |p| p.accent_text
                                } else {
                                    |p| p.text_secondary
                                }))
                        }))
                })),
        )
        .child(
            row().shrink(0.0).padding((8.0, 12.0, 12.0, 12.0)).child(
                text_input(studio.prompt)
                    .placeholder("Type a command")
                    .test_id("studio-terminal")
                    .font_family("JetBrains Mono")
                    .font_size(11.0)
                    .grow(1.0)
                    .on_submit(move |input| {
                        studio.command(input);
                        tail.jump_to_end();
                    }),
            ),
        )
}
