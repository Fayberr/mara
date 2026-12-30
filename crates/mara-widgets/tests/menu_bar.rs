//! Menu bars: opening, moving between menus, Alt and F10, shortcuts, the
//! collapsed button and what a screen reader hears.

mod common;

use common::{Settled, looks, mount_with, settle, sheet};
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role, role_name, test_id};
use mara_types::{Key, KeyCode, KeyEvent, KeyState, Modifiers, WindowEvent};
use mara_ui::{AccessRole, Element, IntoElement, Rect, Styled, column, text_rx};
use mara_widgets::{menu_bar, menu_item, menu_items, text_input};

#[derive(Clone, Copy)]
struct State {
    done: Signal<Vec<&'static str>>,
    typed: Signal<String>,
}

fn view(cx: mara_reactive::Scope) -> (State, Element) {
    let s = State {
        done: cx.signal(Vec::new()),
        typed: cx.signal(String::new()),
    };
    let item = move |label: &'static str| {
        menu_item(label).on_select(move || s.done.update(|d| d.push(label)))
    };
    let bar = menu_bar()
        .menu(
            "File",
            menu_items()
                .item(item("New").shortcut("Ctrl+N"))
                .item(item("Save").shortcut("Ctrl+S"))
                .separator()
                .item(item("Quit").shortcut("Ctrl+Q").disabled(true)),
        )
        .menu(
            "Edit",
            menu_items()
                .item(item("Undo").shortcut("Ctrl+Z"))
                .item(menu_item("More").submenu(menu_items().item(item("Reload").shortcut("F5")))),
        )
        .menu("Help", menu_items().item(item("About")))
        .content(
            column()
                .padding(12.0)
                .gap(8.0)
                .child(text_input(s.typed).test_id("field"))
                .child(text_rx(move || {
                    s.done.with(|d| d.last().copied().unwrap_or("nothing"))
                })),
        );
    (s, bar.height(200.0).into_element())
}

fn app_of(width: f32) -> common::Mounted<State> {
    let mut m = mount_with(TestApp::builder().size(width, 300.0), |cx| {
        let (s, element) = view(cx);
        (s, column().width(mara_ui::pct(100.0)).child(element))
    });
    settle(&mut m.app);
    m
}

fn app() -> common::Mounted<State> {
    app_of(360.0)
}

fn bounds(app: &TestApp, name: &str) -> Rect {
    let id = app.find(role_name(Role::MenuItem, name)).expect("a title");
    app.ui().bounds(id).expect("laid out")
}

fn hover(app: &mut TestApp, name: &str) {
    let r = bounds(app, name);
    app.move_to(r.x + r.width / 2.0, r.y + r.height / 2.0);
    settle(app);
}

fn click(app: &mut TestApp, name: &str) {
    app.click(role_name(Role::MenuItem, name));
    settle(app);
}

fn press(app: &mut TestApp, keys: &str) {
    app.key(keys);
    settle(app);
}

/// Alt down and up with nothing between.
fn alt(app: &mut TestApp) {
    for state in [KeyState::Pressed, KeyState::Released] {
        app.window_event(WindowEvent::Key(KeyEvent::new(
            Key::Alt,
            KeyCode::AltLeft,
            state,
            Modifiers::default(),
        )));
    }
    settle(app);
}

/// Which menu shows, by one of its items.
fn showing(app: &TestApp) -> &'static str {
    let has = |name| app.find(role_name(Role::MenuItem, name)).is_some();
    if has("New") {
        "File"
    } else if has("Undo") {
        "Edit"
    } else if has("About") {
        "Help"
    } else {
        ""
    }
}

fn focused(app: &TestApp) -> String {
    let tree = app.ui().access_tree();
    tree.iter()
        .find(|n| n.state.focused)
        .map(|n| n.name.to_string())
        .unwrap_or_default()
}

#[test]
fn a_click_opens_and_the_pointer_goes_on_to_the_neighbour() {
    let mut m = app();
    hover(&mut m.app, "Edit");
    assert_eq!(showing(&m.app), "", "hovering a closed bar opens nothing");
    click(&mut m.app, "File");
    assert_eq!(showing(&m.app), "File");
    hover(&mut m.app, "Edit");
    assert_eq!(showing(&m.app), "Edit");
    hover(&mut m.app, "Help");
    assert_eq!(showing(&m.app), "Help");
    click(&mut m.app, "Help");
    assert_eq!(showing(&m.app), "");
    // A press outside closes, too.
    click(&mut m.app, "File");
    m.app.click_at(200.0, 260.0);
    settle(&mut m.app);
    assert_eq!(showing(&m.app), "");
    m.app.assert_idle_after_settling();
}

#[test]
fn arrows_go_from_menu_to_menu_and_in_and_out_of_submenus() {
    let mut m = app();
    m.app.click(test_id("field"));
    press(&mut m.app, "F10");
    assert_eq!(showing(&m.app), "File");
    press(&mut m.app, "Right");
    assert_eq!(showing(&m.app), "Edit");
    press(&mut m.app, "Down");
    press(&mut m.app, "Right");
    assert!(m.app.find(role_name(Role::MenuItem, "Reload")).is_some());
    press(&mut m.app, "Left");
    assert!(m.app.find(role_name(Role::MenuItem, "Reload")).is_none());
    assert_eq!(showing(&m.app), "Edit");
    press(&mut m.app, "Right");
    press(&mut m.app, "Right");
    assert_eq!(showing(&m.app), "Help", "right of a leaf in a submenu");
    press(&mut m.app, "Right");
    assert_eq!(showing(&m.app), "File", "wraps");
    press(&mut m.app, "Left");
    assert_eq!(showing(&m.app), "Help");
    press(&mut m.app, "Escape");
    assert_eq!(showing(&m.app), "");
    // The focus is back where it came from.
    m.app.type_text("x");
    assert_eq!(m.state.typed.get(), "x");
}

#[test]
fn alt_alone_and_f10_open_and_close() {
    let mut m = app();
    m.app.click(test_id("field"));
    alt(&mut m.app);
    assert_eq!(showing(&m.app), "File");
    alt(&mut m.app);
    assert_eq!(showing(&m.app), "");
    press(&mut m.app, "F10");
    press(&mut m.app, "F10");
    assert_eq!(showing(&m.app), "");
    // Alt with another key is not Alt alone.
    m.app.window_event(WindowEvent::Key(KeyEvent::new(
        Key::Alt,
        KeyCode::AltLeft,
        KeyState::Pressed,
        Modifiers::default(),
    )));
    press(&mut m.app, "Alt+Left");
    m.app.window_event(WindowEvent::Key(KeyEvent::new(
        Key::Alt,
        KeyCode::AltLeft,
        KeyState::Released,
        Modifiers::default(),
    )));
    settle(&mut m.app);
    assert_eq!(showing(&m.app), "");
}

#[test]
fn titles_are_walked_with_the_keys_and_are_one_tab_stop() {
    let mut m = app();
    press(&mut m.app, "Tab");
    assert_eq!(focused(&m.app), "File");
    press(&mut m.app, "Right");
    assert_eq!(focused(&m.app), "Edit");
    press(&mut m.app, "End");
    assert_eq!(focused(&m.app), "Help");
    press(&mut m.app, "Right");
    assert_eq!(focused(&m.app), "File");
    press(&mut m.app, "Left");
    assert_eq!(focused(&m.app), "Help");
    press(&mut m.app, "Tab");
    assert_ne!(focused(&m.app), "File", "Tab leaves the bar");
    press(&mut m.app, "Shift+Tab");
    assert_eq!(focused(&m.app), "Help");
    press(&mut m.app, "Down");
    assert_eq!(showing(&m.app), "Help");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.done.get(), ["About"]);
    assert_eq!(showing(&m.app), "");
}

#[test]
fn shortcuts_work_from_the_content_and_through_an_open_menu() {
    let mut m = app();
    m.app.click(test_id("field"));
    press(&mut m.app, "Ctrl+S");
    press(&mut m.app, "F5");
    // The field keeps its own undo to itself.
    press(&mut m.app, "Ctrl+Z");
    press(&mut m.app, "Ctrl+N");
    // Disabled items do nothing.
    press(&mut m.app, "Ctrl+Q");
    assert_eq!(m.state.done.get(), ["Save", "Reload", "New"]);
    click(&mut m.app, "File");
    press(&mut m.app, "Ctrl+N");
    assert_eq!(m.state.done.get().last(), Some(&"New"));
    assert_eq!(showing(&m.app), "");
}

#[test]
fn a_narrow_bar_becomes_one_button_with_all_menus_in_it() {
    let mut m = app();
    assert!(m.app.find(role_name(Role::MenuItem, "Menu")).is_none());
    m.app.resize(120.0, 300.0);
    settle(&mut m.app);
    assert!(m.app.find(role_name(Role::MenuItem, "Menu")).is_some());
    assert!(m.app.find(role_name(Role::MenuItem, "File")).is_none());
    click(&mut m.app, "Menu");
    assert!(m.app.find(role_name(Role::MenuItem, "Edit")).is_some());
    press(&mut m.app, "Escape");
    press(&mut m.app, "F10");
    press(&mut m.app, "Right");
    assert!(m.app.find(role_name(Role::MenuItem, "New")).is_some());
    press(&mut m.app, "Enter");
    assert_eq!(m.state.done.get(), ["New"]);
    // Shortcuts and F10 reach the bar from a submenu, too.
    press(&mut m.app, "F10");
    press(&mut m.app, "Right");
    press(&mut m.app, "Ctrl+S");
    assert_eq!(m.state.done.get(), ["New", "Save"]);
    assert!(m.app.find(role_name(Role::MenuItem, "File")).is_none());
    press(&mut m.app, "F10");
    press(&mut m.app, "Right");
    press(&mut m.app, "F10");
    assert!(m.app.find(role_name(Role::MenuItem, "New")).is_none());
    m.app.resize(360.0, 300.0);
    settle(&mut m.app);
    assert!(m.app.find(role_name(Role::MenuItem, "Menu")).is_none());
    assert!(m.app.find(role_name(Role::MenuItem, "File")).is_some());
    m.app.assert_idle_after_settling();
}

#[test]
fn a_screen_reader_hears_a_menu_bar_and_which_menu_is_open() {
    let mut m = app();
    assert!(m.app.find(role(Role::MenuBar)).is_some());
    click(&mut m.app, "Edit");
    let tree = m.app.ui().access_tree();
    let expanded = |name: &str| {
        tree.iter()
            .find(|n| n.role == AccessRole::Widget(Role::MenuItem) && &*n.name == name)
            .and_then(|n| n.detail.expanded)
    };
    assert_eq!(expanded("Edit"), Some(true));
    assert_eq!(expanded("File"), Some(false));
}

#[test]
fn own_titles_and_bar_keep_the_behaviour() {
    use mara_ui::{row, text};
    let mut m = mount_with(TestApp::builder().size(360.0, 300.0), |cx| {
        let done = cx.signal(0_u32);
        let bar = menu_bar()
            .menu(
                "One",
                menu_items().item(menu_item("Go").on_select(move || done.update(|d| *d += 1))),
            )
            .title_view(|t| {
                text_rx(move || format!("[{}{}]", t.title(), if t.open() { "*" } else { "" }))
            })
            .bar_view(|titles| row().test_id("bar").child(titles));
        (done, column().child(bar).child(text("below")))
    });
    m.app.click("[One]");
    settle(&mut m.app);
    assert!(m.app.find("[One*]").is_some());
    m.app.click("Go");
    assert_eq!(m.state.get(), 1);
    assert!(m.app.find(test_id("bar")).is_some());
}

#[test]
fn menu_bars_look_right_in_every_state() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(340.0, 240.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            view,
        );
        m.theme.set(theme);
        settle(&mut m.app);
        sheet(&mut m.app, &format!("menubar_{name}_rest"));
        press(&mut m.app, "Tab");
        sheet(&mut m.app, &format!("menubar_{name}_focus"));
        press(&mut m.app, "Down");
        sheet(&mut m.app, &format!("menubar_{name}_open"));
        m.app.snapshot(&format!("menubar_{name}"));
        press(&mut m.app, "Escape");
        hover(&mut m.app, "Edit");
        sheet(&mut m.app, &format!("menubar_{name}_hover"));
        m.app.resize(180.0, 240.0);
        click(&mut m.app, "Menu");
        sheet(&mut m.app, &format!("menubar_{name}_collapsed"));
    }
}
