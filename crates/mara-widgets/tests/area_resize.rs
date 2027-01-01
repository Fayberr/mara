mod common;

use common::mount_with;
use mara_testing::{Query, TestApp, role, role_name};
use mara_ui::prelude::*;
use mara_widgets::{AreaResize, text_area};

fn corner() -> Query {
    role_name(Role::Separator, "Resize text area")
}

fn bounds(app: &TestApp, query: Query) -> Rect {
    app.ui().bounds(app.find(query).unwrap()).unwrap()
}

fn area(app: &TestApp) -> Rect {
    bounds(app, role(Role::TextInput))
}

fn grip(app: &TestApp) -> Point {
    let rect = bounds(app, corner());
    Point::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
}

fn fixture(
    mode: Option<AreaResize>,
    direction: Direction,
    disabled: bool,
    initial: &'static str,
) -> (TestApp, Signal<String>) {
    let mounted = mount_with(TestApp::builder().size(420.0, 360.0), move |cx| {
        let value = cx.signal(initial.to_owned());
        let mut field = text_area(value).rows(2, 4).disabled(disabled);
        if let Some(mode) = mode {
            field = field.resizable(mode);
        }
        let view = column()
            .padding(16.0)
            .align(Align::Start)
            .direction(direction)
            .child(field);
        (value, view.into_element())
    });
    (mounted.app, mounted.state)
}

#[test]
fn mouse_drag_and_double_click_restore_content_sizing() {
    let (mut app, value) = fixture(
        Some(AreaResize::Height),
        Direction::LeftToRight,
        false,
        "One",
    );
    let start = area(&app);
    let at = grip(&app);
    app.drag(at, (at.x + 23.0, at.y + 52.0));
    assert_eq!(area(&app).height, start.height + 52.0);
    assert_eq!(area(&app).width, start.width);

    value.set("One\nTwo\nThree\nFour".into());
    app.render();
    assert_eq!(area(&app).height, start.height + 52.0);
    app.double_click(corner());
    let grown = area(&app).height;
    assert!(start.height < grown && grown < start.height + 52.0);

    let at = grip(&app);
    app.drag(at, (at.x, at.y - 100.0));
    assert_eq!(area(&app).height, start.height);
    app.double_click(corner());
    assert_eq!(area(&app).height, grown);
}

#[test]
fn finger_drags_width_and_height_and_releases_capture() {
    let (mut app, _) = fixture(Some(AreaResize::Both), Direction::LeftToRight, false, "One");
    let start = area(&app);
    let at = grip(&app);
    app.touch_down(4, at.x, at.y);
    app.touch_move(4, at.x + 44.0, at.y + 36.0);
    app.touch_up(4, at.x + 44.0, at.y + 36.0);
    assert_eq!(
        area(&app).size(),
        Size::new(start.width + 44.0, start.height + 36.0)
    );
    app.move_to(at.x, at.y);
    assert_eq!(
        area(&app).size(),
        Size::new(start.width + 44.0, start.height + 36.0)
    );
}

#[test]
fn the_named_separator_takes_keyboard_arrows_without_editing_text() {
    let (mut app, value) = fixture(Some(AreaResize::Both), Direction::LeftToRight, false, "One");
    let start = area(&app);
    app.key("Tab");
    assert_eq!(app.ui().focused(), app.find(role(Role::TextInput)));
    app.key("Tab");
    let id = app.find(corner()).unwrap();
    assert_eq!(app.ui().focused(), Some(id));
    let access = app.ui().access_tree();
    let grip = access.get(id).expect("grip in the accessibility tree");
    assert_eq!(grip.name.as_ref(), "Resize text area");
    assert_eq!(grip.role, mara_ui::AccessRole::Widget(Role::Separator));
    assert!(app.ui().is_focus_visible(id));
    app.key("Right");
    app.key("Shift+Down");
    assert_eq!(
        area(&app).size(),
        Size::new(start.width + 10.0, start.height + 50.0)
    );
    app.key("Left");
    app.key("Up");
    app.key("Up");
    app.key("Shift+Up");
    assert_eq!(area(&app).size(), start.size());
    app.key("x");
    assert_eq!(value.get_untracked(), "One");
}

#[test]
fn rtl_corner_stays_at_the_left_and_width_only_keeps_growing() {
    let (mut app, value) = fixture(
        Some(AreaResize::Width),
        Direction::RightToLeft,
        false,
        "One",
    );
    let start = area(&app);
    let at = grip(&app);
    assert_eq!(at.x, start.x + 9.0);
    app.drag(at, (at.x - 34.0, at.y + 20.0));
    let wide = area(&app);
    assert_eq!(wide.right(), start.right());
    assert_eq!(wide.size(), Size::new(start.width + 34.0, start.height));
    assert_eq!(grip(&app).x, wide.x + 9.0);

    app.key("Tab");
    app.key("Tab");
    app.key("Left");
    app.key("Down");
    assert_eq!(area(&app).size(), Size::new(wide.width + 10.0, wide.height));
    value.set("One\nTwo\nThree\nFour".into());
    app.render();
    assert!(area(&app).height > start.height);
    app.double_click(corner());
    assert_eq!(area(&app).width, start.width);
}

#[test]
fn disabled_corner_ignores_mouse_touch_and_keyboard() {
    let (mut app, value) = fixture(Some(AreaResize::Both), Direction::LeftToRight, true, "One");
    let start = area(&app);
    let at = grip(&app);
    let id = app.find(corner()).unwrap();
    assert!(app.ui().inspect(id).unwrap().is_disabled);
    app.drag(at, (at.x + 24.0, at.y + 40.0));
    app.touch_down(1, at.x, at.y);
    app.touch_move(1, at.x + 24.0, at.y + 40.0);
    app.touch_up(1, at.x + 24.0, at.y + 40.0);
    app.key("Tab");
    assert_ne!(app.ui().focused(), Some(id));
    app.key("Down");
    assert_eq!(area(&app), start);
    assert_eq!(value.get_untracked(), "One");
}

#[test]
fn dragging_a_scrolled_field_keeps_its_viewport_and_scrolls_after_resize() {
    let content = "First\nSecond\nThird\nFourth\nFifth\nSixth\nSeventh\nEighth";
    let (mut app, value) = fixture(
        Some(AreaResize::Height),
        Direction::LeftToRight,
        false,
        content,
    );
    let frame = area(&app);
    let top = app.render().clone();
    app.scroll(role(Role::TextInput), -37.0);
    let scrolled = app.render().clone();
    let x = (frame.x as u32 + 11)..(frame.x as u32 + 65);
    let y = (frame.y as u32 + 9)..(frame.y as u32 + 28);
    let differs = |a: &mara_testing::Pixels, b: &mara_testing::Pixels| {
        x.clone()
            .any(|x| y.clone().any(|y| a.rgb_at(x, y) != b.rgb_at(x, y)))
    };
    assert!(differs(&top, &scrolled));
    let at = grip(&app);
    app.drag(at, (at.x, at.y + 15.0));
    assert_eq!(area(&app).height, frame.height + 15.0);
    assert!(!differs(&scrolled, app.render()));
    app.scroll(role(Role::TextInput), 200.0);
    assert!(!differs(&top, app.render()));
    assert_eq!(value.get_untracked(), content);
}

#[test]
fn a_plain_area_keeps_its_size_without_a_grip() {
    let (mut app, _) = fixture(None, Direction::LeftToRight, false, "One");
    assert!(app.find(corner()).is_none());
    let start = area(&app);
    let at = (start.right() - 8.0, start.bottom() - 8.0);
    app.drag(at, (at.0 + 30.0, at.1 + 40.0));
    assert_eq!(area(&app), start);
}
