//! How number fields look, in every state, themed and with own parts.

mod common;

use common::{looks, mount_with, mouse, settle, sheet};
use mara_testing::{Role, TestApp, role_name};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{Element, IntoElement, Styled, column, text};
use mara_widgets::{Steppers, number_field, text_input, use_theme};

fn fields(cx: mara_reactive::Scope) -> ((), Element) {
    let theme = use_theme();
    let name = cx.signal(String::from("Text field"));
    let view = column()
        .gap(10.0)
        .color_rx(move || theme.with(|t| t.colors.text))
        // A text field above, to compare heights, insets and baselines.
        .child(text_input(name).width(200.0))
        .child(
            number_field(cx.signal(240.0))
                .range(0.0, 500.0)
                .unit("px")
                .prefix(text("W"))
                .width(200.0)
                .aria_label("Width"),
        )
        .child(
            number_field(cx.signal(1.0))
                .range(0.0, 1.0)
                .step(0.05)
                .steppers(Steppers::Sides)
                .width(200.0)
                .aria_label("Opacity"),
        )
        .child(
            number_field(cx.signal(12.0))
                .steppers(Steppers::Hidden)
                .unit("ms")
                .width(200.0)
                .aria_label("Delay")
                .disabled(true),
        );
    ((), view.into_element())
}

#[test]
fn number_fields_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(240.0, 200.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            fields,
        );
        m.theme.set(theme);
        sheet(&mut m.app, &format!("number_{name}_rest"));
        let more = role_name(Role::Button, "Increase");
        let id = m.app.find_all(more)[0];
        let r = m.app.ui().bounds(id).expect("laid out");
        let (x, y) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
        m.app.move_to(x, y);
        sheet(&mut m.app, &format!("number_{name}_hover"));
        mouse(
            &mut m.app,
            PointerEventKind::Down(PointerButton::Primary),
            x,
            y,
        );
        sheet(&mut m.app, &format!("number_{name}_pressed"));
        mouse(
            &mut m.app,
            PointerEventKind::Up(PointerButton::Primary),
            x,
            y,
        );
        m.app.move_to(230.0, 190.0);
        m.app.click(role_name(Role::SpinButton, "Width"));
        m.app.key("Ctrl+A");
        settle(&mut m.app);
        sheet(&mut m.app, &format!("number_{name}_focus"));
        m.app.type_text("3x");
        sheet(&mut m.app, &format!("number_{name}_invalid"));
        m.app.key("Escape");
        m.app.click_at(230.0, 190.0);
        settle(&mut m.app);
        m.app.snapshot(&format!("number_{name}"));
    }
}
