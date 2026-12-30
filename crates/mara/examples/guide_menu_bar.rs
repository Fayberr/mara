//! Run with: `cargo run -p mara --example guide_menu_bar`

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
