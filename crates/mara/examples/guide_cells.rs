//! A table whose columns are as wide as their content.

use mara::prelude::*;

pub fn view(_cx: Scope) -> Element {
    let line = Color::hex(0xcbd5e1);
    let cell = |content: &'static str| text(content).padding((6.0, 12.0));
    let amount = |content| cell(content).text_align(TextAlign::End).tabular_nums(true);
    let entry = |what, place, price| {
        cell_row()
            .child(cell(what))
            .child(cell(place))
            .child(amount(price))
    };
    let table = cell_table()
        .shrink(0.0)
        .cell_lines(1.0, line)
        .align(Align::Center)
        // The first two take what their content needs, the first not more than
        // 180. The last one gets the rest. Without this line all share it.
        .grid_columns([track_up_to(180.0), auto().into(), fr(1.0).into()])
        .child(
            header_row()
                .sticky_top(0.0)
                .bg(Color::hex(0xe2e8f0))
                .bold()
                .child(cell("What"))
                .child(cell("Where"))
                .child(amount("Price")),
        )
        .child(
            cell_row()
                .child(cell("Train to the coast and back"))
                // Stands beside the next row as well.
                .child(cell("Station").grid_row(grid_span(2)))
                .child(amount("48.00")),
        )
        .child(cell_row().child(cell("Seat")).child(amount("5.50")))
        .child(entry("Lunch", "Harbour", "17.20"))
        .child(entry("Museum", "Old town", "12.00"))
        .child(
            cell_row()
                .bg(Color::hex(0xf1f5f9))
                .child(cell("Together").grid_column(grid_span(2)))
                .child(amount("82.70")),
        );
    column().full().padding(16.0).child(
        column()
            .max_height(200.0)
            .overflow_y(Overflow::Scroll)
            .child(table),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Travel costs").size(420.0, 260.0), view)
        .run()
}
