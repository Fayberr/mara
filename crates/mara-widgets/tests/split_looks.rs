//! How split areas look: the themed divider in every state, and an app's own.

mod common;

use common::{looks, mount_with, mouse, sheet};
use mara_testing::{Role, TestApp, role};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{Element, Interactive, IntoElement, Styled, column, row, text};
use mara_widgets::{Theme, pane, split_column, split_row, use_theme};

fn area(title: &'static str, fill: fn(&Theme) -> mara_ui::Color) -> Element {
    let theme = use_theme();
    column()
        .padding(10.0)
        .bg_rx(move || theme.with(fill))
        .color_rx(move || theme.with(|t| t.colors.text))
        .child(text(title))
}

fn nested(_: mara_reactive::Scope) -> ((), Element) {
    let editor = split_column()
        .pane(pane(area("Editor", |t| t.colors.surface)))
        .pane(pane(area("Terminal", |t| t.colors.sunken)).size(70.0));
    let view = split_row()
        .height(200.0)
        .pane(pane(area("Files", |t| t.colors.sunken)).size(110.0))
        .pane(pane(editor));
    ((), view.into_element())
}

/// A divider drawn by the app: a wide bar with a handle of three dots.
fn own(_: mara_reactive::Scope) -> ((), Element) {
    let theme = use_theme();
    let view = split_row()
        .height(120.0)
        .grab(12.0)
        .divider_view(move |d| {
            let inset = d.inset();
            row()
                .center()
                .gap(0.0)
                .padding_x(inset - 4.0)
                .child(
                    column()
                        .width(9.0)
                        .height(24.0)
                        .center()
                        .gap(3.0)
                        .radius(4.5)
                        .bg_rx(move || {
                            let on = d.hovered() || d.dragging() || d.keyboard_focused();
                            theme.with(|t| {
                                if on {
                                    t.colors.accent
                                } else {
                                    t.colors.border_strong
                                }
                            })
                        })
                        .children((0..3).map(|_| {
                            column()
                                .size(3.0)
                                .rounded_full()
                                .bg_rx(move || theme.with(|t| t.colors.surface))
                        })),
                )
                .focus_visible(|s| s.opacity(1.0))
        })
        .pane(pane(area("Left", |t| t.colors.surface)))
        .pane(pane(area("Right", |t| t.colors.surface)));
    ((), view.into_element())
}

#[test]
fn split_areas_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(360.0, 240.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            nested,
        );
        m.theme.set(theme.clone());
        sheet(&mut m.app, &format!("split_{name}_rest"));
        let dividers = m.app.find_all(role(Role::Separator));
        let at = m.app.ui().bounds(dividers[0]).expect("laid out");
        let (x, y) = (at.x + at.width / 2.0, at.y + 60.0);
        m.app.move_to(x, y);
        sheet(&mut m.app, &format!("split_{name}_hover"));
        mouse(
            &mut m.app,
            PointerEventKind::Down(PointerButton::Primary),
            x,
            y,
        );
        mouse(&mut m.app, PointerEventKind::Move, x + 16.0, y);
        sheet(&mut m.app, &format!("split_{name}_drag"));
        mouse(
            &mut m.app,
            PointerEventKind::Up(PointerButton::Primary),
            x + 16.0,
            y,
        );
        m.app.move_to(5.0, 5.0);
        m.app.key("Tab");
        sheet(&mut m.app, &format!("split_{name}_focus"));
        m.app.snapshot(&format!("split_{name}"));

        let mut m = mount_with(
            TestApp::builder()
                .size(260.0, 160.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            own,
        );
        m.theme.set(theme);
        sheet(&mut m.app, &format!("split_own_{name}_rest"));
        m.app.key("Tab");
        sheet(&mut m.app, &format!("split_own_{name}_focus"));
    }
}
