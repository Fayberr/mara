use mara::prelude::*;
use mara::widgets::{Steppers, number_field};

pub fn view(cx: Scope) -> Element {
    let theme = use_theme();
    let width = cx.signal(240.0);
    let opacity = cx.signal(1.0);
    let weight = cx.signal(2.5);
    column()
        .gap(12.0)
        .padding(16.0)
        .align(Align::Start)
        .child(
            number_field(width)
                .range(0.0, 2000.0)
                .unit("px")
                .prefix(text("W"))
                .scrub()
                .width(200.0)
                .aria_label("Width"),
        )
        .child(
            number_field(opacity)
                .range(0.0, 1.0)
                .step(0.05)
                .steppers(Steppers::Sides)
                .width(200.0)
                .aria_label("Opacity"),
        )
        // Your own box, buttons and unit. The behaviour stays.
        .child(
            number_field(weight)
                .min(0.0)
                .step(0.5)
                .decimal_mark(',')
                .unit("kg")
                .button_view(|button| {
                    text(if button.increases() { "more" } else { "less" })
                        .padding_x(6.0)
                        .disabled_style(|s| s.opacity(0.4))
                })
                .unit_view(|unit| text(unit).bold())
                .frame_view(move |state| {
                    row()
                        .align(Align::Center)
                        .gap(6.0)
                        .padding(6.0)
                        .color_rx(move || theme.with(|t| t.colors.text))
                        .border_rx(move || {
                            theme.with(|t| {
                                let edge = if state.invalid() {
                                    t.colors.danger
                                } else if state.focused() {
                                    t.colors.accent
                                } else {
                                    t.colors.border_strong
                                };
                                (1.0, edge)
                            })
                        })
                })
                .width(220.0)
                .aria_label("Weight"),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Number fields").size(320.0, 220.0), view)
        .run()
}
