//! Calculated sizes, sizes by content, and views that depend on their room.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let bar = |label: &'static str| {
        row()
            .padding((6.0, 10.0))
            .radius(6.0)
            .bg(Color::hex(0xdbeafe))
            .child(text(label).text_wrap(false))
    };
    column()
        .full()
        .padding(16.0)
        .gap(8.0)
        // All of the parent but 48 px.
        .child(bar("100 percent minus 48").width(pct(100.0) - 48.0))
        // Half of the parent, but never under 220 px or over 320 px.
        .child(bar("Between 220 and 320").width(pct(50.0).clamp(220.0, 320.0)))
        // As wide as the text, though a column stretches its children.
        .child(bar("Fits its text").width(fit_content()))
        // 40 px, unless the text needs more.
        .child(bar("Never cut off").width(40.0).min_width(max_content()))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Sizes").size(520.0, 200.0), view)
        .run()
}
