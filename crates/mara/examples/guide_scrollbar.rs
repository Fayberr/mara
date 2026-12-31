//! A list whose scrollbar has its own look and its own room.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let bar = ScrollbarStyle::new()
        .thickness(6.0)
        .hover_thickness(8.0)
        .inset(3.0)
        .color(Color::hex(0x94a3b8))
        .hover_color(Color::hex(0x475569))
        .track(Color::hex(0xf1f5f9))
        .always(true);
    column().full().padding(16.0).child(
        column()
            .grow(1.0)
            .min_height(0.0)
            .border(1.0, Color::hex(0xcbd5e1))
            .radius(10.0)
            .overflow_y(Overflow::Scroll)
            .scrollbar_style(bar)
            // Rows end where the scrollbar begins.
            .scrollbar_gutter(true)
            .children((1..=40).map(|n| {
                row()
                    .shrink(0.0)
                    .padding((6.0, 12.0))
                    .justify(Justify::SpaceBetween)
                    .child(format!("Measurement {n}"))
                    .child(format!("{} ms", 10 + n * 7 % 23))
            })),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Scrollbar").size(320.0, 260.0), view)
        .run()
}
