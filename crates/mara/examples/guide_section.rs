//! Run with: `cargo run -p mara --example guide_section`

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
