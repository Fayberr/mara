//! Dialog, popover and tooltip with the app's own panel keep their behaviour.

mod common;

use common::{looks, mount_with, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{Color, Element, Interactive, IntoElement, Styled, column, row, text};
use mara_widgets::{
    button, confirm, icon_button, icons, popover, tooltip_view_with_keys, tooltip_with_keys,
};

const NIGHT: u32 = 0x1b2a41;
const SAND: u32 = 0xf2d492;

/// A square panel with a thick edge along its top.
fn slab(content: Element) -> Element {
    column()
        .padding(18.0)
        .bg(Color::hex(NIGHT))
        .color(Color::hex(SAND))
        .border_top(6.0, Color::hex(SAND))
        .child(content)
}

#[derive(Clone, Copy)]
struct Signals {
    asking: Signal<bool>,
    sharing: Signal<bool>,
    agreed: Signal<u32>,
}

fn screen(cx: Scope, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        asking: cx.signal(false),
        sharing: cx.signal(false),
        agreed: cx.signal(0),
    };
    let mut question = confirm(s.asking, "Delete project?")
        .description("This cannot be undone.")
        .confirm_label("Delete")
        .on_confirm(move || s.agreed.update(|n| *n += 1));
    let mut share = popover(s.sharing, |_| text("Anyone with the link")).label("Sharing");
    let delete = icon_button(icons::TRASH, "Bin");
    let delete = if replaced {
        question = question
            .popup_view(slab)
            .scrim(Color::rgba8(20, 40, 60, 140));
        share = share.popup_view(slab);
        delete.tooltip(tooltip_view_with_keys("Delete the file", "Del", |tip| {
            row()
                .gap(8.0)
                .padding((4.0, 8.0))
                .bg(Color::hex(SAND))
                .color(Color::hex(NIGHT))
                .border_width(2.0)
                .border_color(mara_ui::BorderColors([Color::hex(NIGHT); 4]))
                .child(text(tip.label()))
                .child(tip.keys().map(text))
        }))
    } else {
        delete.tooltip(tooltip_with_keys("Delete the file", "Del"))
    };
    let view = column()
        .gap(90.0)
        .align(mara_ui::Align::Start)
        .child(
            button("Share")
                .on_click(move || s.sharing.update(|o| *o = !*o))
                .into_element()
                .child(share),
        )
        .child(
            row()
                .gap(8.0)
                .child(delete)
                .child(button("Ask").on_click(move || s.asking.set(true))),
        )
        .child(question);
    (s, view)
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    mount_with(TestApp::builder().size(520.0, 340.0), move |cx| {
        screen(cx, replaced)
    })
}

fn name_of_focus(app: &TestApp) -> String {
    let id = app.ui().focused();
    let name = id.and_then(|id| app.ui().aria_label(id));
    name.map(|s| s.to_string()).unwrap_or_default()
}

fn panels(app: &TestApp) -> Vec<(Role, Option<String>, String)> {
    [Role::Dialog, Role::AlertDialog]
        .into_iter()
        .flat_map(|r| {
            app.find_all(role(r)).into_iter().map(move |id| {
                let name = app.ui().aria_label(id).map(|s| s.to_string());
                (r, name, value(app, id))
            })
        })
        .collect()
}

#[test]
fn focus_keys_and_accessibility_are_those_of_the_themed_panels() {
    let mut runs = Vec::new();
    for replaced in [false, true] {
        let mut m = pair(replaced);
        let mut run = Vec::new();
        let step = |app: &TestApp, s: &Signals| {
            format!(
                "{:?} {} {} {}",
                panels(app),
                name_of_focus(app),
                s.agreed.get_untracked(),
                app.find_all(role(Role::Button)).len()
            )
        };
        m.app.click("Share");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        m.app.key("Escape");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        m.app.click("Ask");
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        for key in ["Tab", "Tab", "Tab", "Shift+Tab", "Enter"] {
            m.app.key(key);
            run.push(step(&m.app, &m.state));
        }
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        // A press outside closes the popover.
        m.app.click("Share");
        settle(&mut m.app);
        m.app.click_at(500.0, 320.0);
        settle(&mut m.app);
        run.push(step(&m.app, &m.state));
        m.app.assert_idle();
        runs.push(run);
    }
    assert_eq!(runs[0], runs[1]);
    assert!(runs[0][2].contains("Delete project?"), "{}", runs[0][2]);
}

#[test]
fn the_tooltip_of_the_apps_own_waits_and_leaves_like_the_themed_one() {
    for replaced in [false, true] {
        let mut m = pair(replaced);
        m.app.hover(role_name(Role::Button, "Bin"));
        m.app.advance(100);
        assert!(m.app.find("Delete the file").is_none(), "it waits");
        m.app.advance(900);
        assert!(m.app.find("Delete the file").is_some());
        assert!(m.app.find("Del").is_some());
        m.app.move_to(500.0, 320.0);
        settle(&mut m.app);
        assert!(m.app.find("Delete the file").is_none());
    }
}

#[test]
fn panels_of_the_apps_own() {
    for (name, theme, scale) in looks() {
        for part in ["dialog", "popover", "tooltip"] {
            let mut m = mount_with(
                TestApp::builder()
                    .size(460.0, 280.0)
                    .scale(scale)
                    .clear(theme.colors.canvas),
                |cx| screen(cx, true),
            );
            m.theme.set(theme.clone());
            m.app.render();
            if part == "dialog" {
                m.state.asking.set(true);
            } else if part == "popover" {
                m.state.sharing.set(true);
            } else {
                m.app.hover(role_name(Role::Button, "Bin"));
            }
            m.app.advance(1000);
            sheet(&mut m.app, &format!("{part}_own_{name}"));
            m.app.snapshot(&format!("{part}_own_{name}"));
        }
    }
}
