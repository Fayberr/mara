//! How color pickers look.

mod common;

use common::{looks, mount_with, settle, sheet};
use mara_testing::{Role, TestApp, role_name};
use mara_ui::{Color, Element, IntoElement, Styled, row};
use mara_widgets::color_picker;

fn pickers(cx: mara_reactive::Scope) -> ((), Element) {
    let swatches = [
        Color::hex(0x3465d9),
        Color::hex(0xc93737),
        Color::hex(0x1a7c44),
        Color::hex(0xffffff),
        Color::hex(0x000000),
        Color::hex(0x3465d9).with_alpha(0.4),
    ];
    let see_through = cx.signal(Color::hex(0x3465d9).with_alpha(0.6));
    let white = cx.signal(Color::WHITE);
    let view = row()
        .gap(16.0)
        .align(mara_ui::Align::Start)
        .child(color_picker(see_through).swatches(swatches))
        .child(color_picker(white).alpha(false).swatches(swatches));
    ((), view.into_element())
}

#[test]
fn color_pickers_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(564.0, 400.0)
                .scale(scale)
                .verify_damage(true)
                .clear(theme.colors.surface),
            pickers,
        );
        m.theme.set(theme);
        settle(&mut m.app);
        sheet(&mut m.app, &format!("color_{name}_rest"));
        m.app.snapshot(&format!("color_{name}"));
        m.app.key("Tab");
        sheet(&mut m.app, &format!("color_{name}_focus_area"));
        m.app.key("Tab");
        sheet(&mut m.app, &format!("color_{name}_focus_hue"));
        m.app.key("Tab");
        sheet(&mut m.app, &format!("color_{name}_focus_alpha"));
        let swatch = m.app.find_all(role_name(Role::Radio, "#C93737"))[0];
        let r = m.app.ui().bounds(swatch).expect("laid out");
        m.app.click_at(r.x + 12.0, r.y + 12.0);
        sheet(&mut m.app, &format!("color_{name}_swatch"));
        m.app.key("Right");
        sheet(&mut m.app, &format!("color_{name}_swatch_focus"));
    }
}
