//! Run with: `cargo run -p mara --example guide_tree`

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
