//! Pages that a swipe, a key or a button turns one at a time.

use mara::prelude::*;

const PAGES: [(&str, u32); 4] = [
    ("Morning", 0x2563eb),
    ("Noon", 0x0f766e),
    ("Evening", 0xb45309),
    ("Night", 0x6d28d9),
];

pub fn view(cx: Scope) -> Element {
    let scroll = cx.scroll_handle();
    // Any distance goes at least one page on.
    let turn = move |by: f32| scroll.scroll_by(Point::new(by, 0.0));
    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .grow(1.0)
                .overflow_x(Overflow::Scroll)
                .scroll_snap(Snap::Always)
                .scroll_handle(scroll)
                .children(PAGES.map(|(name, color)| {
                    row()
                        .width(pct(100.0))
                        .shrink(0.0)
                        .center()
                        .bg(Color::hex(color))
                        .color(Color::WHITE)
                        .snap_to(SnapAlign::Start)
                        .child(text(name).font_size(24.0))
                })),
        )
        .child(
            row()
                .justify(Justify::SpaceBetween)
                .child(button("Back").on_click(move || turn(-1.0)))
                .child(button("Next").on_click(move || turn(1.0))),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Pages").size(360.0, 240.0), view)
        .run()
}
