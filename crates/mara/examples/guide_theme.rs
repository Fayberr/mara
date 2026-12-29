//! Customizing themes and switching between light and dark in place.

use mara::prelude::*;

fn brand_theme(dark: bool) -> Theme {
    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    theme.colors.accent = Color::hex(0x0f766e);
    theme.colors.accent_hover = Color::hex(0x115e59);
    theme.colors.accent_active = Color::hex(0x134e4a);
    theme.radius.md = 10.0;
    theme
}

pub fn view(cx: Scope) -> Element {
    let dark = cx.signal(false);
    let theme = cx.signal(brand_theme(false));
    cx.effect(move || {
        theme.set(brand_theme(dark.get()));
    });

    themed(theme, move |_| {
        let t = use_theme();
        column().padding(24.0).gap(12.0).child(
            card()
                .child(text("Theme tokens").font_weight(weight::SEMIBOLD))
                .child(
                    text("Switching updates colors and radii in place.")
                        .color_rx(move || t.with(|th| th.colors.text_muted)),
                )
                .child(
                    row()
                        .gap(12.0)
                        .align(Align::Center)
                        .child(button("Primary action").primary())
                        .child(switch(dark).label("Dark mode")),
                ),
        )
    })
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Theme").size(460.0, 260.0), view)
        .run()
}
