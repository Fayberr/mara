//! Select and combobox.

mod common;

use common::*;
use mara_reactive::Signal;
use mara_testing::{Role, TestApp, role, role_name};
use mara_ui::{Element, Styled, column};
use mara_widgets::{button, combobox, select};

const CITIES: [&str; 6] = ["Berlin", "Bern", "Lisbon", "Oslo", "Paris", "Tokyo"];

fn city_select(cx: mara_reactive::Scope) -> (Signal<usize>, Element) {
    let city = cx.signal(usize::MAX);
    let view = column()
        .width(220.0)
        .gap(160.0)
        .child(select(city, CITIES).placeholder("Choose a city"))
        .child(button("Below"));
    (city, view)
}

fn options(app: &TestApp) -> Vec<String> {
    app.find_all(role(Role::ListOption))
        .into_iter()
        .map(|id| app.ui().aria_label(id).unwrap_or_default().to_string())
        .collect()
}

fn highlighted(app: &TestApp) -> String {
    app.find_all(role(Role::ListOption))
        .into_iter()
        .find(|&id| value(app, id).contains("highlighted"))
        .and_then(|id| app.ui().aria_label(id))
        .unwrap_or_default()
        .to_string()
}

fn trigger_value(app: &TestApp) -> String {
    let id = app.find(role(Role::ComboBox)).expect("select");
    value(app, id)
}

fn lists(app: &TestApp) -> usize {
    app.find_all(role(Role::ListBox)).len()
}

#[test]
fn a_select_chooses_by_pointer() {
    let mut m = mount_with(TestApp::builder().size(400.0, 400.0), city_select);
    let city = m.state;
    assert!(m.app.find("Choose a city").is_some());
    m.app.click(role(Role::ComboBox));
    settle(&mut m.app);
    assert_eq!(options(&m.app), CITIES);
    m.app.click("Oslo");
    settle(&mut m.app);
    assert_eq!(city.get_untracked(), 3);
    assert_eq!(trigger_value(&m.app), "Oslo");
    assert_eq!(lists(&m.app), 0);
    let select = m.app.find(role(Role::ComboBox)).expect("select");
    assert_eq!(m.app.ui().focused(), Some(select));
    m.app.assert_idle();
    m.app.click(role(Role::ComboBox));
    settle(&mut m.app);
    assert_eq!(highlighted(&m.app), "Oslo", "opens on the choice");
    m.app.click_at(350.0, 350.0);
    settle(&mut m.app);
    assert_eq!(lists(&m.app), 0, "a press outside closes it");
    assert_eq!(city.get_untracked(), 3);
}

#[test]
fn a_select_works_from_the_keyboard() {
    let mut m = mount_with(TestApp::builder().size(400.0, 400.0), city_select);
    let city = m.state;
    m.app.key("Tab");
    m.app.key("Down");
    settle(&mut m.app);
    assert_eq!(highlighted(&m.app), "Berlin");
    m.app.key("Down");
    m.app.key("Down");
    assert_eq!(highlighted(&m.app), "Lisbon");
    m.app.key("Up");
    m.app.key("End");
    assert_eq!(highlighted(&m.app), "Tokyo");
    m.app.key("Down");
    assert_eq!(highlighted(&m.app), "Tokyo", "stops at the end");
    m.app.key("Home");
    m.app.type_text("p");
    assert_eq!(highlighted(&m.app), "Paris");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(city.get_untracked(), 4);
    assert_eq!(lists(&m.app), 0);

    m.app.key("Enter");
    settle(&mut m.app);
    m.app.key("Up");
    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(city.get_untracked(), 4, "Escape keeps the choice");
    let select = m.app.find(role(Role::ComboBox)).expect("select");
    assert_eq!(m.app.ui().focused(), Some(select));
    m.app.assert_idle();
}

#[test]
fn a_list_is_as_wide_as_its_control() {
    let mut m = mount(city_select);
    let control = m.app.find(role(Role::ComboBox)).expect("control");
    let control = m.app.ui().bounds(control).expect("laid out");
    m.app.click(role(Role::ComboBox));
    settle(&mut m.app);
    let list = m.app.find(role(Role::ListBox)).expect("list");
    let list = m.app.ui().bounds(list).expect("laid out");
    assert!(
        (list.width - control.width).abs() < 0.5,
        "{list:?} {control:?}"
    );
    assert!((list.x - control.x).abs() < 0.5);
}

#[test]
fn a_long_list_mounts_only_what_shows() {
    let mut m = mount_with(TestApp::builder().size(400.0, 400.0), |cx| {
        let pick = cx.signal(500);
        let names: Vec<String> = (0..1000).map(|i| format!("Item {i}")).collect();
        let view = column().width(220.0).child(select(pick, names));
        (pick, view)
    });
    let pick = m.state;
    let before = m.app.stats().nodes;
    m.app.click(role(Role::ComboBox));
    settle(&mut m.app);
    assert!(options(&m.app).len() < 30, "{}", options(&m.app).len());
    assert!(m.app.stats().nodes < before + 200);
    assert_eq!(highlighted(&m.app), "Item 500");
    let shown = |app: &TestApp, label: &str| {
        let Some(id) = app.find(role_name(Role::ListOption, label)) else {
            return false;
        };
        let list = app.find(role(Role::ListBox)).expect("list");
        let row = app.ui().bounds(id).expect("laid out");
        let list = app.ui().bounds(list).expect("laid out");
        row.y >= list.y && row.bottom() <= list.bottom()
    };
    assert!(shown(&m.app, "Item 500"), "scrolled to the choice");
    m.app.key("End");
    settle(&mut m.app);
    assert!(shown(&m.app, "Item 999"));
    m.app.key("Home");
    settle(&mut m.app);
    assert!(shown(&m.app, "Item 0"));
    for _ in 0..12 {
        m.app.key("Down");
    }
    settle(&mut m.app);
    assert!(shown(&m.app, "Item 12"), "the highlight stays in view");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(pick.get_untracked(), 12);
    m.app.assert_idle();
}

fn city_box(cx: mara_reactive::Scope) -> ((Signal<String>, Signal<Vec<usize>>), Element) {
    let city = cx.signal(String::new());
    let chosen = cx.signal(Vec::new());
    let view = column()
        .width(240.0)
        .gap(200.0)
        .child(
            combobox(city, CITIES)
                .placeholder("City")
                .on_change(move |i| chosen.update(|c| c.push(i))),
        )
        .child(button("Next"));
    ((city, chosen), view)
}

#[test]
fn typing_narrows_a_combobox_and_enter_picks() {
    let mut m = mount_with(TestApp::builder().size(400.0, 420.0), city_box);
    let (city, chosen) = m.state;
    m.app.click(role(Role::TextInput));
    assert_eq!(lists(&m.app), 0, "focusing alone does not open it");
    m.app.type_text("be");
    settle(&mut m.app);
    assert_eq!(options(&m.app), ["Berlin", "Bern"]);
    assert_eq!(highlighted(&m.app), "Berlin");
    let field = m.app.find(role(Role::TextInput)).expect("field");
    assert_eq!(
        m.app.ui().focused(),
        Some(field),
        "typing stays in the field"
    );
    m.app.key("Down");
    assert_eq!(highlighted(&m.app), "Bern");
    m.app.key("Enter");
    settle(&mut m.app);
    assert_eq!(city.get_untracked(), "Bern");
    assert_eq!(chosen.get_untracked(), [1]);
    assert_eq!(lists(&m.app), 0);

    // The down arrow shows everything again, with the choice marked.
    m.app.key("Down");
    settle(&mut m.app);
    assert_eq!(options(&m.app).len(), CITIES.len());
    assert_eq!(highlighted(&m.app), "Bern");
    m.app.key("Escape");
    settle(&mut m.app);
    assert_eq!(lists(&m.app), 0);
    assert_eq!(city.get_untracked(), "Bern");
}

#[test]
fn a_combobox_row_is_clickable_and_nothing_matching_is_said() {
    let mut m = mount_with(TestApp::builder().size(400.0, 420.0), city_box);
    let (city, chosen) = m.state;
    m.app.click(role(Role::TextInput));
    m.app.type_text("zz");
    settle(&mut m.app);
    assert!(m.app.find("No matches").is_some());
    m.app.key("Enter");
    assert_eq!(city.get_untracked(), "zz", "free text stays");
    m.app.key("Ctrl+A");
    m.app.type_text("o");
    settle(&mut m.app);
    assert_eq!(options(&m.app), ["Lisbon", "Oslo", "Tokyo"]);
    m.app.click("Tokyo");
    settle(&mut m.app);
    assert_eq!(city.get_untracked(), "Tokyo");
    assert_eq!(chosen.get_untracked(), [5]);
    let field = m.app.find(role(Role::TextInput)).expect("field");
    assert_eq!(m.app.ui().focused(), Some(field));

    m.app.click(role_name(Role::Button, "Next"));
    assert_eq!(lists(&m.app), 0);
}

#[test]
fn the_arrow_opens_a_combobox_and_leaving_closes_it() {
    let mut m = mount_with(TestApp::builder().size(400.0, 420.0), city_box);
    m.app.click(role_name(Role::Button, "Show options"));
    settle(&mut m.app);
    assert_eq!(options(&m.app).len(), CITIES.len());
    let field = m.app.find(role(Role::TextInput)).expect("field");
    assert_eq!(m.app.ui().focused(), Some(field), "focus went to the text");
    m.app.key("Tab");
    settle(&mut m.app);
    assert_eq!(lists(&m.app), 0);
}

#[test]
fn rtl_select_and_combobox_pick_from_popups_at_their_reading_start() {
    use mara_ui::{Align, Direction};

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(500.0, 360.0), move |cx| {
            let city = cx.signal(0);
            let search = cx.signal(String::new());
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            let view = column()
                .align(Align::Center)
                .gap(80.0)
                .direction(dir)
                .child(
                    select(city, ["ירושלים", "חיפה", "תל אביב"])
                        .width(200.0)
                        .popup_width(240.0),
                )
                .child(
                    combobox(search, ["ירושלים", "חיפה", "תל אביב"])
                        .width(200.0)
                        .popup_width(240.0),
                );
            ((city, search), view)
        });
        let (city, search) = m.state;
        let bounds = |app: &TestApp, role| {
            app.ui()
                .bounds(app.find(mara_testing::role(role)).expect("control"))
                .expect("bounds")
        };
        let aligned = |trigger: mara_types::Rect, list: mara_types::Rect| {
            let gap = if rtl {
                trigger.right() - list.right()
            } else {
                list.x - trigger.x
            };
            assert!(gap.abs() <= 5.0, "{trigger:?} {list:?}");
        };
        m.app.click(role(Role::ComboBox));
        settle(&mut m.app);
        aligned(
            bounds(&m.app, Role::ComboBox),
            bounds(&m.app, Role::ListBox),
        );
        m.app.click(role_name(Role::ListOption, "תל אביב"));
        assert_eq!(city.get(), 2);

        m.app.click(role(Role::TextInput));
        m.app.type_text("ח");
        settle(&mut m.app);
        aligned(
            bounds(&m.app, Role::TextInput),
            bounds(&m.app, Role::ListBox),
        );
        assert_eq!(options(&m.app), ["חיפה"]);
        m.app.key("Enter");
        assert_eq!(search.get(), "חיפה");
    }
}
