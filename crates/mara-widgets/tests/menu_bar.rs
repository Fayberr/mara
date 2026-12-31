//! Menu bars: opening, moving between menus, Alt and F10, shortcuts, the
//! collapsed button and what a screen reader hears.

mod common;

use common::{Settled, looks, mount_with, mouse, settle, sheet};
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role, role_name, test_id};
use mara_types::{
    Key, KeyCode, KeyEvent, KeyState, Modifiers, PointerButton, PointerEventKind, WindowEvent,
};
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
    press(&mut m.app, "Down");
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
    // Closes the menu, then gives the keyboard back to where it was.
    press(&mut m.app, "Escape");
    assert_eq!(showing(&m.app), "");
    press(&mut m.app, "Escape");
    m.app.type_text("x");
    assert_eq!(m.state.typed.get(), "x");
}

fn key(app: &mut TestApp, key: Key, code: KeyCode, state: KeyState, modifiers: Modifiers) {
    app.window_event(WindowEvent::Key(KeyEvent::new(key, code, state, modifiers)));
}

fn alt_down(app: &mut TestApp) {
    let held = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    key(app, Key::Alt, KeyCode::AltLeft, KeyState::Pressed, held);
}

fn alt_up(app: &mut TestApp) {
    let none = Modifiers::default();
    key(app, Key::Alt, KeyCode::AltLeft, KeyState::Released, none);
    settle(app);
}

fn in_field(m: &mut common::Mounted<State>) {
    m.app.click(test_id("field"));
    settle(&mut m.app);
}

#[test]
fn alt_alone_and_f10_move_the_focus_and_give_it_back() {
    let mut m = app();
    in_field(&mut m);
    for enter in [alt, |app: &mut TestApp| press(app, "F10")] {
        enter(&mut m.app);
        assert_eq!(focused(&m.app), "File");
        assert_eq!(showing(&m.app), "", "nothing opens by itself");
        press(&mut m.app, "Right");
        assert_eq!(focused(&m.app), "Edit");
        assert_eq!(showing(&m.app), "");
        enter(&mut m.app);
        m.app.type_text("a");
        enter(&mut m.app);
        press(&mut m.app, "Escape");
        m.app.type_text("b");
    }
    assert_eq!(m.state.typed.get(), "abab");
}

#[test]
fn with_nothing_focused_before_nothing_is_focused_after() {
    let mut app = TestApp::new(|_| menu_bar().menu("File", menu_items().item(menu_item("New"))));
    alt(&mut app);
    assert_eq!(focused(&app), "File");
    alt(&mut app);
    assert_eq!(focused(&app), "");
}

#[test]
fn down_enter_and_space_open_the_focused_menu() {
    for open in ["Down", "Enter", "Space"] {
        let mut m = app();
        in_field(&mut m);
        alt(&mut m.app);
        press(&mut m.app, "Right");
        press(&mut m.app, open);
        assert_eq!(showing(&m.app), "Edit", "{open}");
        // Alt closes an open menu and goes back, too.
        alt(&mut m.app);
        assert_eq!(showing(&m.app), "");
        m.app.type_text("x");
        assert_eq!(m.state.typed.get(), "x", "{open}");
    }
}

#[test]
fn alt_with_anything_in_between_is_not_alt_alone() {
    let ctrl_alt = Modifiers {
        control: true,
        alt: true,
        ..Modifiers::default()
    };
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    type Between = Box<dyn Fn(&mut TestApp)>;
    let between: Vec<(&str, Between)> = vec![
        ("another key", Box::new(|app| app.key("Alt+Left"))),
        (
            "window left and back",
            Box::new(|app| {
                app.focus_window(false);
                app.focus_window(true);
            }),
        ),
        ("press", Box::new(|app| app.click_at(200.0, 260.0))),
        (
            "right press",
            Box::new(|app| {
                mouse_button(app, PointerButton::Secondary);
            }),
        ),
        ("wheel", Box::new(|app| app.scroll(test_id("field"), -40.0))),
        (
            "Control",
            Box::new(move |app| {
                key(
                    app,
                    Key::Control,
                    KeyCode::ControlLeft,
                    KeyState::Pressed,
                    control,
                );
            }),
        ),
        (
            "AltGraph",
            Box::new(|app| {
                let none = Modifiers::default();
                key(
                    app,
                    Key::AltGraph,
                    KeyCode::AltRight,
                    KeyState::Pressed,
                    none,
                );
                key(
                    app,
                    Key::AltGraph,
                    KeyCode::AltRight,
                    KeyState::Released,
                    none,
                );
            }),
        ),
    ];
    for (name, run) in between {
        let mut m = app();
        in_field(&mut m);
        alt_down(&mut m.app);
        run(&mut m.app);
        alt_up(&mut m.app);
        assert_ne!(focused(&m.app), "File", "{name}");
        // The next lone Alt counts again.
        press(&mut m.app, "Escape");
        in_field(&mut m);
        alt(&mut m.app);
        assert_eq!(focused(&m.app), "File", "after {name}");
    }
    // Windows sends AltGr as Control, then Alt with Control held.
    let mut m = app();
    in_field(&mut m);
    key(
        &mut m.app,
        Key::Control,
        KeyCode::ControlLeft,
        KeyState::Pressed,
        control,
    );
    key(
        &mut m.app,
        Key::Alt,
        KeyCode::AltRight,
        KeyState::Pressed,
        ctrl_alt,
    );
    key(
        &mut m.app,
        Key::Alt,
        KeyCode::AltRight,
        KeyState::Released,
        control,
    );
    settle(&mut m.app);
    assert_ne!(focused(&m.app), "File");
    // The release never arrived after Alt+Tab, then another one does.
    alt_down(&mut m.app);
    m.app.focus_window(false);
    m.app.focus_window(true);
    alt_up(&mut m.app);
    assert_ne!(focused(&m.app), "File");
}

#[test]
fn a_button_held_through_alt_is_not_alt_alone_and_moving_is() {
    let mut m = app();
    in_field(&mut m);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        200.0,
        260.0,
    );
    alt(&mut m.app);
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        200.0,
        260.0,
    );
    assert_ne!(focused(&m.app), "File");
    in_field(&mut m);
    alt_down(&mut m.app);
    m.app.move_to(100.0, 200.0);
    alt_up(&mut m.app);
    assert_eq!(focused(&m.app), "File");
}

fn mouse_button(app: &mut TestApp, button: PointerButton) {
    mouse(app, PointerEventKind::Down(button), 200.0, 260.0);
    mouse(app, PointerEventKind::Up(button), 200.0, 260.0);
}

#[test]
fn a_chosen_item_gives_the_focus_back_to_where_it_was() {
    let mut m = app();
    in_field(&mut m);
    alt(&mut m.app);
    press(&mut m.app, "Down");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.done.get(), ["New"]);
    m.app.type_text("x");
    assert_eq!(m.state.typed.get(), "x");
}

#[test]
fn a_menu_item_or_tab_ends_the_visit_to_the_bar() {
    let mut m = app();
    in_field(&mut m);
    alt(&mut m.app);
    press(&mut m.app, "Tab");
    press(&mut m.app, "Shift+Tab");
    assert_eq!(focused(&m.app), "File");
    // It came by Tab now: Escape is not the bar's.
    press(&mut m.app, "Escape");
    assert_eq!(focused(&m.app), "File");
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
    press(&mut m.app, "Escape");
    // The focus is on the button already, so F10 takes it off and back on.
    press(&mut m.app, "F10");
    assert_eq!(focused(&m.app), "");
    in_field(&mut m);
    press(&mut m.app, "F10");
    assert_eq!(focused(&m.app), "Menu");
    press(&mut m.app, "Down");
    press(&mut m.app, "Right");
    assert!(m.app.find(role_name(Role::MenuItem, "New")).is_some());
    press(&mut m.app, "Enter");
    assert_eq!(m.state.done.get(), ["New"]);
    in_field(&mut m);
    // Shortcuts and F10 reach the bar from a submenu, too.
    press(&mut m.app, "F10");
    press(&mut m.app, "Down");
    press(&mut m.app, "Right");
    press(&mut m.app, "Ctrl+S");
    assert_eq!(m.state.done.get(), ["New", "Save"]);
    assert!(m.app.find(role_name(Role::MenuItem, "File")).is_none());
    press(&mut m.app, "F10");
    press(&mut m.app, "Down");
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
