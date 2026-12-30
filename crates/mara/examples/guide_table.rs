use mara::prelude::*;
use mara::widgets::{SelectMode, SortDirection, table, table_column};
use std::collections::HashSet;

#[derive(Clone, PartialEq)]
struct Track {
    id: u32,
    title: String,
    seconds: u32,
}

pub fn view(cx: Scope) -> Element {
    // Only the rows in view exist, so a long list costs what a short one does.
    let tracks = cx.list_signal(
        (0..100_000)
            .map(|id| Track {
                id,
                title: format!("Track {id}"),
                seconds: 60 + id * 7 % 240,
            })
            .collect::<Vec<_>>(),
    );
    let selected = cx.signal(HashSet::new());
    let list = table(tracks, |track| track.id)
        .column(table_column("Title", |_, track: Signal<Track>| {
            text_rx(move || track.with(|t| t.title.clone()))
        }))
        .column(
            table_column("Length", |_, track: Signal<Track>| {
                text_rx(move || track.with(|t| format!("{}:{:02}", t.seconds / 60, t.seconds % 60)))
            })
            .width(90.0)
            .justify(Justify::End)
            .sortable(true),
        )
        .select_mode(SelectMode::Multiple)
        .selection(selected)
        // The table shows the arrow. The order of the rows is yours.
        .on_sort(move |_, direction| {
            tracks.update(|rows| {
                rows.sort_by_key(|t| t.seconds);
                if direction == SortDirection::Descending {
                    rows.reverse();
                }
            })
        })
        .height(240.0);

    column()
        .padding(12.0)
        .gap(8.0)
        .child(list)
        .child(text_rx(move || {
            format!("{} selected", selected.with(HashSet::len))
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Table").size(420.0, 320.0), view)
        .run()
}
