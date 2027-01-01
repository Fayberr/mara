//! Dialogs for files. Only the names are shown, nothing is opened, read or written.

use crate::session::*;
use crate::win;
use mara::prelude::*;
use std::path::PathBuf;
use std::time::Instant;

fn names(paths: &[PathBuf]) -> String {
    let name = |p: &PathBuf| match p.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => p.display().to_string(),
    };
    paths.iter().map(name).collect::<Vec<_>>().join(", ")
}

#[derive(Clone, Copy)]
enum Kind {
    One,
    Several,
    Folder,
    Save,
    Cancel,
}

const KINDS: [(Kind, &str, &str, &str); 5] = [
    (Kind::One, "one", "Open one file", "One file was chosen"),
    (
        Kind::Several,
        "several",
        "Open several files",
        "Several files were chosen at once",
    ),
    (
        Kind::Folder,
        "folder",
        "Choose a folder",
        "A folder was chosen",
    ),
    (
        Kind::Save,
        "save",
        "Save as",
        "A name for saving was chosen",
    ),
    (
        Kind::Cancel,
        "cancel",
        "Open, then cancel",
        "Cancel in the dialog chooses nothing",
    ),
];

pub fn page(cx: Scope, probe: Probe) -> Element {
    for (_, key, _, label) in KINDS {
        probe.expect(key, label);
    }
    probe.expect("field", "The file field takes a file");
    probe.expect("over", "The dialogs open in the middle of this window");
    probe.expect("waits", "This window cannot be used meanwhile");
    let busy = cx.signal(false);
    let chosen = cx.signal(None::<String>);
    let mut seen = false;
    watch(cx, 100, move || {
        let dialog = win::window(TITLE).and_then(win::dialog_over);
        // Only where it opens counts: afterwards it may be pulled elsewhere.
        if std::mem::replace(&mut seen, dialog.is_some()) {
            return;
        }
        if let Some(dialog) = dialog {
            let (x, y) = dialog.off;
            let good = dialog.at_edge || (x.abs() <= 2 && y.abs() <= 2);
            let words = match dialog.at_edge {
                true => "as far as the screen has room",
                false => "",
            };
            let off = format!("{x} and {y} pixels from the middle");
            probe.judge("over", good, if good { words.into() } else { off });
            probe.judge("waits", dialog.waits, "");
        }
    });
    let ask = move |kind: Kind, key: &'static str, into: Signal<Option<String>>| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        cx.spawn(async move {
            let begun = Instant::now();
            let dialog = FileDialog::new().title("Mara desktop check");
            let paths = match kind {
                Kind::One | Kind::Cancel => dialog.pick_file().await.into_iter().collect(),
                Kind::Several => dialog.pick_files().await,
                Kind::Folder => dialog.pick_folder().await.into_iter().collect(),
                Kind::Save => {
                    let dialog = dialog.file_name("Example.txt").filter("Text", ["txt"]);
                    dialog.save_file().await.into_iter().collect()
                }
            };
            busy.set(false);
            let full = paths.iter().all(|p: &PathBuf| p.is_absolute());
            let took = format!(
                "{} chosen, open for {:.1} s",
                paths.len(),
                begun.elapsed().as_secs_f32()
            );
            probe.event(format!("{key}: {took}"));
            let good = match kind {
                Kind::Cancel => paths.is_empty(),
                Kind::Several => paths.len() > 1,
                _ => paths.len() == 1,
            } && full;
            if paths.is_empty() && !good {
                // Canceled by choice. The step stays open.
                return;
            }
            into.set(Some(match paths.is_empty() {
                true => "Nothing chosen".into(),
                false => names(&paths),
            }));
            let expected = match kind {
                Kind::Cancel => "nothing should have been chosen",
                Kind::Several => "only one was chosen, please mark at least two",
                _ => "one full path was expected",
            };
            probe.judge(
                key,
                good,
                if good { String::new() } else { expected.into() },
            );
        });
    };
    let buttons = KINDS.map(|(kind, key, label, _)| {
        button(label)
            .disabled_rx(busy)
            .on_click(move || ask(kind, key, chosen))
    });
    let field = cx.signal(None::<String>);
    let edge = tone(|p| p.border_control);
    let file_field = row()
        .align(Align::Center)
        .gap(12.0)
        .padding(4.0)
        .max_width(420.0)
        .radius(10.0)
        .bg_rx(tone(|p| p.surface))
        .border_rx(move || (1.0, edge()))
        .child(
            button("Choose file")
                .disabled_rx(busy)
                .on_click(move || ask(Kind::One, "field", field)),
        )
        .child(
            hint_rx(move || field.get().unwrap_or_else(|| "No file chosen".into()))
                .grow(1.0)
                .min_width(0.0)
                .max_lines(1)
                .ellipsis(true),
        );
    column()
        .gap(16.0)
        .child(line().children(buttons))
        .child(show(
            move || chosen.with(Option::is_some),
            move |_| {
                panel().child(hint("You chose")).child(
                    text_rx(move || chosen.get().unwrap_or_default())
                        .font_size_rx(sized(|t| t.text.body))
                        .max_lines(4)
                        .ellipsis(true),
                )
            },
        ))
        .child(words("And a file field, as in a form:"))
        .child(file_field)
}
