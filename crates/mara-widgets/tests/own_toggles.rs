//! A checkbox, a switch and radio buttons of the app's own elements keep
//! their behaviour.

mod common;

use common::{Settled, looks, mount_with, settle, sheet, value};
use mara_reactive::{Scope, Signal};
use mara_testing::{Role, TestApp, role};
use mara_ui::{Align, BorderColors, Color, Element, Styled, column, row, text, text_rx};
use mara_widgets::{ToggleState, checkbox, radio_group, switch, use_theme};
use std::cell::RefCell;

thread_local! {
    static SEEN: RefCell<Vec<ToggleState>> = const { RefCell::new(Vec::new()) };
}

const GREEN: u32 = 0x2b8a3e;

fn ink() -> impl Fn() -> Color + Copy {
    let theme = use_theme();
    move || theme.with(|t| t.colors.text)
}

fn ring(state: ToggleState) -> impl Fn() -> BorderColors {
    move || {
        let color = if state.focused() {
            Color::hex(0xd9480f)
        } else if state.hovered() {
            Color::hex(GREEN)
        } else {
            Color::hex(0x888888)
        };
        BorderColors([color; 4])
    }
}

fn square(state: ToggleState) -> Element {
    SEEN.with_borrow_mut(|s| s.push(state.clone()));
    let fill = state.clone();
    column()
        .size(18.0)
        .shrink(0.0)
        .border_width(2.0)
        .border_color_rx(ring(state))
        .bg_rx(move || {
            if fill.mixed() {
                Color::hex(0xd9a40f)
            } else if fill.checked() {
                Color::hex(GREEN)
            } else {
                Color::TRANSPARENT
            }
        })
}

/// The label first, the box at the end.
fn line(state: ToggleState, control: Element) -> Element {
    let ink = ink();
    let name = state.label().unwrap_or_default();
    row()
        .width(180.0)
        .align(Align::Center)
        .padding_bottom(4.0)
        .border_bottom_rx(move || (1.0, ink()))
        .color_rx(ink)
        .child(text(name).grow(1.0))
        .child(text_rx(
            move || if state.checked() { "yes " } else { "no " },
        ))
        .child(control)
}

#[derive(Clone, Copy)]
struct Signals {
    done: Signal<bool>,
    some: Signal<bool>,
    wifi: Signal<bool>,
    plan: Signal<usize>,
    off: Signal<bool>,
}

fn controls(cx: Scope, replaced: bool) -> (Signals, Element) {
    let s = Signals {
        done: cx.signal(false),
        some: cx.signal(false),
        wifi: cx.signal(true),
        plan: cx.signal(1),
        off: cx.signal(false),
    };
    let mut done = checkbox(s.done)
        .label("Done")
        .mixed(move || s.some.get() && !s.done.get());
    let mut wifi = switch(s.wifi).label("Wi-Fi");
    let mut plan = radio_group(s.plan, ["Free", "Team", "Business"]);
    if replaced {
        done = done.box_view(square).row_view(line);
        wifi = wifi
            .track_view(|state| {
                SEEN.with_borrow_mut(|s| s.push(state.clone()));
                column()
                    .width(40.0)
                    .height(14.0)
                    .shrink(0.0)
                    .border_width(1.0)
                    .border_color_rx(ring(state))
            })
            .thumb_view(|state| {
                let ink = ink();
                column()
                    .absolute()
                    .top(-4.0)
                    .size(20.0)
                    .left_rx(move || if state.checked() { 20.0 } else { -2.0 })
                    .bg_rx(ink)
            })
            .row_view(line);
        plan = plan
            .box_view(|state| square(state).rounded_full())
            .row_view(line);
    }
    let view = column()
        .gap(10.0)
        .align(Align::Start)
        .disabled_rx(move || s.off.get())
        .child(done)
        .child(wifi)
        .child(plan);
    (s, view)
}

fn pair(replaced: bool) -> common::Mounted<Signals> {
    SEEN.with_borrow_mut(Vec::clear);
    mount_with(TestApp::builder().size(300.0, 240.0), move |cx| {
        controls(cx, replaced)
    })
}

/// Role, name and value of every control, in order.
fn told(app: &TestApp) -> Vec<(Role, Option<String>, String)> {
    [Role::Checkbox, Role::Switch, Role::RadioGroup, Role::Radio]
        .into_iter()
        .flat_map(|r| {
            app.find_all(role(r)).into_iter().map(move |id| {
                let name = app.ui().aria_label(id).map(|s| s.to_string());
                (r, name, value(app, id))
            })
        })
        .collect()
}

#[test]
fn clicks_keys_and_accessibility_are_those_of_the_themed_controls() {
    let mut plain = pair(false);
    let mut mine = pair(true);
    for m in [&mut plain, &mut mine] {
        m.state.some.set(true);
        settle(&mut m.app);
    }
    assert_eq!(told(&plain.app), told(&mine.app));
    let mut runs = Vec::new();
    for m in [&mut plain, &mut mine] {
        let mut run = Vec::new();
        // The label, then keys: Tab goes box, switch, chosen radio.
        m.app.click("Done");
        run.push((
            m.state.done.get_untracked(),
            m.state.wifi.get_untracked(),
            0,
        ));
        m.app.key("Space");
        m.app.key("Tab");
        m.app.key("Enter");
        m.app.key("Tab");
        m.app.key("ArrowDown");
        run.push((
            m.state.done.get_untracked(),
            m.state.wifi.get_untracked(),
            m.state.plan.get_untracked(),
        ));
        m.app.click("Free");
        m.app.click("Wi-Fi");
        run.push((
            m.state.done.get_untracked(),
            m.state.wifi.get_untracked(),
            m.state.plan.get_untracked(),
        ));
        runs.push(run);
    }
    assert_eq!(
        runs[0],
        [(true, true, 0), (false, false, 2), (false, true, 0)]
    );
    assert_eq!(runs[0], runs[1]);
    assert_eq!(told(&plain.app), told(&mine.app));
}

#[test]
fn the_parts_read_the_state() {
    let mut m = pair(true);
    let seen = SEEN.with_borrow(Clone::clone);
    assert_eq!(seen.len(), 5, "one box, one track, three circles");
    let (done, wifi, team) = (&seen[0], &seen[1], &seen[3]);
    assert!(!done.checked() && !done.mixed() && wifi.checked());
    assert_eq!(done.label().as_deref(), Some("Done"));
    assert_eq!((done.index(), team.index()), (None, Some(1)));
    assert!(team.checked());

    m.app.hover("Done");
    assert!(done.hovered() && !wifi.hovered());
    m.app.click("Done");
    assert!(done.checked());
    assert!(!done.focused(), "a click leaves no ring");
    m.app.key("Space");
    assert!(done.focused());
    m.app.key("Tab");
    assert!(!done.focused() && wifi.focused());

    m.state.some.set(true);
    settle(&mut m.app);
    assert!(done.mixed());

    m.state.off.set(true);
    settle(&mut m.app);
    assert!(done.disabled() && wifi.disabled() && team.disabled());
    let before = m.state.wifi.get_untracked();
    m.app.click("Wi-Fi");
    assert_eq!(m.state.wifi.get_untracked(), before);
    m.state.off.set(false);
    settle(&mut m.app);
    assert!(!done.disabled());
    m.app.assert_idle_after_settling();
}

#[test]
fn toggles_of_the_apps_own_parts() {
    for (name, theme, scale) in looks() {
        let mut m = mount_with(
            TestApp::builder()
                .size(240.0, 220.0)
                .scale(scale)
                .clear(theme.colors.canvas),
            |cx| controls(cx, true),
        );
        m.theme.set(theme);
        m.state.some.set(true);
        m.app.render();
        m.app.key("Tab");
        m.app.key("Space");
        m.app.hover("Business");
        sheet(&mut m.app, &format!("toggles_own_{name}"));
        m.app.snapshot(&format!("toggles_own_{name}"));
    }
}
