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
