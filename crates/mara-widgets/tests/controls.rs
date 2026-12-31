//! Buttons, toggles, sliders, tabs and links through real events.

mod common;

use common::*;
use mara_reactive::Signal;
use mara_scene::host::WindowContent;
use mara_testing::{Role, TestApp, Wakeup, role, role_name};
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};
use mara_ui::{AccessAction, AccessRole, Element, Interactive, Styled, column, row, text};
use mara_widgets::{
    Theme, avatar, badge, button, checkbox, icon_button, icons, link, progress, radio_group,
    range_slider, segmented, slider, switch, tabs,
};
use std::cell::Cell;
use std::rc::Rc;

fn button_row(cx: mara_reactive::Scope) -> ((Signal<u32>, Signal<bool>), Element) {
    let clicks = cx.signal(0);
    let busy = cx.signal(false);
    let view = row()
        .gap(8.0)
        .child(
            button("Save")
                .primary()
                .loading(busy)
                .on_click(move || clicks.update(|n| *n += 1)),
        )
        .child(
            button("Never")
                .disabled(true)
                .on_click(move || clicks.update(|n| *n += 100)),
        )
        .child(icon_button(icons::TRASH, "Delete").on_click(move || clicks.update(|n| *n += 1000)));
    ((clicks, busy), view)
}

#[test]
fn buttons_click_by_pointer_and_keyboard() {
    let mut m = mount(button_row);
    let (clicks, _) = m.state;
    m.app.click(role_name(Role::Button, "Save"));
    assert_eq!(clicks.get_untracked(), 1);
    m.app.key("Enter");
    m.app.key("Space");
    assert_eq!(clicks.get_untracked(), 3, "the clicked button has focus");
    m.app.click(role_name(Role::Button, "Delete"));
    assert_eq!(clicks.get_untracked(), 1003);
}

#[test]
fn a_disabled_button_takes_neither_clicks_nor_focus() {
    let mut m = mount(button_row);
    let (clicks, _) = m.state;
    m.app.click(role_name(Role::Button, "Never"));
    assert_eq!(clicks.get_untracked(), 0);
    m.app.key("Tab");
    m.app.key("Tab");
    let focused = m.app.ui().focused().expect("something has focus");
    assert_eq!(m.app.ui().aria_label(focused).as_deref(), Some("Delete"));
}

#[test]
fn a_loading_button_spins_and_ignores_clicks() {
    let mut m = mount(button_row);
    let (clicks, busy) = m.state;
    settle(&mut m.app);
    m.app.assert_idle();
    busy.set(true);
    m.app.render();
    m.app.click(role_name(Role::Button, "Save"));
    m.app.key("Enter");
    assert_eq!(clicks.get_untracked(), 0);
    assert_eq!(m.app.wakeup(), Wakeup::NextFrame, "the spinner turns");
    let bounds = |app: &TestApp| {
        let id = app.find(role_name(Role::Button, "Save")).expect("button");
        app.ui().bounds(id).expect("laid out")
    };
    let area = bounds(&m.app);
    let spinner_side = |app: &TestApp| -> Vec<[u8; 3]> {
        (0..20)
            .flat_map(|x| (0..20).map(move |y| (x, y)))
            .map(|(x, y)| pixel(app, area.x + 6.0 + x as f32, area.y + 6.0 + y as f32))
            .collect()
    };
    let before = spinner_side(&m.app);
    m.app.advance(230);
    assert_ne!(before, spinner_side(&m.app), "the arc moved");

    busy.set(false);
    m.app.render();
    settle(&mut m.app);
    m.app.assert_idle();
    m.app.click(role_name(Role::Button, "Save"));
    assert_eq!(clicks.get_untracked(), 1);
}

#[test]
fn hover_and_keyboard_focus_show() {
    let mut m = mount(button_row);
    let id = m
        .app
        .find(role_name(Role::Button, "Never"))
        .expect("button");
    let save = m.app.find(role_name(Role::Button, "Save")).expect("button");
    let b = m.app.ui().bounds(save).expect("laid out");
    let _ = id;
    let fill = pixel(&m.app, b.x + 4.0, b.center().y);
    m.app.hover(role_name(Role::Button, "Save"));
    settle(&mut m.app);
    assert!(
        differs(fill, pixel(&m.app, b.x + 4.0, b.center().y)),
        "hover"
    );
    m.app.move_to(300.0, 200.0);
    settle(&mut m.app);
    assert_eq!(fill, pixel(&m.app, b.x + 4.0, b.center().y));

    let outside = pixel(&m.app, b.x - 2.0, b.center().y);
    m.app.key("Tab");
    settle(&mut m.app);
    let ring = pixel(&m.app, b.x - 2.0, b.center().y);
    assert!(differs(outside, ring), "focus ring outside the button");
    assert!(
        i32::from(ring[2]) > i32::from(ring[0]) + 30,
        "in the accent color: {ring:?}"
    );
}

#[test]
fn checkbox_toggles_by_label_and_space() {
    let mut m = mount(|cx| {
        let on = cx.signal(false);
        let seen = cx.signal(Vec::new());
        let view = column().child(
            checkbox(on)
                .label("Remember me")
                .on_change(move |v| seen.update(|s| s.push(v))),
        );
        ((on, seen), view)
    });
    let (on, seen) = m.state;
    let box_id = m
        .app
        .find(role_name(Role::Checkbox, "Remember me"))
        .expect("box");
    assert_eq!(value(&m.app, box_id), "unchecked");
    m.app.click("Remember me");
    assert!(on.get_untracked());
    assert_eq!(value(&m.app, box_id), "checked");
    m.app.click(role(Role::Checkbox));
    assert!(!on.get_untracked(), "one toggle per click on the box");
    m.app.key("Space");
    assert_eq!(seen.get_untracked(), [true, false, true]);

    // The check mark is drawn, and gone again after unchecking.
    settle(&mut m.app);
    let b = m.app.ui().bounds(box_id).expect("laid out");
    // The thin diagonal does not cover an entire device pixel at this size.
    let near_white = (2..14).any(|x| {
        (2..14).any(|y| {
            pixel(&m.app, b.x + x as f32, b.y + y as f32)
                .into_iter()
                .all(|channel| channel >= 250)
        })
    });
    assert!(near_white, "a white mark on the accent fill");
    let accent = pixel(&m.app, b.x + 2.0, b.y + 8.0);
    assert!(
        i32::from(accent[2]) > i32::from(accent[0]) + 60,
        "{accent:?}"
    );
}

#[test]
fn a_mixed_checkbox_says_so_and_checks_on_click() {
    let mut m = mount(|cx| {
        let all = cx.signal(false);
        let some = cx.signal(true);
        let view = column().child(
            checkbox(all)
                .label("Select all")
                .mixed(move || some.get() && !all.get()),
        );
        ((all, some), view)
    });
    let (all, _) = m.state;
    let id = m.app.find(role(Role::Checkbox)).expect("box");
    assert_eq!(value(&m.app, id), "mixed");
    m.app.click("Select all");
    assert!(all.get_untracked());
    assert_eq!(value(&m.app, id), "checked");
}

fn switch_view(cx: mara_reactive::Scope) -> (Signal<bool>, Element) {
    let on = cx.signal(false);
    (on, column().child(switch(on).label("Wi-Fi")))
}

/// Where the white knob of the switch is, as its leftmost pixel.
fn knob_left(app: &TestApp) -> f32 {
    let id = app.find(role(Role::Switch)).expect("switch");
    let b = app.ui().bounds(id).expect("laid out");
    (0..b.width as u32)
        .find(|&x| {
            let [r, g, blue] = pixel(app, b.x + x as f32, b.center().y);
            r > 240 && g > 240 && blue > 240
        })
        .expect("a knob") as f32
}

#[test]
fn the_switch_knob_glides_across() {
    let mut m = mount(switch_view);
    let on = m.state;
    settle(&mut m.app);
    let off_at = knob_left(&m.app);
    m.app.click("Wi-Fi");
    assert!(on.get_untracked());
    assert_eq!(m.app.wakeup(), Wakeup::NextFrame, "moving");
    m.app.advance(48);
    let midway = knob_left(&m.app);
    settle(&mut m.app);
    let on_at = knob_left(&m.app);
    assert!(
        off_at < midway && midway < on_at,
        "{off_at} {midway} {on_at}"
    );
    assert!((on_at - off_at - 14.0).abs() <= 1.0);
    m.app.assert_idle();
}

#[test]
fn reduced_motion_jumps_to_the_end() {
    let mut m = mount_with(
        TestApp::builder().size(360.0, 200.0).reduced_motion(true),
        switch_view,
    );
    let off_at = knob_left(&m.app);
    m.app.click("Wi-Fi");
    assert!((knob_left(&m.app) - off_at - 14.0).abs() <= 1.0, "at once");
    m.app.assert_idle();
}

#[test]
fn radio_buttons_follow_clicks_and_arrows() {
    let mut m = mount(|cx| {
        let plan = cx.signal(0);
        let seen = cx.signal(Vec::new());
        let view = column()
            .gap(12.0)
            .child(
                radio_group(plan, ["Free", "Team", "Business"])
                    .on_change(move |i| seen.update(|s| s.push(i))),
            )
            .child(button("After"));
        ((plan, seen), view)
    });
    let (plan, seen) = m.state;
    let radio = |app: &TestApp, name| app.find(role_name(Role::Radio, name)).expect("radio");
    m.app.click("Team");
    assert_eq!(plan.get_untracked(), 1);
    assert_eq!(value(&m.app, radio(&m.app, "Team")), "selected");
    assert_eq!(value(&m.app, radio(&m.app, "Free")), "not selected");

    m.app.key("Tab");
    m.app.key("Shift+Tab");
    assert_eq!(m.app.ui().focused(), Some(radio(&m.app, "Team")));
    m.app.key("Down");
    assert_eq!(plan.get_untracked(), 2);
    assert_eq!(m.app.ui().focused(), Some(radio(&m.app, "Business")));
    m.app.key("Down");
    assert_eq!(plan.get_untracked(), 0, "wraps around");
    m.app.key("Up");
    assert_eq!(seen.get_untracked(), [1, 2, 0, 2]);
    // The group is one stop: Tab leaves it.
    m.app.key("Tab");
    let next = m.app.ui().focused().expect("focus");
    assert_eq!(m.app.ui().role(next), Some(Role::Button));
}

fn volume(cx: mara_reactive::Scope) -> (Signal<f32>, Element) {
    let value = cx.signal(20.0);
    let view = column()
        .width(216.0)
        .child(slider(value).range(0.0, 100.0).step(5.0));
    (value, view)
}

#[test]
fn a_slider_drag_that_is_taken_away_stops_following() {
    let mut m = mount(volume);
    let v = m.state;
    let knob = m.app.find(role(Role::Slider)).expect("knob");
    let y = m.app.ui().bounds(knob).expect("laid out").center().y;
    let x = |t: f32| 20.0 + 8.0 + t * 200.0;
    let send = |app: &mut TestApp, kind, at_x| {
        app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
            PointerId::MOUSE,
            kind,
            PointerType::Mouse,
            mara_testing::Point::new(at_x, y),
            Modifiers::NONE,
        )));
    };
    let primary = PointerButton::Primary;
    let secondary = PointerButton::Secondary;
    send(&mut m.app, PointerEventKind::Down(primary), x(0.5));
    // Another button going down and up does not end the drag.
    send(&mut m.app, PointerEventKind::Down(secondary), x(0.5));
    send(&mut m.app, PointerEventKind::Up(secondary), x(0.5));
    send(&mut m.app, PointerEventKind::Move, x(0.8));
    assert_eq!(v.get_untracked(), 80.0);
    // Losing the window does, with no release ever arriving.
    m.app.ui_mut().handle(WindowEvent::Focused(false));
    m.app.ui_mut().handle(WindowEvent::Focused(true));
    send(&mut m.app, PointerEventKind::Move, x(0.2));
    assert_eq!(v.get_untracked(), 80.0);
}

#[test]
fn slider_follows_the_pointer_in_steps() {
    let mut m = mount(volume);
    let v = m.state;
    // 200 px of travel after the knob's radius at each end.
    let knob = m.app.find(role(Role::Slider)).expect("knob");
    let y = m.app.ui().bounds(knob).expect("laid out").center().y;
    let x = |t: f32| 20.0 + 8.0 + t * 200.0;
    m.app.click_at(x(0.52), y);
    assert_eq!(v.get_untracked(), 50.0);
    assert_eq!(value(&m.app, knob), "50");
    m.app.drag(
        mara_testing::Point::new(x(0.5), y),
        mara_testing::Point::new(x(0.9), y + 60.0),
    );
    assert_eq!(v.get_untracked(), 90.0, "keeps following outside the track");
    m.app.drag(
        mara_testing::Point::new(x(0.9), y),
        mara_testing::Point::new(-50.0, y),
    );
    assert_eq!(v.get_untracked(), 0.0);
    m.app.move_to(x(0.7), y);
    assert_eq!(v.get_untracked(), 0.0, "not after the button is up");
}

#[test]
fn slider_keys() {
    let mut m = mount(volume);
    let v = m.state;
    m.app.key("Tab");
    for (key, expected) in [
        ("Right", 25.0),
        ("Up", 30.0),
        ("Left", 25.0),
        ("Down", 20.0),
        ("End", 100.0),
        ("Right", 100.0),
        ("Home", 0.0),
        ("PageUp", 50.0),
        ("PageDown", 0.0),
    ] {
        m.app.key(key);
        assert_eq!(v.get_untracked(), expected, "after {key}");
    }
}

fn range_pair(from: f32, to: f32, gap: f32) -> Mounted<[Signal<f32>; 3]> {
    mount(move |cx| {
        let from = cx.signal(from);
        let to = cx.signal(to);
        let reported = cx.signal(0.0);
        let control = range_slider(from, to)
            .range(0.0, 100.0)
            .step(5.0)
            .min_distance(gap)
            .width(216.0)
            .on_change(move |a, b| reported.set(a * 1000.0 + b));
        ([from, to, reported], column().child(control))
    })
}

#[test]
fn range_slider_pointer_selects_the_nearer_handle_and_keeps_it() {
    let mut m = range_pair(25.0, 75.0, 0.0);
    m.app.click_at(92.0, 30.0);
    assert_eq!(m.state.map(|v| v.get_untracked()), [30.0, 75.0, 30_075.0]);
    m.app.click_at(158.0, 30.0);
    assert_eq!(m.state.map(|v| v.get_untracked()), [30.0, 65.0, 30_065.0]);
    m.app.drag(
        mara_testing::Point::new(88.0, 30.0),
        mara_testing::Point::new(235.0, 30.0),
    );
    assert_eq!(m.state.map(|v| v.get_untracked()), [65.0, 65.0, 65_065.0]);
}

#[test]
fn range_slider_resolves_equal_handles_in_the_drag_direction() {
    let mut m = range_pair(50.0, 50.0, 0.0);
    m.app.click_at(68.0, 30.0);
    assert_eq!(m.state.map(|v| v.get_untracked()), [20.0, 50.0, 20_050.0]);
    m.state[0].set(50.0);
    m.app.drag(
        mara_testing::Point::new(125.0, 30.0),
        mara_testing::Point::new(68.0, 30.0),
    );
    assert_eq!(m.state.map(|v| v.get_untracked()), [20.0, 50.0, 20_050.0]);
    m.state[0].set(50.0);
    m.app.drag(
        mara_testing::Point::new(131.0, 30.0),
        mara_testing::Point::new(188.0, 30.0),
    );
    assert_eq!(m.state.map(|v| v.get_untracked()), [50.0, 80.0, 50_080.0]);
}

#[test]
fn equal_handles_at_the_end_come_apart_after_a_twitch_outwards() {
    let mut m = range_pair(100.0, 100.0, 0.0);
    let mouse = |app: &mut TestApp, kind, x| common::mouse(app, kind, x, 30.0);
    mouse(
        &mut m.app,
        PointerEventKind::Down(PointerButton::Primary),
        228.0,
    );
    mouse(&mut m.app, PointerEventKind::Move, 230.0);
    assert_eq!(m.state.map(|v| v.get_untracked()), [100.0, 100.0, 0.0]);
    mouse(&mut m.app, PointerEventKind::Move, 128.0);
    assert_eq!(m.state.map(|v| v.get_untracked()), [50.0, 100.0, 50_100.0]);
    mouse(
        &mut m.app,
        PointerEventKind::Up(PointerButton::Primary),
        128.0,
    );

    m.state[0].set(100.0);
    m.app.click_at(228.0, 30.0);
    let handles = m.app.find_all(role(Role::Slider));
    assert_eq!(m.app.ui().focused(), Some(handles[0]));
    m.state[0].set(50.0);
    m.state[1].set(50.0);
    m.app.click_at(128.0, 30.0);
    assert_eq!(m.app.ui().focused(), Some(handles[1]));
}

#[test]
fn range_slider_vertical_touch_taps_and_drags() {
    let mut m = mount(|cx| {
        let from = cx.signal(25.0);
        let to = cx.signal(75.0);
        let control = range_slider(from, to)
            .vertical()
            .height(216.0)
            .range(0.0, 100.0)
            .step(5.0);
        ([from, to], column().child(control))
    });
    let x = 30.0;
    m.app.touch_down(0, x, 88.0);
    assert_eq!(m.state[1].get_untracked(), 75.0);
    m.app.touch_up(0, x, 88.0);
    assert_eq!(m.state[1].get_untracked(), 70.0);
    m.app.touch_down(0, x, 178.0);
    m.app.touch_move(0, x, 118.0);
    m.app.touch_up(0, x, 118.0);
    assert_eq!(m.state.map(|v| v.get_untracked()), [55.0, 70.0]);
}

#[test]
fn range_slider_keyboard_limits_and_accessibility_follow_each_handle() {
    let mut m = range_pair(20.0, 80.0, 12.0);
    let [lower, upper] = m
        .app
        .find_all(role(Role::Slider))
        .try_into()
        .expect("two sliders");
    let tree = m.app.ui().access_tree();
    for (id, name, now, min, max) in [
        (lower, "Lower value", 20.0, 0.0, 65.0),
        (upper, "Upper value", 80.0, 35.0, 100.0),
    ] {
        let node = tree.get(id).expect("handle");
        assert_eq!(node.role, AccessRole::Widget(Role::Slider));
        assert_eq!(node.name.as_str(), name);
        assert!(node.state.focusable);
        assert_eq!(
            (node.detail.now, node.detail.min, node.detail.max),
            (Some(now), Some(min), Some(max))
        );
    }
    m.app.key("Tab");
    assert_eq!(m.app.ui().focused(), Some(lower));
    m.app.key("End");
    assert_eq!(m.state[0].get_untracked(), 65.0);
    m.app.key("Tab");
    assert_eq!(m.app.ui().focused(), Some(upper));
    assert_eq!(
        m.app
            .ui()
            .access_tree()
            .get(upper)
            .expect("upper")
            .detail
            .min,
        Some(80.0)
    );
    m.app.key("Home");
    assert_eq!(m.state[1].get_untracked(), 80.0);
    assert!(
        m.app
            .ui_mut()
            .perform_access_action(upper, AccessAction::Increment)
    );
    m.app.render();
    assert_eq!(value(&m.app, upper), "85");
    m.app.key("End");
    assert_eq!(m.state[1].get_untracked(), 100.0);
}

#[test]
fn tabs_show_one_panel_and_move_with_arrows() {
    let built = Rc::new(Cell::new(0));
    let count = built.clone();
    let mut m = mount(move |cx| {
        let open = cx.signal(0);
        let count = count.clone();
        let view = column().child(
            tabs(open)
                .tab("General", |_| text("general panel"))
                .tab("Privacy", move |_| {
                    count.set(count.get() + 1);
                    text("privacy panel")
                })
                .tab("About", |_| text("about panel")),
        );
        (open, view)
    });
    let open = m.state;
    assert!(m.app.find("general panel").is_some());
    assert!(m.app.find("privacy panel").is_none());
    assert_eq!(built.get(), 0, "closed panels are not built");
    m.app.click("Privacy");
    assert_eq!(open.get_untracked(), 1);
    assert!(m.app.find("privacy panel").is_some());
    assert!(m.app.find("general panel").is_none());
    m.app.key("Right");
    assert!(m.app.find("about panel").is_some());
    let tab = m.app.find(role_name(Role::Tab, "About")).expect("tab");
    assert_eq!(m.app.ui().focused(), Some(tab));
    m.app.key("Right");
    assert_eq!(open.get_untracked(), 0);
    m.app.key("End");
    assert_eq!(open.get_untracked(), 2);
    assert_eq!(built.get(), 1);
}

#[test]
fn segmented_control_selects_one() {
    let mut m = mount(|cx| {
        let range = cx.signal(0);
        let view = column().child(segmented(range, ["Day", "Week", "Month"]));
        (range, view)
    });
    let range = m.state;
    m.app.click("Week");
    assert_eq!(range.get_untracked(), 1);
    m.app.key("Right");
    assert_eq!(range.get_untracked(), 2);
    m.app.key("Home");
    assert_eq!(range.get_untracked(), 0);
    let day = m.app.find(role_name(Role::Tab, "Day")).expect("segment");
    assert_eq!(value(&m.app, day), "selected");
}

#[test]
fn links_open_by_click_and_enter_and_underline_on_hover() {
    let mut m = mount(|cx| {
        let opened = cx.signal(0);
        let view = column().child(link("Read more").on_click(move || opened.update(|n| *n += 1)));
        (opened, view)
    });
    let opened = m.state;
    let id = m.app.find(role(Role::Link)).expect("link");
    let b = m.app.ui().bounds(id).expect("laid out");
    let under = |app: &TestApp| pixel(app, b.x + b.width / 2.0, b.bottom() - 0.5);
    let plain = under(&m.app);
    m.app.hover("Read more");
    settle(&mut m.app);
    assert!(differs(plain, under(&m.app)), "underlined");
    m.app.click("Read more");
    m.app.key("Enter");
    assert_eq!(opened.get_untracked(), 2);
}

#[test]
fn switching_the_theme_restyles_in_place() {
    let mut m = mount(button_row);
    let nodes = m.app.stats().nodes;
    let light = pixel(&m.app, 300.0, 250.0);
    m.theme.set(Theme::dark());
    m.app.render();
    settle(&mut m.app);
    let dark = pixel(&m.app, 300.0, 250.0);
    assert!(light[0] > 230 && dark[0] < 40, "{light:?} {dark:?}");
    assert_eq!(m.app.stats().nodes, nodes, "nothing was rebuilt");
    m.app.assert_idle();
}

#[test]
fn display_widgets_show_their_content() {
    let m = mount(|cx| {
        let done = cx.signal(0.25);
        let view = column()
            .gap(8.0)
            .width(200.0)
            .child(progress(done))
            .child(badge("3 new"))
            .child(avatar("Ada Lovelace"));
        (done, view)
    });
    let mut app = m.app;
    assert!(app.find("3 new").is_some());
    assert!(app.find("AL").is_some());
    let bar = app.find(role(Role::ProgressBar)).expect("bar");
    assert_eq!(value(&app, bar), "25%");
    let b = app.ui().bounds(bar).expect("laid out");
    let filled = pixel(&app, b.x + 25.0, b.center().y);
    let empty = pixel(&app, b.x + 150.0, b.center().y);
    assert!(
        i32::from(filled[2]) > i32::from(filled[0]) + 60,
        "accent fill {filled:?}"
    );
    assert!(!differs(empty, [235, 235, 238]), "track {empty:?}");
    m.state.set(1.0);
    app.render();
    settle(&mut app);
    assert!(pixel(&app, b.x + 150.0, b.center().y)[2] > 180);
    app.assert_idle();
}

#[test]
fn small_widgets_follow_a_row_and_do_not_stretch_in_a_column() {
    let mut m = mount(|cx| {
        let pick = cx.signal(0);
        let view = column()
            .width(300.0)
            .gap(8.0)
            .child(
                row()
                    .align(mara_ui::Align::Center)
                    .height(60.0)
                    .child(link("in a row")),
            )
            .child(link("in a column"))
            .child(badge("tag"))
            .child(segmented(pick, ["A", "B"]));
        ((), view)
    });
    m.app.render();
    let at = |app: &TestApp, query: mara_testing::Query| {
        let id = app.find(query).expect("present");
        app.ui().bounds(id).expect("laid out")
    };
    let centred = at(&m.app, role_name(Role::Link, "in a row"));
    assert!((centred.center().y - 50.0).abs() <= 1.0, "{centred:?}");
    let link = at(&m.app, role_name(Role::Link, "in a column"));
    assert!(link.width < 100.0 && link.x == 20.0, "{link:?}");
    let tag = m.app.find("tag").expect("text");
    let tag = m.app.ui().bounds(tag).expect("laid out");
    assert!(tag.x < 40.0, "{tag:?}");
    let list = at(&m.app, role(Role::TabList));
    assert!(list.width < 120.0 && list.x == 20.0, "{list:?}");
}

#[test]
fn horizontal_sliders_follow_the_rendered_axis_in_both_directions() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount(move |cx| {
            let single = cx.signal(25.0);
            let low = cx.signal(25.0);
            let high = cx.signal(75.0);
            let view = column()
                .direction(if rtl {
                    Direction::RightToLeft
                } else {
                    Direction::LeftToRight
                })
                .gap(16.0)
                .child(slider(single).range(0.0, 100.0).step(5.0).width(216.0))
                .child(
                    range_slider(low, high)
                        .range(0.0, 100.0)
                        .step(5.0)
                        .width(216.0),
                );
            ((single, low, high), view)
        });
        let (single, low, high) = m.state;
        let [one, from, to] = m
            .app
            .find_all(role(Role::Slider))
            .try_into()
            .expect("three knobs");
        let center = |app: &TestApp, id| app.ui().bounds(id).expect("knob bounds").center();
        let lower = center(&m.app, from);
        let upper = center(&m.app, to);
        assert_eq!(lower.x > upper.x, rtl);
        let first = center(&m.app, one);
        assert_eq!(first.x, lower.x);
        m.app.click_at(first.x, first.y);
        m.app.key("Left");
        assert_eq!(single.get_untracked(), if rtl { 30.0 } else { 20.0 });
        m.app.key("Right");
        assert_eq!(single.get_untracked(), 25.0);
        let step = if rtl { -1.0 } else { 1.0 };
        m.app.drag(
            lower,
            mara_testing::Point::new(lower.x + step * 40.0, lower.y),
        );
        assert_eq!(low.get_untracked(), 45.0);
        assert_eq!(high.get_untracked(), 75.0);
        m.app.key("Right");
        assert_eq!(low.get_untracked(), if rtl { 40.0 } else { 50.0 });
    }
}

#[test]
fn segmented_keys_follow_the_positions_of_the_segments() {
    use mara_ui::Direction;

    for rtl in [false, true] {
        let mut m = mount(move |cx| {
            let pick = cx.signal(1);
            let direction = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            (
                pick,
                column()
                    .direction(direction)
                    .child(segmented(pick, ["א", "ב", "ג"])),
            )
        });
        m.app.click(role_name(Role::Tab, "ב"));
        m.app.key("Left");
        assert_eq!(m.state.get_untracked(), if rtl { 2 } else { 0 });
        m.app.key("Right");
        assert_eq!(m.state.get_untracked(), 1);
    }
}
