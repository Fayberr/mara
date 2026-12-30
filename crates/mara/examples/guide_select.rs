use mara::prelude::*;
use mara::widgets::select;

pub fn view(cx: Scope) -> Element {
    let source = cx.signal(0);
    let theme = use_theme();
    let text_color = move || theme.with(|t| t.colors.text);
    select(source, ["Local", "Remote"])
        // The button: any element. It gets no look, so show where the focus is.
        .button_view(move |button| {
            row()
                .padding(8.0)
                .gap(8.0)
                .radius(6.0)
                .color_rx(text_color)
                .focus_visible(move |s| {
                    s.shadow_rx(move || theme.with(|t| t.focus_ring(t.colors.focus_ring)))
                })
                .child("Source:")
                .child(text_rx(move || button.label().unwrap_or_default()))
        })
        .aria_label("Source")
        .width(180.0)
        // One row: its state says whether it is chosen or highlighted.
        .option_view(|option| {
            let label = option.label.clone();
            row().align(Align::Center).padding_x(8.0).child(
                text(label).font_weight_rx(move || if option.highlighted() { 700 } else { 400 }),
            )
        })
        // The popup: place the element that holds the rows anywhere inside.
        .popup_view(move |options| {
            column()
                .padding(4.0)
                .bg_rx(move || theme.with(|t| t.colors.raised))
                .color_rx(text_color)
                .child(options)
        })
        .into_element()
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Own parts").size(320.0, 280.0), view)
        .run()
}
