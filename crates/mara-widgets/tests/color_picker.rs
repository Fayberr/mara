//! Color pickers: exact values, gray keeping its hue, keys, pointer, fields,
//! swatches and what a screen reader hears.

mod common;

use common::{Settled, mount_with, settle};
use mara_reactive::Signal;
use mara_testing::{Damage, NodeId, Role, TestApp, role, role_name};
use mara_types::{PointerButton, PointerEventKind};
use mara_ui::{Color, Element, IntoElement, Rect};
use mara_widgets::color_picker;

#[derive(Clone, Copy)]
struct State {
    color: Signal<Color>,
    changes: Signal<u32>,
}

const BLUE: Color = Color::rgb8(0x34, 0x65, 0xd9);
const AREA: &str = "Saturation and brightness";

fn view(cx: mara_reactive::Scope) -> (State, Element) {
    let s = State {
        color: cx.signal(BLUE),
        changes: cx.signal(0),
    };
    let picker = color_picker(s.color)
        .swatches([
            Color::hex(0xff0000),
            Color::hex(0x00ff00),
            Color::hex(0x808080),
        ])
        .on_change(move |_| s.changes.update(|c| *c += 1));
    (s, picker.into_element())
}

fn app() -> common::Mounted<State> {
    let mut m = mount_with(
        TestApp::builder().size(300.0, 420.0).verify_damage(true),
        view,
    );
    settle(&mut m.app);
    m
}

fn press(app: &mut TestApp, keys: &str) {
    app.key(keys);
    settle(app);
}

fn part(app: &TestApp, kind: Role, name: &str) -> NodeId {
    app.find(role_name(kind, name)).expect(name)
}

fn bounds(app: &TestApp, name: &str) -> Rect {
    let id = part(app, Role::Slider, name);
    app.ui().bounds(id).expect("laid out")
}

fn said(app: &TestApp, kind: Role, name: &str) -> String {
    common::value(app, part(app, kind, name))
}

fn drag(app: &mut TestApp, from: (f32, f32), to: (f32, f32)) {
    let primary = PointerButton::Primary;
    common::mouse(app, PointerEventKind::Down(primary), from.0, from.1);
    common::mouse(app, PointerEventKind::Move, to.0, to.1);
    common::mouse(app, PointerEventKind::Up(primary), to.0, to.1);
    settle(app);
}

fn eight_bit(color: Color) -> [u8; 4] {
    [color.r, color.g, color.b, color.a].map(|c| (c * 255.0).round() as u8)
}

#[test]
fn what_the_app_sets_is_what_it_reads() {
    let mut m = app();
    for color in [
        Color::new(0.123_456, 0.654_321, 0.000_1, 0.333_3),
        Color::new(0.5, 0.5, 0.5, 0.0),
        Color::BLACK,
        BLUE,
    ] {
        m.state.color.set(color);
        settle(&mut m.app);
        assert_eq!(m.state.color.get(), color);
    }
    m.app.assert_idle_after_settling();
    // Visiting every part and field writes nothing.
    for _ in 0..14 {
        press(&mut m.app, "Tab");
    }
    assert_eq!(m.state.color.get(), BLUE);
    assert_eq!(m.state.changes.get(), 0);
}

#[test]
fn the_area_and_sliders_are_walked_with_the_keys() {
    let mut m = app();
    press(&mut m.app, "Tab");
    assert_eq!(
        said(&m.app, Role::Slider, AREA),
        "Saturation 76%, Brightness 85%"
    );
    press(&mut m.app, "Right");
    press(&mut m.app, "Down");
    assert_eq!(
        said(&m.app, Role::Slider, AREA),
        "Saturation 77%, Brightness 84%"
    );
    press(&mut m.app, "Shift+Left");
    press(&mut m.app, "PageUp");
    assert_eq!(
        said(&m.app, Role::Slider, AREA),
        "Saturation 67%, Brightness 94%"
    );
    press(&mut m.app, "Home");
    assert_eq!(
        said(&m.app, Role::Slider, AREA),
        "Saturation 0%, Brightness 94%"
    );
    assert_eq!(
        said(&m.app, Role::Slider, "Hue"),
        "222",
        "gray keeps the hue"
    );
    press(&mut m.app, "End");
    for _ in 0..10 {
        press(&mut m.app, "PageDown");
    }
    assert_eq!(m.state.color.get(), Color::new(0.0, 0.0, 0.0, 1.0));
    assert_eq!(
        said(&m.app, Role::Slider, "Hue"),
        "222",
        "black keeps it too"
    );
    assert_eq!(
        said(&m.app, Role::Slider, AREA),
        "Saturation 100%, Brightness 0%"
    );
    press(&mut m.app, "Tab");
    press(&mut m.app, "Home");
    assert_eq!(said(&m.app, Role::Slider, "Hue"), "0");
    press(&mut m.app, "End");
    assert_eq!(said(&m.app, Role::Slider, "Hue"), "360");
    press(&mut m.app, "Shift+Left");
    assert_eq!(said(&m.app, Role::Slider, "Hue"), "350");
    press(&mut m.app, "Tab");
    press(&mut m.app, "Left");
    press(&mut m.app, "PageDown");
    assert_eq!(said(&m.app, Role::Slider, "Alpha"), "89%");
    assert!((m.state.color.get().a - 0.89).abs() < 0.001);
}

#[test]
fn a_drag_moves_the_thumb_and_stops_at_the_edges() {
    let mut m = app();
    let area = bounds(&m.app, AREA);
    drag(&mut m.app, (area.x + 40.0, area.y + 40.0), (900.0, -50.0));
    // Right and up out of the area: full saturation and brightness of the hue.
    let [r, _, b, a] = eight_bit(m.state.color.get());
    assert_eq!((r, b, a), (0, 255, 255));
    assert!(m.state.changes.get() >= 2);
    let hue = bounds(&m.app, "Hue");
    let y = hue.y + hue.height / 2.0;
    drag(&mut m.app, (hue.x + 5.0, y), (hue.x - 40.0, y));
    assert_eq!(eight_bit(m.state.color.get()), [255, 0, 0, 255]);
    let alpha = bounds(&m.app, "Alpha");
    let y = alpha.y + alpha.height / 2.0;
    drag(
        &mut m.app,
        (alpha.x + 5.0, y),
        (alpha.x + alpha.width / 2.0, y),
    );
    assert!((m.state.color.get().a - 0.5).abs() < 0.01);
    assert!(matches!(
        m.app.last_damage(),
        Damage::Rects(_) | Damage::None
    ));
    // A move without the button does nothing.
    let before = m.state.color.get();
    m.app.move_to(area.x + 10.0, area.y + 10.0);
    settle(&mut m.app);
    assert_eq!(m.state.color.get(), before);
}

#[test]
fn the_hex_field_and_the_numbers_change_only_when_finished() {
    let mut m = app();
    let hex = part(&m.app, Role::TextInput, "Hex color");
    assert_eq!(common::value(&m.app, hex), "#3465D9");
    let click = |app: &mut TestApp| {
        app.click(role_name(Role::TextInput, "Hex color"));
        app.key("Ctrl+A");
    };
    click(&mut m.app);
    m.app.type_text("ff8000");
    assert_eq!(m.state.color.get(), BLUE, "not before it is finished");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.color.get(), Color::hex(0xff8000));
    click(&mut m.app);
    m.app.type_text("#00ff0080");
    press(&mut m.app, "Enter");
    assert_eq!(eight_bit(m.state.color.get()), [0, 255, 0, 128]);
    for wrong in ["12", "zzz"] {
        click(&mut m.app);
        m.app.type_text(wrong);
        press(&mut m.app, "Enter");
        assert_eq!(common::value(&m.app, hex), "#00FF0080", "{wrong}");
    }
    click(&mut m.app);
    m.app.type_text("123456");
    press(&mut m.app, "Escape");
    assert_eq!(common::value(&m.app, hex), "#00FF0080");
    m.app.click(role_name(Role::SpinButton, "Red"));
    m.app.key("Ctrl+A");
    m.app.type_text("200");
    press(&mut m.app, "Enter");
    assert_eq!(eight_bit(m.state.color.get()), [200, 255, 0, 128]);
    press(&mut m.app, "Up");
    assert_eq!(eight_bit(m.state.color.get()), [201, 255, 0, 128]);
    assert_eq!(said(&m.app, Role::SpinButton, "Alpha"), "50");
}

#[test]
fn swatches_are_one_tab_stop_walked_with_the_arrows() {
    let mut m = app();
    let red = role_name(Role::Radio, "#FF0000");
    m.app.click(red);
    settle(&mut m.app);
    assert_eq!(m.state.color.get(), Color::hex(0xff0000));
    press(&mut m.app, "Right");
    press(&mut m.app, "Right");
    assert_eq!(
        m.state.color.get(),
        Color::hex(0xff0000),
        "walking takes none"
    );
    press(&mut m.app, "Enter");
    assert_eq!(m.state.color.get(), Color::hex(0x808080));
    assert_eq!(said(&m.app, Role::Slider, "Hue"), "0");
    let selected: Vec<_> = m
        .app
        .ui()
        .access_tree()
        .iter()
        .filter(|n| n.state.selected)
        .map(|n| n.name.to_string())
        .collect();
    assert_eq!(selected, ["#808080"]);
    assert_eq!(m.app.find_all(role(Role::Radio)).len(), 3);
}

#[test]
fn without_alpha_the_value_keeps_its_own() {
    let mut m = mount_with(TestApp::builder().size(300.0, 420.0), |cx| {
        let color = cx.signal(BLUE.with_alpha(0.25));
        (color, color_picker(color).alpha(false).into_element())
    });
    settle(&mut m.app);
    assert!(m.app.find(role_name(Role::Slider, "Alpha")).is_none());
    assert!(m.app.find(role_name(Role::SpinButton, "Alpha")).is_none());
    m.app.click(role_name(Role::TextInput, "Hex color"));
    m.app.key("Ctrl+A");
    m.app.type_text("ff000080");
    press(&mut m.app, "Enter");
    assert_eq!(m.state.get(), Color::hex(0xff0000).with_alpha(0.25));
}

#[test]
fn own_parts_keep_the_behaviour() {
    use mara_ui::{Styled, column, text};
    let mut m = mount_with(TestApp::builder().size(300.0, 420.0), |cx| {
        let color = cx.signal(BLUE);
        let view = color_picker(color)
            .track_view(|t| column().height(20.0).child(text(format!("{:?}", t.part()))))
            .thumb_view(|_| text("o"));
        (color, view.into_element())
    });
    settle(&mut m.app);
    assert!(m.app.find("Hue").is_some());
    press(&mut m.app, "Tab");
    press(&mut m.app, "Right");
    assert_ne!(m.state.get(), BLUE);
}

#[test]
fn rtl_color_sliders_mirror_but_the_color_area_keeps_its_axis() {
    use mara_ui::{Direction, Styled};

    for rtl in [false, true] {
        let mut m = mount_with(TestApp::builder().size(300.0, 420.0), move |cx| {
            let (s, view) = view(cx);
            let dir = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (s, view.direction(dir))
        });
        let area = bounds(&m.app, AREA);
        m.app.click_at(area.center().x, area.center().y);
        press(&mut m.app, "Right");
        assert_eq!(
            said(&m.app, Role::Slider, AREA),
            "Saturation 51%, Brightness 50%"
        );

        let alpha = bounds(&m.app, "Alpha");
        m.app.click_at(alpha.center().x, alpha.center().y);
        press(&mut m.app, "Right");
        assert_eq!(
            said(&m.app, Role::Slider, "Alpha"),
            if rtl { "49%" } else { "51%" }
        );
        let start = if rtl { alpha.right() } else { alpha.x };
        let direction = if rtl { -1.0 } else { 1.0 };
        drag(
            &mut m.app,
            (alpha.center().x, alpha.center().y),
            (start + direction * 0.25 * alpha.width, alpha.center().y),
        );
        assert_eq!(said(&m.app, Role::Slider, "Alpha"), "25%");
    }
}

#[test]
fn a_color_from_the_screen_is_taken_and_a_canceled_pick_is_not() {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};
    let answers = Rc::new(RefCell::new(VecDeque::from([
        None,
        Some(Color::hex(0x1a7c44)),
    ])));
    let asked = answers.clone();
    let mut m = mount_with(TestApp::builder().size(300.0, 420.0), move |cx| {
        let s = State {
            color: cx.signal(BLUE.with_alpha(0.5)),
            changes: cx.signal(0),
        };
        let asked = asked.clone();
        let picker = color_picker(s.color)
            .pipette("Pick from the screen", move || {
                let answer = asked.borrow_mut().pop_front().flatten();
                // The user takes a while.
                async move {
                    mara_reactive::sleep(std::time::Duration::from_secs(2)).await;
                    answer
                }
            })
            .on_change(move |_| s.changes.update(|c| *c += 1));
        (s, picker.into_element())
    });
    let button = || role_name(Role::Button, "Pick from the screen");
    m.app.click(button());
    m.app.advance(100);
    m.app.click(button());
    assert_eq!(answers.borrow().len(), 1, "one pick at a time");
    m.app.advance(3000);
    assert_eq!(m.state.color.get_untracked(), BLUE.with_alpha(0.5));
    assert_eq!(m.state.changes.get_untracked(), 0);

    m.app.click(button());
    m.app.advance(3000);
    assert!(answers.borrow().is_empty());
    let taken = Color::hex(0x1a7c44).with_alpha(0.5);
    assert_eq!(m.state.color.get_untracked(), taken);
    assert_eq!(m.state.changes.get_untracked(), 1);
}
