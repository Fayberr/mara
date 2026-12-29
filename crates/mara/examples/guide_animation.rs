//! Transitions, springs, enter/exit styles, `animated`, and `Keyframes`.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let expanded = cx.signal(false);
    let level = cx.signal(0.25_f32);
    let smooth_level = animated(level, Spring::new(220.0, 26.0));
    let spin = Keyframes::new(ms(1200), [(0.0, 0.0), (1.0, 360.0)])
        .forever()
        .play();

    column()
        .padding(24.0)
        .gap(14.0)
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(
                    column()
                        .size(24.0)
                        .radius(6.0)
                        .bg(Color::hex(0x6366f1))
                        .rotate_rx(spin),
                )
                .child(
                    button("Toggle panel")
                        .primary()
                        .on_click(move || expanded.update(|v| *v = !*v)),
                )
                .child(button("Boost bar").on_click(move || {
                    level.update(|v| *v = if *v > 0.7 { 0.25 } else { 0.9 });
                })),
        )
        .child(
            row()
                .height(10.0)
                .width(pct(100.0))
                .radius(5.0)
                .bg(Color::hex(0xe2e8f0))
                .child(
                    column()
                        .height(10.0)
                        .radius(5.0)
                        .bg(Color::hex(0x16a34a))
                        .width_rx(move || pct(smooth_level.get() * 100.0)),
                ),
        )
        .child(show(expanded, |_| {
            column()
                .padding(14.0)
                .radius(10.0)
                .bg(Color::hex(0xf1f5f9))
                .transition(Transition::new(
                    [Prop::Opacity, Prop::Transform],
                    ms(180),
                    Ease::OUT,
                ))
                .enter(|s| s.opacity(0.0).translate(0.0, -8.0))
                .exit(|s| s.opacity(0.0).translate(0.0, 8.0))
                .child("Animated panel content")
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Animation").size(460.0, 280.0), view)
        .run()
}
