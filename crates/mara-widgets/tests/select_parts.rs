//! A select whose every part is the app's own element keeps its behaviour.

mod common;

use common::{Settled, looks, mount_with, mouse, settle, sheet};
use mara_reactive::Signal;
use mara_testing::{Damage, Role, TestApp, role, role_name};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{
    AccessAction, AccessRole, Align, Color, Element, Interactive, LineHeight, Styled, column, row,
    text, text_rx,
};
use mara_widgets::{select, use_theme};

const CITIES: [&str; 6] = ["Berlin", "Bern", "Lisbon", "Oslo", "Paris", "Tokyo"];

/// A select with its own button, rows and popup.
fn custom_select(cx: mara_reactive::Scope) -> ((Signal<usize>, Signal<Vec<usize>>), Element) {
    let pick = cx.signal(0);
    let changes = cx.signal(Vec::new());
    let theme = use_theme();
    let control = select(pick, CITIES)
        // A text leaf: a button that cannot hold any child of the select's.
        .button_view(|state| {
            text_rx(move || state.label().unwrap_or_else(|| "Choose a city".into()))
        })
        .width(220.0)
        .height(36.0)
        .padding_x(12.0)
        .line_height(LineHeight::Px(34.0))
        .radius(5.0)
        .color_rx(move || theme.with(|t| t.colors.text))
        .bg_rx(move || theme.with(|t| t.colors.control))
        .hover(move |s| s.bg_rx(move || theme.with(|t| t.colors.control_hover)))
        .active(move |s| s.bg_rx(move || theme.with(|t| t.colors.active)))
        .disabled_style(|s| s.opacity(0.5))
        .border_rx(move || theme.with(|t| (1.0, t.colors.border_strong)))
        .focus_visible(move |s| {
            s.shadow_rx(move || theme.with(|t| t.focus_ring(t.colors.focus_ring)))
        })
        .aria_label("Destination")
        .option_height(34.0)
        .option_view(move |state| {
            let check = state.clone();
            let index = state.index;
            row()
                .align(Align::Center)
                .gap(10.0)
                .padding_x(10.0)
                .radius(4.0)
                .bg_rx(move || {
                    let highlighted = state.highlighted();
                    theme.with(|t| {
                        if highlighted {
                            t.colors.active
                        } else {
                            Color::TRANSPARENT
                        }
                    })
                })
                .child(
                    text(["DE", "CH", "PT", "NO", "FR", "JP"][index])
                        .width(27.0)
                        .font_weight(600),
                )
                .child(text(CITIES[index]).grow(1.0))
                .child(
                    text("*")
                        .width(14.0)
                        .opacity_rx(move || if check.selected() { 1.0 } else { 0.0 }),
                )
        })
        .popup_view(move |options| {
            column()
                .padding(5.0)
                .radius(6.0)
                .bg_rx(move || theme.with(|t| t.colors.raised))
                .color_rx(move || theme.with(|t| t.colors.text))
                .border_rx(move || theme.with(|t| (1.0, t.colors.border_strong)))
                .child(options)
        })
        .on_change(move |i| changes.update(|history| history.push(i)));
    let view = column().child(control.disabled_rx(move || pick.get() == usize::MAX));
    ((pick, changes), view)
}

fn highlighted(app: &TestApp) -> String {
    app.ui()
        .access_tree()
        .iter()
        .find(|node| {
            node.value
                .as_deref()
                .is_some_and(|v| v.ends_with("highlighted"))
        })
        .map(|node| node.name.to_string())
        .unwrap_or_default()
}

#[test]
fn own_parts_keep_keys_focus_and_the_accessibility_tree() {
    let mut m = mount_with(
        TestApp::builder().size(380.0, 330.0).scale(1.25),
        custom_select,
    );
    let (pick, changes) = m.state;
    let trigger = role_name(Role::ComboBox, "Destination");
    m.app.key("Tab");
    let id = m.app.find(trigger.clone()).expect("the own button");
    let tree = m.app.ui().access_tree();
    assert_eq!(tree.focus(), Some(id));
    let node = tree.get(id).expect("accessible button");
    assert_eq!(node.value.as_deref(), Some("Berlin"));
    assert!(node.actions.contains(&AccessAction::Click));

    m.app.key("Down");
    settle(&mut m.app);
    m.app.type_text("l");
    let tree = m.app.ui().access_tree();
    let popup = tree
        .iter()
        .find(|node| node.role == AccessRole::Widget(Role::ListBox))
        .expect("accessible popup");
    assert_eq!(tree.focus(), Some(popup.id));
    let option = |name: &str| {
        tree.iter()
            .find(|node| {
                node.role == AccessRole::Widget(Role::ListOption) && node.name.as_str() == name
            })
            .expect("accessible option")
    };
    assert!(option("Berlin").state.selected);
    assert!(!option("Lisbon").state.selected);
    assert_eq!(option("Lisbon").value.as_deref(), Some("highlighted"));
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(pick.get(), 2);
    assert_eq!(changes.get(), [2]);
    assert_eq!(m.app.ui().access_tree().focus(), Some(id));
    assert!(m.app.diagnostics().is_empty(), "{:?}", m.app.diagnostics());
}

#[test]
fn own_parts_keep_the_pointer_and_disabling() {
    let mut m = mount_with(TestApp::builder().size(380.0, 330.0), custom_select);
    let (pick, changes) = m.state;
    let trigger = role(Role::ComboBox);
    m.app.click(trigger.clone());
    settle(&mut m.app);
    m.app.hover("FR");
    assert_eq!(highlighted(&m.app), "Paris");
    // Only what changed is painted again, and it matches a full repaint.
    assert!(matches!(m.app.last_damage(), Damage::Rects(_)));
    m.app.click("FR");
    settle(&mut m.app);
    assert_eq!(pick.get(), 4);
    assert_eq!(changes.get(), [4]);
    assert_eq!(m.app.find_all(role(Role::ListBox)).len(), 0);

    pick.set(usize::MAX);
    m.app.render();
    m.app.click(trigger);
    assert_eq!(m.app.find_all(role(Role::ListBox)).len(), 0);
    m.app.assert_idle_after_settling();
}

#[test]
fn the_popup_of_own_parts_is_under_the_own_button() {
    for scale in [1.0, 1.25] {
        let mut m = mount_with(
            TestApp::builder().size(380.0, 330.0).scale(scale),
            custom_select,
        );
        m.app.click(role(Role::ComboBox));
        settle(&mut m.app);
        let place = |app: &TestApp, role_: Role| {
            app.ui()
                .bounds(app.find(role(role_)).expect("part"))
                .expect("laid out")
        };
        let button = place(&m.app, Role::ComboBox);
        let popup = place(&m.app, Role::ListBox);
        assert!((button.x - popup.x).abs() <= 1.0 / scale);
        assert!((button.width - popup.width).abs() <= 1.0 / scale);
        assert_eq!(button.height, 36.0);
        let row = m.app.find_all(role(Role::ListOption))[0];
        assert_eq!(m.app.ui().bounds(row).expect("laid out").height, 34.0);
    }
}

#[test]
fn the_popup_can_be_wider_than_the_button() {
    let mut m = mount_with(TestApp::builder().size(380.0, 260.0), |cx| {
        let pick = cx.signal(0);
        let control = select(pick, CITIES).width(160.0).popup_width(240.0);
        ((), column().align(Align::Start).child(control))
    });
    m.app.click(role(Role::ComboBox));
    settle(&mut m.app);
    let popup = m.app.find(role(Role::ListBox)).expect("popup");
    assert_eq!(m.app.ui().bounds(popup).expect("laid out").width, 240.0);
}

#[test]
fn an_own_empty_view_replaces_the_notice() {
    let mut m = mount_with(TestApp::builder().size(300.0, 200.0), |cx| {
        let pick = cx.signal(0);
        let none: [&str; 0] = [];
        let control = select(pick, none).empty_view(|| text("Nothing to pick yet"));
        ((), column().child(control))
    });
    m.app.click(role(Role::ComboBox));
    settle(&mut m.app);
    assert!(m.app.find("Nothing to pick yet").is_some());
    assert!(m.app.find("No matches").is_none());
}

#[test]
fn own_parts_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(260.0, 290.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            custom_select,
        );
        m.theme.set(theme);
        sheet(&mut m.app, &format!("own_{name}_rest"));
        m.app.hover(role(Role::ComboBox));
        sheet(&mut m.app, &format!("own_{name}_hover"));
        let id = m.app.find(role(Role::ComboBox)).expect("button");
        let bounds = m.app.ui().bounds(id).expect("laid out");
        let (x, y) = (bounds.x + 100.0, bounds.y + 18.0);
        mouse(
            &mut m.app,
            PointerEventKind::Down(PointerButton::Primary),
            x,
            y,
        );
        sheet(&mut m.app, &format!("own_{name}_pressed"));
        mouse(&mut m.app, PointerEventKind::Cancel, x, y);
        m.app.click_at(250.0, 280.0);
        m.app.key("Tab");
        sheet(&mut m.app, &format!("own_{name}_focus"));
        m.app.key("Down");
        settle(&mut m.app);
        m.app.hover("PT");
        sheet(&mut m.app, &format!("own_{name}_open"));
        m.app.snapshot(&format!("select_own_{name}"));
        m.app.key("Escape");
        m.state.0.set(usize::MAX);
        sheet(&mut m.app, &format!("own_{name}_disabled"));
    }
}
