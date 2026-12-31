//! A wall of tiles without holes, and tags that pile up from the bottom.

use mara::prelude::*;

const TAGS: [&str; 7] = [
    "sea",
    "mountains",
    "winter",
    "city",
    "at night",
    "people",
    "food",
];

pub fn view(_cx: Scope) -> Element {
    let wall = grid()
        .grid_columns(4)
        .grid_auto_rows([48.0])
        .gap(6.0)
        // Small tiles move up into the holes that wide ones leave.
        .grid_dense(true)
        .children((0..24_usize).map(|i| {
            row()
                .grid_column(grid_span([3, 2, 1, 1][i % 4]))
                .radius(6.0)
                .center()
                .bg(Color::oklch(0.8, 0.09, i as f32 * 40.0))
                .child(format!("{}", i + 1))
        }));
    let tags = row()
        // The first line is the lowest one.
        .wrap_reverse(true)
        .gap(6.0)
        .children(TAGS.map(|tag| {
            text(tag)
                .padding((2.0, 8.0))
                .radius(8.0)
                .bg(Color::hex(0xe2e8f0))
        }));
    column()
        .full()
        .padding(12.0)
        .gap(12.0)
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                // At its end, whatever is around it stays where it is.
                .contain_scroll(true)
                .test_id("wall")
                .child(wall.shrink(0.0)),
        )
        .child(tags)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Wall").size(260.0, 320.0), view)
        .run()
}
