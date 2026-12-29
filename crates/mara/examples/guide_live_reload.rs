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
