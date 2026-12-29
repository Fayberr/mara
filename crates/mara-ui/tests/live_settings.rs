//! Reduced motion and high contrast changing while a window is open.

use mara_testing::{TestApp, test_id};
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use mara_ui::{high_contrast, reduced_motion, set_reduced_motion};
use std::cell::Cell;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);

/// A bar that a script grows forever, and one that follows a click slowly.
fn moving(app_setting: Option<bool>) -> (TestApp, Rc<Cell<f32>>, Rc<Cell<f32>>) {
    let looped = Rc::new(Cell::new(0.0));
    let followed = Rc::new(Cell::new(0.0));
    let (a, b) = (looped.clone(), followed.clone());
    let app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let turn = Keyframes::new(ms(1000), [(0.0, 10.0_f32), (1.0, 110.0)])
            .forever()
            .play();
        let target = cx.signal(10.0_f32);
        let smooth = animated(target, ms(1000));
        effect(move || a.set(turn.get()));
        effect(move || b.set(smooth.get()));
        column()
            .full()
            .child(
                row()
                    .test_id("go")
                    .width(40.0)
                    .height(20.0)
                    .on_click(move || target.set(110.0)),
            )
            .child(
                row()
                    .test_id("own")
                    .width(40.0)
                    .height(20.0)
                    .on_click(move || set_reduced_motion(app_setting)),
            )
    });
    (app, looped, followed)
}

#[test]
fn motion_stops_and_resumes_when_the_system_changes_its_mind() {
    let (mut app, looped, followed) = moving(None);
    app.click(test_id("go"));
    app.advance(300);
    assert!(looped.get() > 20.0, "the loop runs: {}", looped.get());
    let midway = followed.get();
    assert!(midway > 10.0 && midway < 110.0, "on its way: {midway}");

    app.window_event(WindowEvent::ReducedMotionChanged(true));
    assert_eq!(looped.get(), 10.0, "a loop holds its first value");
    assert_eq!(followed.get(), 110.0, "a follower has arrived");
    app.settle();

    app.window_event(WindowEvent::ReducedMotionChanged(false));
    app.advance(300);
    assert!(looped.get() > 10.0, "the loop runs again: {}", looped.get());
}

#[test]
fn an_app_setting_wins_over_the_system() {
    let (mut app, looped, _) = moving(Some(true));
    app.advance(300);
    app.click(test_id("own"));
    app.advance(100);
    assert_eq!(looped.get(), 10.0);
    app.window_event(WindowEvent::ReducedMotionChanged(false));
    app.advance(300);
    assert_eq!(looped.get(), 10.0, "the system does not undo the app");
}

#[test]
fn transitions_turn_instant() {
    let mut app = TestApp::builder().size(100.0, 100.0).build(|cx| {
        let on = cx.signal(false);
        column()
            .full()
            .on_click(move || on.set(true))
            .bg_rx(move || if on.get() { BLUE } else { RED })
            .transition(Transition::new([Prop::Bg], ms(2000), Ease::LINEAR))
    });
    app.window_event(WindowEvent::ReducedMotionChanged(true));
    app.click_at(50.0, 50.0);
    assert_eq!(app.pixels().rgb_at(50, 50), [0, 0, 255]);
}

#[test]
fn code_sees_the_settings_change() {
    let seen = Rc::new(Cell::new((false, false)));
    let record = seen.clone();
    let mut app = TestApp::builder().size(100.0, 100.0).build(move |_| {
        effect(move || record.set((reduced_motion(), high_contrast())));
        column().full()
    });
    assert_eq!(seen.get(), (false, false));
    app.window_event(WindowEvent::HighContrastChanged(true));
    app.window_event(WindowEvent::ReducedMotionChanged(true));
    assert_eq!(seen.get(), (true, true));
}
