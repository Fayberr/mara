//! Keyed dynamic lists with `each` and large lists with `virtual_list`.

use mara::prelude::*;

#[derive(Clone, PartialEq)]
struct Task {
    id: u32,
    title: String,
    done: bool,
}

fn task_row(_cx: Scope, item: Signal<Task>, tasks: Signal<Vec<Task>>) -> Element {
    let id = item.with_untracked(|t| t.id);
    row()
        .padding((6.0, 10.0))
        .gap(8.0)
        .align(Align::Center)
        .radius(6.0)
        .bg(Color::hex(0xf8fafc))
        .child(text_rx(move || {
            item.with(|t| if t.done { "[x]" } else { "[ ]" })
        }))
        .child(text_rx(move || item.with(|t| t.title.clone())).grow(1.0))
        .child(button("Toggle").small().on_click(move || {
            tasks.update(|list| {
                if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                    t.done = !t.done;
                }
            });
        }))
}

pub fn view(cx: Scope) -> Element {
    let tasks = cx.signal(vec![
        Task {
            id: 1,
            title: "Write docs".into(),
            done: false,
        },
        Task {
            id: 2,
            title: "Run checks".into(),
            done: true,
        },
    ]);
    let big_items = cx.signal(
        (0..10_000)
            .map(|i| format!("Item #{i}"))
            .collect::<Vec<_>>(),
    );
    let scroll = cx.scroll_handle();

    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(text("Small keyed list (each)").bold())
        .child(column().gap(6.0).child(each(
            tasks,
            |t| t.id,
            move |rcx, item| task_row(rcx, item, tasks),
        )))
        .child(divider())
        .child(
            row()
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(text("Large list (virtual_list)").bold())
                .child(
                    button("Jump to #500")
                        .small()
                        .on_click(move || scroll.scroll_to_index(500)),
                ),
        )
        .child(
            virtual_list(
                big_items,
                32.0,
                |name| name.clone(),
                |_, name| {
                    row()
                        .height(32.0)
                        .padding_x(10.0)
                        .align(Align::Center)
                        .child(text_rx(name))
                },
            )
            .grow(1.0)
            .min_height(0.0)
            .scroll_handle(scroll),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Lists").size(500.0, 440.0), view)
        .run()
}
