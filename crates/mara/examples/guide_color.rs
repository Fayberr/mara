use mara::prelude::*;
use mara::widgets::color_picker;

pub fn view(cx: Scope) -> Element {
    let theme = use_theme();
    let accent = cx.signal(Color::hex(0x3465d9));
    column()
        .padding(16.0)
        .gap(12.0)
        .align(Align::Start)
        .color_rx(move || theme.with(|t| t.colors.text))
        .child(
            color_picker(accent)
                .swatches([
                    Color::hex(0x3465d9),
                    Color::hex(0xc93737),
                    Color::hex(0x1a7c44),
                ])
                .pipette("Pick from the screen", mara::pick_screen_color),
        )
        .child(row().width(254.0).height(8.0).bg_rx(accent))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Color picker").size(290.0, 440.0), view)
        .run()
}
