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
