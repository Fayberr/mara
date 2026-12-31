use mara::prelude::*;
use mara::widgets::{Toasts, slider, switch, tabs, toast, toast_layer};

const INK: u32 = 0x22242b;
const LIME: u32 = 0xa9e34b;

pub fn view(cx: Scope) -> Element {
    let volume = cx.signal(0.4);
    let quiet = cx.signal(false);
    let page = cx.signal(0);
    let toasts = Toasts::new(cx);

    // A thin line, a square thumb that grows while you slide.
    let level = slider(volume)
        .track_view(|_| column().height(2.0).bg(Color::hex(0x868e96)))
        .fill_view(|_| column().height(4.0).bg(Color::hex(LIME)))
        .thumb_view(|state| {
            let side = move || if state.dragging() { 18.0 } else { 12.0 };
            column()
                .width_rx(side)
                .height_rx(side)
                .bg(Color::hex(LIME))
                .border_rx(move || {
                    let ring = if state.focused() { INK } else { LIME };
                    (2.0, Color::hex(ring))
                })
        })
        .width(240.0);

    // A square switch.
    let silent = switch(quiet)
        .label("Quiet")
        .track_view(|state| {
            row()
                .width(36.0)
                .height(20.0)
                .shrink(0.0)
                .bg_rx(move || Color::hex(if state.checked() { LIME } else { 0x868e96 }))
                .focus_visible(|s| s.border(2.0, Color::hex(INK)))
        })
        .thumb_view(|state| {
            column()
                .absolute()
                .top(2.0)
                .size(16.0)
                .left_rx(move || if state.checked() { 18.0 } else { 2.0 })
                .bg(Color::hex(INK))
        });

    // Capitals over a bar that glides to the open tab.
    let pages = tabs(page)
        .tab("Sound", move |_| {
            column()
                .gap(12.0)
                .child(text_rx(move || {
                    format!("Volume {:.0}%", volume.get() * 100.0)
                }))
                .child(button("Save").on_click(move || {
                    toasts.show(toast("Saved"));
                }))
        })
        .tab("About", |_| text("Version 1"))
        .tab_view(|tab| {
            let name = tab.title().to_uppercase();
            row()
                .padding((6.0, 12.0))
                .font_size(12.0)
                .focus_visible(|s| s.bg(Color::hex(LIME).with_alpha(0.3)))
                .child(text(name))
        })
        .indicator_view(|_| {
            column()
                .border_bottom(3.0, Color::hex(LIME))
                .transition(Transition::new(
                    [Prop::Inset, Prop::Width],
                    ms(160),
                    Ease::OUT,
                ))
        });

    // Messages as a dark strip in the middle of the bottom edge.
    let messages = toast_layer(toasts)
        .toast_view(|message, action, close| {
            row()
                .align(Align::Center)
                .gap(12.0)
                .padding((6.0, 14.0))
                .bg(Color::hex(INK))
                .color(Color::WHITE)
                .enter(|s| s.opacity(0.0).translate(0.0, -8.0))
                .exit(|s| s.opacity(0.0))
                .child(text(message.title()).grow(1.0))
                .child(action)
                .child(close)
        })
        .close_view(|_| text("OK").color(Color::hex(LIME)))
        .place_view(|stack| {
            column()
                .full()
                .padding(8.0)
                .justify(Justify::End)
                .align(Align::Center)
                .child(stack.width(240.0))
        });

    column()
        .padding(16.0)
        .gap(14.0)
        .align(Align::Start)
        .child(level)
        .child(silent)
        .child(pages)
        .child(messages)
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Your own look").size(320.0, 320.0), view)
        .run()
}
