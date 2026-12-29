//! The window handle, as shown in the guide.

use mara::prelude::*;

fn home(cx: Scope) -> Element {
    let window = use_window();
    // Save this and `window.maximized()` whenever they change.
    let bounds = window.bounds();
    cx.effect(move || println!("window at {:?}", bounds.get()));
    let incoming = window.clone();
    column()
        .padding(24.0)
        .gap(8.0)
        .child(text("Come back").on_click(move || window.bring_to_front()))
        .child(text("Ring").on_click(move || incoming.request_attention(Attention::Urgent)))
}

fn main() -> mara::Result<()> {
    // As loaded from your own settings file.
    let saved = WindowBounds {
        position: Some((120, 80)),
        size: Size::new(960.0, 640.0),
    };
    App::new()
        .window(Window::new("Home").bounds(saved), home)
        .run()
}
