//! Keyboard shortcuts, prevent_default, FocusHandle, pointer capture, and paste.

use mara::prelude::*;
use mara::types::Key;

pub fn view(cx: Scope) -> Element {
    let draft = cx.signal(String::new());
    let log = cx.signal(String::from("Press Ctrl+K or click the box"));
    let input_focus = cx.focus_handle();

    column()
        .padding(20.0)
        .gap(12.0)
        .on_key_down(move |e| {
            let Some(k) = e.key() else {
                return;
            };
            if k.modifiers.control && matches!(&k.key, Key::Character(c) if c.as_str() == "k") {
                e.prevent_default();
                e.stop_propagation();
                e.focus(input_focus);
                log.set("Focused input with Ctrl+K".into());
            }
        })
        .child(
            text_input(draft)
                .placeholder("Type here...")
                .focus_handle(input_focus)
                .test_id("input")
                .on_key_down(move |e| {
                    if matches!(e.key().map(|k| &k.key), Some(Key::Escape)) {
                        e.prevent_default();
                        draft.set(String::new());
                        log.set("Cleared on Escape".into());
                    }
                }),
        )
        .child(
            row()
                .height(48.0)
                .padding(12.0)
                .radius(8.0)
                .bg(Color::hex(0xe2e8f0))
                .focusable(true)
                .on_pointer_down(move |e| {
                    e.capture_pointer();
                    let p = e.local_position();
                    log.set(format!("Pointer down at ({:.0}, {:.0})", p.x, p.y));
                })
                .on_wheel(move |e| {
                    e.prevent_default();
                    log.set(format!("Wheel dy={:.0}", e.delta().y));
                })
                .child("Drag or scroll pad"),
        )
        .child(text_rx(log))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Input").size(460.0, 260.0), view)
        .run()
}
