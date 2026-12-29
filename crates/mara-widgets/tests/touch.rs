//! The widgets under a finger, with synthetic events.

mod common;

use common::*;
use mara_reactive::{Scope, Signal};
use mara_testing::{Point, Rect, Role, TestApp, role};
use mara_ui::{Element, Overflow, Styled, column, text};
use mara_widgets::{context_menu, menu_item, menu_items, select, slider, text_input};

fn bounds(app: &TestApp, query: impl Into<mara_testing::Query>) -> Rect {
    let id = app.find(query).expect("there");
    app.ui().bounds(id).expect("laid out")
}

fn drag(app: &mut TestApp, from: Point, to: Point) {
    app.touch_down(0, from.x, from.y);
    for i in 1..=5 {
        let t = i as f32 / 5.0;
        app.advance(8);
        app.touch_move(
            0,
            from.x + (to.x - from.x) * t,
            from.y + (to.y - from.y) * t,
        );
    }
    app.touch_up(0, to.x, to.y);
}

/// A slider inside a page that scrolls.
fn settings(cx: Scope) -> (Signal<f32>, Element) {
    let volume = cx.signal(20.0);
    let view = column()
        .width(216.0)
        .height(120.0)
        .overflow(Overflow::Scroll)
        .test_id("page")
        .child(column().height(40.0).shrink(0.0))
        .child(slider(volume).range(0.0, 100.0))
        .child(column().height(400.0).shrink(0.0));
    (volume, view)
}

fn page_offset(app: &TestApp) -> f32 {
    let page = app.ui().find("page").expect("page");
    app.ui().scroll_offset(page).expect("scrolls").y
}

#[test]
fn a_finger_scrolling_past_a_slider_does_not_move_it() {
    let mut m = mount(settings);
    let volume = m.state;
    let knob = bounds(&m.app, role(Role::Slider));
    let y = knob.center().y;
    drag(
        &mut m.app,
        Point::new(150.0, y),
        Point::new(150.0, y - 60.0),
    );
    assert!(page_offset(&m.app) > 30.0);
    assert_eq!(volume.get_untracked(), 20.0);
}

#[test]
fn a_finger_slides_sideways_and_taps_a_slider() {
    let mut m = mount(settings);
    let volume = m.state;
    let y = bounds(&m.app, role(Role::Slider)).center().y;
    drag(&mut m.app, Point::new(60.0, y), Point::new(128.0, y + 20.0));
    assert_eq!(volume.get_untracked(), 50.0);
    assert_eq!(page_offset(&m.app), 0.0, "the page stays");

    m.app.tap(Point::new(178.0, y));
    assert_eq!(volume.get_untracked(), 75.0);
}

fn form(cx: Scope) -> (Signal<String>, Element) {
    let value = cx.signal("one two three".to_owned());
    let view = column()
        .width(240.0)
        .height(100.0)
        .overflow(Overflow::Scroll)
        .test_id("page")
        .child(text_input(value))
        .child(column().height(400.0).shrink(0.0));
    (value, view)
}

#[test]
fn a_tap_places_the_caret_and_a_drag_scrolls_without_focusing() {
    let mut m = mount(form);
    let value = m.state;
    let field = bounds(&m.app, role(Role::TextInput));
    let y = field.center().y;

    drag(&mut m.app, Point::new(60.0, y), Point::new(60.0, y - 50.0));
    assert!(page_offset(&m.app) > 20.0, "the page scrolls");
    assert_eq!(m.app.ui().focused(), None, "no keyboard for a scroll");

    m.app.advance(2000);
    drag(&mut m.app, Point::new(60.0, 30.0), Point::new(60.0, 100.0));
    m.app.advance(2000);
    assert_eq!(page_offset(&m.app), 0.0);
    let field = bounds(&m.app, role(Role::TextInput));
    // Past the end of the text.
    m.app.tap(Point::new(field.right() - 6.0, field.center().y));
    assert_eq!(m.app.ui().focused(), m.app.find(role(Role::TextInput)));
    m.app.type_text("!");
    assert_eq!(value.get_untracked(), "one two three!");
}

#[test]
fn a_long_press_in_a_field_selects_the_word() {
    let mut m = mount(form);
    let value = m.state;
    let field = bounds(&m.app, role(Role::TextInput));
    let at = Point::new(field.x + 16.0, field.center().y);
    m.app.long_press(at);
    m.app.key("Ctrl+C");
    assert_eq!(m.app.clipboard(), Some("one"));
    m.app.type_text("1");
    assert_eq!(value.get_untracked(), "1 two three");
}

#[derive(Clone, Copy)]
struct Picked(Signal<Vec<&'static str>>);

fn files(cx: Scope) -> (Picked, Element) {
    let picked = Picked(cx.signal(Vec::new()));
    let pick = move |name: &'static str| move || picked.0.update(|p| p.push(name));
    let view = column().width(400.0).child(
        context_menu(column().height(120.0).child(text("notes.txt")))
            .item(menu_item("Rename").on_select(pick("rename")))
            .item(
                menu_item("Share")
                    .submenu(menu_items().item(menu_item("Email").on_select(pick("email")))),
            ),
    );
    (picked, view)
}

#[test]
fn a_long_press_opens_a_context_menu_and_taps_work_in_it() {
    let mut m = mount_with(TestApp::builder().size(500.0, 360.0), files);
    let picked = m.state.0;
    m.app.long_press("notes.txt");
    settle(&mut m.app);
    assert_eq!(m.app.find_all(role(Role::Menu)).len(), 1);
    m.app.tap("Share");
    settle(&mut m.app);
    assert_eq!(m.app.find_all(role(Role::Menu)).len(), 2, "a tap opens it");
    m.app.tap("Email");
    settle(&mut m.app);
    assert_eq!(picked.get_untracked(), ["email"]);
    assert_eq!(m.app.find_all(role(Role::Menu)).len(), 0);
}

const CITIES: [&str; 40] = [
    "Ancona", "Basel", "Bern", "Bonn", "Brno", "Cairo", "Cork", "Delft", "Dijon", "Essen", "Faro",
    "Genoa", "Ghent", "Graz", "Halle", "Kiel", "Kyiv", "Lagos", "Leeds", "Liege", "Lima", "Linz",
    "Lodz", "Lyon", "Metz", "Milan", "Nice", "Oslo", "Padua", "Pisa", "Porto", "Quito", "Riga",
    "Rome", "Siena", "Split", "Tartu", "Turin", "Vigo", "Zagreb",
];

fn cities(cx: Scope) -> (Signal<usize>, Element) {
    let city = cx.signal(0);
    let view = column().width(220.0).child(select(city, CITIES));
    (city, view)
}

#[test]
fn a_select_scrolls_under_a_finger_and_a_tap_picks() {
    let mut m = mount_with(TestApp::builder().size(400.0, 400.0), cities);
    let city = m.state;
    m.app.tap(role(Role::ComboBox));
    settle(&mut m.app);
    let list = bounds(&m.app, role(Role::ListBox));
    let x = list.center().x;
    drag(
        &mut m.app,
        Point::new(x, list.bottom() - 20.0),
        Point::new(x, list.y + 20.0),
    );
    settle(&mut m.app);
    assert_eq!(city.get_untracked(), 0, "scrolling picks nothing");
    assert_eq!(m.app.find_all(role(Role::ListBox)).len(), 1);
    let top = bounds(&m.app, role(Role::ListBox)).y;
    let first = bounds(&m.app, "Ancona");
    assert!(first.bottom() <= top, "scrolled away: {first:?}");
    let list = bounds(&m.app, role(Role::ListBox));
    m.app.tap(Point::new(x, list.center().y));
    settle(&mut m.app);
    assert!(city.get_untracked() > 2);
    assert_eq!(m.app.find_all(role(Role::ListBox)).len(), 0);
}
