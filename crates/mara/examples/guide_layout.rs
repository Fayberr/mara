//! Flex, grid, stack, sizing units, and scrolling.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(text("Workspace").bold())
                .child(spacer())
                .child(badge("v0.1")),
        )
        .child(
            grid()
                .grid_columns([pct(25.0), fr(1.0), fr(1.0)])
                .gap(8.0)
                .child(
                    column()
                        .padding(12.0)
                        .radius(8.0)
                        .bg(Color::hex(0xe2e8f0))
                        .child("Sidebar"),
                )
                .child(
                    column()
                        .grid_column(grid_span(2))
                        .padding(12.0)
                        .radius(8.0)
                        .bg(Color::hex(0xdbeafe))
                        .child("Main area spanning two columns"),
                ),
        )
        .child(
            stack()
                .height(64.0)
                .radius(8.0)
                .bg(Color::hex(0xf1f5f9))
                .center()
                .child(text("Centered in stack"))
                .child(
                    text("Corner")
                        .absolute()
                        .top(6.0)
                        .right(8.0)
                        .font_size(11.0),
                ),
        )
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .padding(8.0)
                .gap(4.0)
                .bg(Color::hex(0xf8fafc))
                .children((1..=20).map(|i| format!("Row {i}"))),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Layout").size(520.0, 420.0), view)
        .run()
}
