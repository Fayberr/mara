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
