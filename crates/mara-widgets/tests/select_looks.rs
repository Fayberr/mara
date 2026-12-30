//! How the themed select looks, in both themes and at two scales.

mod common;

use common::{looks, mount_with, sheet};
use mara_testing::{Role, TestApp, role};
use mara_ui::{Element, Styled, column};
use mara_widgets::select;

fn themed_select(cx: mara_reactive::Scope) -> ((), Element) {
    let pick = cx.signal(2);
    let view = column()
        .color_rx({
            let theme = mara_widgets::use_theme();
            move || theme.with(|t| t.colors.text)
        })
        .child(select(pick, ["Berlin", "Lisbon", "Tokyo"]).width(200.0));
    ((), view)
}

#[test]
fn the_themed_select_looks_as_it_did() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(240.0, 180.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            themed_select,
        );
        m.theme.set(theme);
        m.app.click(role(Role::ComboBox));
        m.app.hover("Lisbon");
        sheet(&mut m.app, &format!("select_{name}_open"));
        m.app.snapshot(&format!("select_{name}"));
    }
}
