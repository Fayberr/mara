//! Sections that open and close: keys, pointer, groups, the height on its way,
//! reduced motion and what a screen reader hears.

mod common;

use common::{Settled, looks, mount_with, settle, sheet};
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role_name, test_id};
use mara_ui::{Element, IntoElement, Rect, Styled, column, text};
use mara_widgets::{button, section};

#[derive(Clone, Copy)]
struct State {
    shown: Signal<Option<usize>>,
    alone: Signal<bool>,
    told: Signal<Vec<bool>>,
}

fn view(cx: mara_reactive::Scope) -> (State, Element) {
    let s = State {
        shown: cx.signal(None),
        alone: cx.signal(false),
        told: cx.signal(Vec::new()),
    };
    let body = |line: &'static str| {
        move |_| {
            column()
                .padding((4.0, 8.0, 12.0, 30.0))
                .gap(6.0)
                .child(text(line))
                .child(button("Change"))
                .test_id(line)
        }
    };
    let view = column()
        .child(
            section("Shipping", body("Two days"))
                .open(s.alone)
                .on_toggle(move |open| s.told.update(|t| t.push(open))),
        )
        .child(section("Payment", body("By card")).grouped(s.shown, 0))
        .child(section("Returns", body("For a month")).grouped(s.shown, 1))
        .child(text("After"));
    (s, view.into_element())
}

fn app(reduced: bool) -> common::Mounted<State> {
    let builder = TestApp::builder()
        .size(320.0, 420.0)
        .reduced_motion(reduced);
    let mut m = mount_with(builder, view);
    settle(&mut m.app);
    m
}

fn bounds(app: &TestApp, query: impl Into<mara_testing::Query>) -> Rect {
    let id = app.find(query).expect("element");
    app.ui().bounds(id).expect("laid out")
}

fn click(app: &mut TestApp, name: &str) {
    app.click(role_name(Role::Button, name));
    settle(app);
}

fn expanded(app: &TestApp, name: &str) -> Option<bool> {
    let tree = app.ui().access_tree();
    let id = app.find(role_name(Role::Button, name)).expect("a header");
    tree.iter()
        .find(|n| n.id == id)
        .and_then(|n| n.detail.expanded)
}

fn has(app: &TestApp, line: &str) -> bool {
    app.find(line).is_some()
}

#[test]
fn a_click_and_the_keys_open_and_close() {
    let mut m = app(false);
    assert!(!has(&m.app, "Two days"));
    assert_eq!(expanded(&m.app, "Shipping"), Some(false));
    click(&mut m.app, "Shipping");
    assert!(has(&m.app, "Two days"));
    assert_eq!(expanded(&m.app, "Shipping"), Some(true));
    m.app.key("Enter");
    settle(&mut m.app);
    assert!(!has(&m.app, "Two days"), "closed content is taken down");
    m.app.key("Space");
    settle(&mut m.app);
    assert!(has(&m.app, "Two days"));
    assert_eq!(m.state.told.get(), [true, false, true]);
    // Set from outside.
    m.state.alone.set(false);
    settle(&mut m.app);
    assert!(!has(&m.app, "Two days"));
    m.app.assert_idle_after_settling();
}

#[test]
fn a_group_keeps_one_section_open() {
    let mut m = app(false);
    click(&mut m.app, "Payment");
    assert!(has(&m.app, "By card"));
    click(&mut m.app, "Returns");
    assert!(has(&m.app, "For a month"));
    assert!(!has(&m.app, "By card"));
    assert_eq!(expanded(&m.app, "Payment"), Some(false));
    assert_eq!(m.state.shown.get(), Some(1));
    click(&mut m.app, "Returns");
    assert_eq!(m.state.shown.get(), None);
}

#[test]
fn the_height_moves_and_ends_where_the_content_does() {
    let mut m = app(false);
    let closed = bounds(&m.app, "After").y;
    m.app.click(role_name(Role::Button, "Shipping"));
    m.app.advance(80);
    let on_the_way = bounds(&m.app, "After").y;
    settle(&mut m.app);
    let open = bounds(&m.app, "After").y;
    let content = bounds(&m.app, test_id("Two days")).height;
    assert!(
        (open - closed - content).abs() < 0.5,
        "{closed} {open} {content}"
    );
    assert!(
        on_the_way > closed + 1.0 && on_the_way < open - 1.0,
        "{on_the_way}"
    );
    m.app.click(role_name(Role::Button, "Shipping"));
    m.app.advance(80);
    let back = bounds(&m.app, "After").y;
    assert!(back > closed + 1.0 && back < open - 1.0, "{back}");
    settle(&mut m.app);
    assert!((bounds(&m.app, "After").y - closed).abs() < 0.5);
}

#[test]
fn with_reduced_motion_it_is_there_at_once() {
    let mut m = app(true);
    let closed = bounds(&m.app, "After").y;
    m.app.click(role_name(Role::Button, "Shipping"));
    m.app.render();
    let open = bounds(&m.app, "After").y;
    assert!(open > closed + 40.0);
    m.app.advance(500);
    assert!((bounds(&m.app, "After").y - open).abs() < 0.5);
    m.app.click(role_name(Role::Button, "Shipping"));
    m.app.render();
    assert!((bounds(&m.app, "After").y - closed).abs() < 0.5);
    assert!(!has(&m.app, "Two days"));
}

#[test]
fn closed_content_takes_no_focus() {
    let mut m = app(false);
    m.app.key("Tab");
    m.app.key("Tab");
    let tree = m.app.ui().access_tree();
    let focused = tree
        .iter()
        .find(|n| n.state.focused)
        .map(|n| n.name.to_string());
    assert_eq!(focused.as_deref(), Some("Payment"));
}

#[test]
fn an_own_header_keeps_the_behaviour() {
    use mara_ui::text_rx;
    let mut m = mount_with(TestApp::builder().size(320.0, 300.0), |cx| {
        let open = cx.signal(false);
        let view = section("More", |_| text("inside"))
            .open(open)
            .header_view(|h| {
                text_rx(move || format!("{} {}", h.title(), if h.open() { "-" } else { "+" }))
            });
        (open, view.into_element())
    });
    m.app.click("More +");
    settle(&mut m.app);
    assert!(m.app.find("More -").is_some());
    assert!(m.app.find("inside").is_some());
}

#[test]
fn sections_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(300.0, 300.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            view,
        );
        m.theme.set(theme);
        settle(&mut m.app);
        sheet(&mut m.app, &format!("section_{name}_closed"));
        click(&mut m.app, "Payment");
        m.app.key("Shift+Tab");
        m.app.hover(role_name(Role::Button, "Returns"));
        sheet(&mut m.app, &format!("section_{name}_open"));
        m.app.snapshot(&format!("section_{name}"));
        m.app.click(role_name(Role::Button, "Returns"));
        m.app.advance(70);
        m.app.render();
        if let Some(directory) = std::env::var_os("MARA_SHEET_DIR") {
            let path =
                std::path::PathBuf::from(directory).join(format!("section_{name}_moving.png"));
            m.app.pixels().save(&path).expect("save the frame");
        }
    }
}
