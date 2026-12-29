use mara::prelude::*;

fn counter(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .gap(12.0)
        .padding(24.0)
        .child(text_rx(move || format!("Count: {}", count.get())))
        .child(
            button("Add one")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        )
}

#[cfg(test)]
#[path = "../tests/budget/counter.rs"]
mod budget;

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Counter").size(480.0, 320.0), counter)
        .run()
}
