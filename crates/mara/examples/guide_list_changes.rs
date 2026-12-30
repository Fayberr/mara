//! A long list that is told what changed, so one new or edited row costs one row.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let messages = cx.list_signal(
        (0..20_000)
            .map(|id| (id, format!("Message {id}")))
            .collect(),
    );
    let chat = virtual_list(
        messages,
        24.0,
        |message| message.0,
        |_, message| text_rx(move || message.with(|m| m.1.clone())),
    );
    column()
        .full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(button("Add").small().on_click(move || {
                    let id = messages.len();
                    messages.push((id, format!("Message {id}")));
                }))
                .child(button("Edit first").small().on_click(move || {
                    messages.update_at(0, |m| m.1.push('!'));
                })),
        )
        .child(chat.grow(1.0))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("List changes").size(420.0, 480.0), view)
        .run()
}
