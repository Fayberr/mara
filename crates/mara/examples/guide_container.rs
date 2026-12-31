//! Content that depends on the room its container has.

use mara::prelude::*;

fn card(title: &'static str) -> Element {
    by_width(move |width| {
        let wide = move || width.get() >= 260.0;
        row()
            .gap_rx(move || if wide() { 16.0 } else { 6.0 })
            .align(Align::Center)
            .child(row().size(32.0).radius(8.0).bg(Color::hex(0x2563eb)))
            .child(text(title).grow(1.0))
            // Only where there is room for it.
            .child(show(wide, |_| text("Updated today").text_wrap(false)))
    })
    .padding(12.0)
    .radius(10.0)
    .bg(Color::hex(0xf1f5f9))
}

pub fn view(_cx: Scope) -> Element {
    row()
        .full()
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .child(card("Plenty of room").grow(1.0))
        .child(card("Little room").width(180.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Containers").size(560.0, 120.0), view)
        .run()
}
