//! Two faces with the same hinge and vanishing point.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let flipped = cx.signal(false);
    let face = |title, color, turn: f32| {
        column()
            .size(128.0)
            .absolute()
            .left(0.0)
            .top(0.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .bg(color)
            .radius(12.0)
            .perspective(320.0)
            .perspective_origin(0.25, 0.4)
            .backface_hidden(true)
            .rotate_y_rx(move || turn + if flipped.get() { 180.0 } else { 0.0 })
            .transition(Transition::new([Prop::Transform], ms(450), Ease::IN_OUT))
            .child(text(title).color(Color::WHITE))
    };
    column()
        .padding(24.0)
        .gap(16.0)
        .child(
            stack()
                .size(128.0)
                .child(face("Front", Color::hex(0x155e75), 0.0))
                .child(face("Back", Color::hex(0x854d0e), 180.0)),
        )
        .child(button("Flip card").on_click(move || flipped.update(|v| *v = !*v)))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Flip card").size(224.0, 240.0), view)
        .run()
}
