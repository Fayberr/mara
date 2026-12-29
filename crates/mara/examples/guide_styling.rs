//! Gradients, squircle radii, shadows, state styles, and glass.

use mara::prelude::*;

pub fn view(cx: Scope) -> Element {
    let locked = cx.signal(false);
    let backdrop = linear_gradient(135.0, [Color::hex(0x0ea5e9), Color::hex(0x8b5cf6)]).oklch();

    stack().full().center().bg(backdrop).child(
        column()
            .width(280.0)
            .padding(20.0)
            .gap(12.0)
            .radius(18.0)
            .smoothing(0.8)
            .bg(Color::rgba8(255, 255, 255, 190))
            .backdrop_blur(12.0)
            .glass(Glass {
                refraction: 6.0,
                thickness: 14.0,
                dispersion: 1.5,
                rim_light: 0.5,
                noise: 0.02,
            })
            .border(1.0, Color::rgba8(255, 255, 255, 200))
            .shadow(Shadow::new(0.0, 10.0, 28.0, Color::rgba8(15, 23, 42, 65)))
            .child(text("Styled Card").bold().font_size(18.0))
            .child(
                row()
                    .padding((10.0, 16.0))
                    .center()
                    .radius(10.0)
                    .role(Role::Button)
                    .focusable(true)
                    .cursor(CursorIcon::Pointer)
                    .disabled_rx(locked)
                    .bg(Color::hex(0x1d4ed8))
                    .color(Color::WHITE)
                    .hover(|s| s.bg(Color::hex(0x1e40af)))
                    .active(|s| s.scale(0.97))
                    .focus_visible(|s| s.border(2.0, Color::hex(0xfacc15)))
                    .disabled_style(|s| s.opacity(0.45))
                    .on_click(move || locked.set(true))
                    .child("Lock action"),
            ),
    )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Styling").size(480.0, 320.0), view)
        .run()
}
