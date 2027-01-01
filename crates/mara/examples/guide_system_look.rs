//! A window that takes its accent color, text size and glass from the system.

use mara::prelude::*;
use mara::types::ColorScheme;
use mara::ui::{accent_color, less_transparency, text_scale};

pub fn view(cx: Scope) -> Element {
    // `None` only in a test, which has no real window.
    let window = try_use_window();
    let theme = cx.signal(Theme::light());
    cx.effect(move || {
        let scheme = window.as_ref().map(|w| w.color_scheme().get());
        let base = match scheme {
            Some(ColorScheme::Dark) => Theme::dark(),
            _ => Theme::light(),
        };
        let sized = base.with_text_scale(text_scale());
        theme.set(match accent_color() {
            Some(color) => sized.with_accent(color),
            None => sized,
        });
    });

    themed(theme, |_| {
        let t = use_theme();
        let plain = move || less_transparency().then(|| t.with(|t| t.colors.raised));
        column()
            .full()
            .center()
            .bg(linear_gradient(
                135.0,
                [Color::hex(0x7dd3fc), Color::hex(0xf0abfc)],
            ))
            .child(
                column()
                    .gap(12.0)
                    .padding(20.0)
                    .radius(14.0)
                    .backdrop_blur(16.0)
                    .bg_rx(move || t.with(|t| t.colors.raised.with_alpha(0.7)))
                    .solid_rx(plain)
                    .child(text("Looks like the system"))
                    .child(button("Save").primary()),
            )
    })
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("System look").size(360.0, 220.0), view)
        .run()
}
