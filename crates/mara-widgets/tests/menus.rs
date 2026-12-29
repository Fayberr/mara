//! Dropdown menus, submenus and context menus.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_testing::{Point, Rect, Role, TestApp, role, role_name, test_id};
use mara_ui::{Element, IntoElement, Styled, column, row, svg_path, text};
use mara_widgets::{button, context_menu, icons, menu, menu_item, menu_items};

#[derive(Clone, Copy)]
struct State {
    picked: Signal<Vec<&'static str>>,
    hidden: Signal<bool>,
}

fn file_menu(s: State) -> mara_widgets::Menu {
    let pick = move |name: &'static str| move || s.picked.update(|p| p.push(name));
    menu(button("File"))
        .item(menu_item("New").shortcut("Ctrl N").on_select(pick("new")))
        .item(
            menu_item("Open")
                .icon(icons::FOLDER)
                .on_select(pick("open")),
        )
        .item(menu_item("Print").disabled(true).on_select(pick("print")))
        .separator()
        .item(
            menu_item("Show hidden")
                .checked(s.hidden)
                .on_select(move || s.hidden.update(|h| *h = !*h)),
        )
        .item(
            menu_item("Share").submenu(
                menu_items()
                    .item(menu_item("Copy link").on_select(pick("link")))
                    .item(menu_item("Email").on_select(pick("email")))
                    .item(menu_item("Message").on_select(pick("message"))),
            ),
        )
        .separator()
        .item(menu_item("Delete").danger().on_select(pick("delete")))
}

fn state(cx: Scope) -> State {
    State {
        picked: cx.signal(Vec::new()),
        hidden: cx.signal(false),
    }
}

fn app_at(width: f32, height: f32, left: f32, top: f32) -> Mounted<State> {
    mount_with(TestApp::builder().size(width, height), move |cx| {
        let s = state(cx);
        let view = column()
            .child(row().height(top))
            .child(row().child(row().width(left)).child(file_menu(s)))
            .child(button("Other"));
        (s, view)
    })
}

fn app() -> Mounted<State> {
    app_at(600.0, 440.0, 0.0, 0.0)
}

fn menus(app: &TestApp) -> usize {
    app.find_all(role(Role::Menu)).len()
}

fn bounds(app: &TestApp, label: &str) -> Rect {
    let id = app
        .find(role_name(Role::MenuItem, label))
        .unwrap_or_else(|| panic!("no item {label}\n{}", app.tree()));
    app.ui().bounds(id).expect("laid out")
}

/// The highlighted label of the menu that has the keyboard.
fn highlighted(app: &TestApp) -> String {
    let focused = app.ui().focused().expect("a menu has focus");
    assert_eq!(app.ui().role(focused), Some(Role::Menu));
    value(app, focused)
}

fn open_by_click(m: &mut Mounted<State>) {
    m.app.click(role_name(Role::Button, "File"));
    settle(&mut m.app);
}

#[test]
fn a_click_opens_and_a_choice_closes_and_returns_focus() {
    let mut m = app();
    let s = m.state;
    assert_eq!(menus(&m.app), 0);
    open_by_click(&mut m);
    assert_eq!(menus(&m.app), 1);
    assert_eq!(highlighted(&m.app), "", "nothing marked for the pointer");
    m.app.click("Open");
    settle(&mut m.app);
    assert_eq!(s.picked.get_untracked(), ["open"]);
    assert_eq!(menus(&m.app), 0);
    let trigger = m
        .app
        .find(role_name(Role::Button, "File"))
        .expect("trigger");
    assert_eq!(m.app.ui().focused(), Some(trigger));
    m.app.assert_idle();
    // The trigger toggles.
    open_by_click(&mut m);
    m.app.click(role_name(Role::Button, "File"));
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 0);
}

#[test]
fn arrows_skip_what_cannot_be_chosen_and_enter_chooses() {
    let mut m = app();
    let s = m.state;
    m.app.key("Tab");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(highlighted(&m.app), "New", "first item from the keyboard");
    let mut seen = vec![highlighted(&m.app)];
    for _ in 0..5 {
        m.app.key("Down");
        seen.push(highlighted(&m.app));
    }
    assert_eq!(
        seen,
        ["New", "Open", "Show hidden", "Share", "Delete", "New"],
        "no disabled item, no separator, and around"
    );
    m.app.key("Up");
    assert_eq!(highlighted(&m.app), "Delete");
    m.app.key("Home");
    assert_eq!(highlighted(&m.app), "New");
    m.app.key("End");
    m.app.key("Space");
    settle(&mut m.app);
    assert_eq!(s.picked.get_untracked(), ["delete"]);
    assert_eq!(menus(&m.app), 0);

    // The down arrow opens too, and Escape closes without choosing.
    m.app.key("Down");
    settle(&mut m.app);
    assert_eq!(highlighted(&m.app), "New");
    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 0);
    let trigger = m
        .app
        .find(role_name(Role::Button, "File"))
        .expect("trigger");
    assert_eq!(m.app.ui().focused(), Some(trigger));
    m.app.assert_idle();
    m.app.key("Down");
    m.app.key("Tab");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 0, "Tab leaves the menu");
}

#[test]
fn checked_items_show_their_state_and_disabled_ones_do_nothing() {
    let mut m = app();
    let s = m.state;
    open_by_click(&mut m);
    let check = m
        .app
        .find(role_name(Role::MenuItem, "Show hidden"))
        .expect("item");
    assert_eq!(value(&m.app, check), "unchecked");
    m.app.click("Print");
    settle(&mut m.app);
    assert!(s.picked.get_untracked().is_empty());
    assert_eq!(menus(&m.app), 1, "still open");
    m.app.click("Show hidden");
    settle(&mut m.app);
    assert!(s.hidden.get_untracked());
    open_by_click(&mut m);
    let check = m
        .app
        .find(role_name(Role::MenuItem, "Show hidden"))
        .expect("item");
    assert_eq!(value(&m.app, check), "checked");
}

#[test]
fn submenus_open_by_keyboard_and_close_one_at_a_time() {
    let mut m = app();
    let s = m.state;
    m.app.key("Tab");
    m.app.key("Enter");
    m.app.key("End");
    m.app.key("Up");
    assert_eq!(highlighted(&m.app), "Share");
    m.app.key("Right");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 2);
    assert_eq!(highlighted(&m.app), "Copy link", "the focus moved in");
    let (parent, first) = (bounds(&m.app, "Share"), bounds(&m.app, "Copy link"));
    assert!(first.x >= parent.right(), "beside its item: {first:?}");
    assert!((first.y - parent.y).abs() < 1.0, "level with it: {first:?}");
    m.app.key("Left");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1);
    assert_eq!(highlighted(&m.app), "Share");

    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 2);
    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1, "Escape closes the submenu only");
    m.app.key("Right");
    m.app.key("Down");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(s.picked.get_untracked(), ["email"]);
    assert_eq!(menus(&m.app), 0, "choosing closes the whole menu");
    m.app.assert_idle();
}

#[test]
fn the_pointer_may_cross_items_on_its_way_into_a_submenu() {
    let mut m = app();
    open_by_click(&mut m);
    let share = bounds(&m.app, "Share");
    m.app.move_to(share.x + 30.0, share.center().y);
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 2, "hovering opens it");
    let target = bounds(&m.app, "Message");

    // A straight line to the last entry of the submenu dips into the items
    // below "Share".
    let start = Point::new(share.x + 30.0, share.center().y);
    let end = Point::new(target.x + 4.0, target.center().y);
    let mut crossed = false;
    for step in 1..=12 {
        let t = step as f32 / 12.0;
        let p = Point::new(
            start.x + (end.x - start.x) * t,
            start.y + (end.y - start.y) * t,
        );
        m.app.move_to(p.x, p.y);
        crossed |= p.y > share.bottom() && p.x < share.right();
        m.app.advance(16);
        assert_eq!(menus(&m.app), 2, "lost the submenu at {p:?}");
    }
    assert!(crossed, "the path went over another item");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 2);

    // Resting on a sibling after heading for the submenu does switch.
    m.app.move_to(share.x + 30.0, share.center().y);
    let delete = bounds(&m.app, "Delete");
    m.app.move_to(share.x + 140.0, delete.center().y);
    m.app.advance(100);
    assert_eq!(menus(&m.app), 2, "not at once");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1, "but after a pause");
    m.app.assert_idle();
}

#[test]
fn moving_straight_to_another_item_switches_at_once() {
    let mut m = app();
    open_by_click(&mut m);
    let share = bounds(&m.app, "Share");
    m.app.move_to(share.center().x, share.center().y);
    settle(&mut m.app);
    let new = bounds(&m.app, "New");
    // Straight up is not toward the submenu.
    m.app.move_to(share.center().x, share.center().y - 40.0);
    m.app.move_to(share.center().x, new.center().y);
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1);
}

#[test]
fn typing_a_name_highlights_it() {
    let mut m = app();
    let s = m.state;
    open_by_click(&mut m);
    m.app.type_text("sh");
    assert_eq!(highlighted(&m.app), "Show hidden");
    m.app.type_text("a");
    assert_eq!(highlighted(&m.app), "Share");
    m.app.advance(1000);
    m.app.type_text("o");
    assert_eq!(highlighted(&m.app), "Open", "a pause starts a new word");
    m.app.advance(1000);
    m.app.type_text("p");
    assert_eq!(highlighted(&m.app), "Open", "Print is disabled");
    m.app.advance(1000);
    m.app.key("Enter");
    assert_eq!(s.picked.get_untracked(), ["open"]);
}

#[test]
fn menus_near_the_edges_stay_inside_the_window() {
    let mut m = app_at(420.0, 260.0, 330.0, 200.0);
    open_by_click(&mut m);
    let window = Rect::new(0.0, 0.0, 420.0, 260.0);
    for item in ["New", "Delete"] {
        let b = bounds(&m.app, item);
        assert!(window.contains(Point::new(b.x, b.y)), "{item}: {b:?}");
        assert!(b.right() <= 420.0 && b.bottom() <= 260.0, "{item}: {b:?}");
    }
    let share = bounds(&m.app, "Share");
    m.app.move_to(share.center().x, share.center().y);
    settle(&mut m.app);
    let sub = bounds(&m.app, "Copy link");
    assert!(
        sub.right() <= share.x,
        "no room to the right, so left: {sub:?}"
    );
    m.app.click_at(5.0, 5.0);
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 0, "a press outside closes all");
    m.app.assert_idle();
}

fn context(cx: Scope) -> (State, Element) {
    let s = state(cx);
    let view = column().width(400.0).gap(12.0).child(
        context_menu(
            column()
                .height(120.0)
                .child(text("notes.txt"))
                .child(button("Focusable"))
                .child(row().child(text("readme.md"))),
        )
        .item(menu_item("Rename").on_select(move || s.picked.update(|p| p.push("rename"))))
        .item(menu_item("Duplicate")),
    );
    (s, view)
}

#[test]
fn a_context_menu_opens_where_the_pointer_is() {
    let mut m = mount_with(TestApp::builder().size(500.0, 360.0), context);
    let s = m.state;
    m.app.right_click("notes.txt");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1);
    let at = {
        let id = m.app.find("notes.txt").expect("text");
        m.app.ui().bounds(id).expect("laid out").center()
    };
    let rename = bounds(&m.app, "Rename");
    assert!(
        (rename.x - at.x).abs() < 8.0 && (rename.y - at.y).abs() < 8.0,
        "{rename:?} at {at:?}"
    );
    // Again somewhere else moves it there.
    m.app.right_click("readme.md");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1);
    let moved = bounds(&m.app, "Rename");
    assert!(moved.x < rename.x - 50.0, "{moved:?} was {rename:?}");
    m.app.click("Rename");
    settle(&mut m.app);
    assert_eq!(s.picked.get_untracked(), ["rename"]);
    assert_eq!(menus(&m.app), 0);
    m.app.assert_idle();
}

#[test]
fn the_menu_key_opens_the_context_menu_for_the_keyboard() {
    let mut m = mount_with(TestApp::builder().size(500.0, 360.0), context);
    m.app.key("Tab");
    let focused = m.app.ui().focused();
    m.app.key("Shift+F10");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 1);
    assert_eq!(highlighted(&m.app), "Rename");
    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(menus(&m.app), 0);
    assert_eq!(m.app.ui().focused(), focused);
}

#[test]
fn an_icon_of_the_apps_own_sits_in_the_icon_column_and_takes_the_menu_color() {
    let mut m = mount(|_| {
        let view = menu(button("File"))
            .item(menu_item("Folder").icon(icons::FOLDER))
            .item(menu_item("Line").icon_view(|| {
                svg_path("M2 6h12v4H2Z")
                    .view_box(0.0, 0.0, 16.0, 16.0)
                    .size(16.0)
                    .test_id("own")
            }))
            .item(menu_item("Plain"));
        ((), view.into_element())
    });
    m.app.click(role_name(Role::Button, "File"));
    settle(&mut m.app);
    let own = m
        .app
        .ui()
        .bounds(m.app.find(test_id("own")).expect("own icon"))
        .unwrap();
    let folder = bounds(&m.app, "Folder");
    let line = bounds(&m.app, "Line");
    assert!(line.contains(own.center()), "{own:?} in {line:?}");
    assert_eq!(own.center().y, line.center().y);
    // Same column as the icon that comes with the widgets.
    assert!(
        (own.center().x - (folder.x + 8.0 + 8.0)).abs() <= 1.0,
        "{own:?} {folder:?}"
    );
    // It takes the icon color, not the label color.
    let theme = m.theme.get_untracked();
    let drawn = pixel(&m.app, own.center().x, own.center().y);
    let expected = theme.colors.text_secondary.to_premul_bgra8().to_le_bytes();
    let expected = [expected[2], expected[1], expected[0]];
    assert!(!differs(drawn, expected), "{drawn:?} {expected:?}");
}
