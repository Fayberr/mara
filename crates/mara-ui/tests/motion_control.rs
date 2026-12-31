//! Scripts under control, movements that add up, and movement along a path.

mod common;

use common::Harness;
use mara_scene::Op;
use mara_scene::host::{Wakeup, WindowContent};
use mara_types::WindowEvent;
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A script of numbers from 0 to 100 on a handle, with every value it showed.
struct Rig {
    ui: Harness,
    play: Playback,
    value: Rc<Cell<f32>>,
    runs: Rc<Cell<u32>>,
}

fn rig(script: impl FnOnce() -> Keyframes<f32> + 'static) -> Rig {
    let handle = Rc::new(Cell::new(None));
    let (value, runs) = (Rc::new(Cell::new(-1.0)), Rc::new(Cell::new(0)));
    let (out, seen, count) = (handle.clone(), value.clone(), runs.clone());
    let ui = Harness::new(move |cx| {
        let play = cx.playback();
        out.set(Some(play));
        let x = script().play_on(play);
        cx.effect(move || {
            seen.set(x.get());
            count.set(count.get() + 1);
        });
        row().size(20.0).bg(Color::BLACK)
    });
    let play = handle.get().expect("mounted");
    Rig {
        ui,
        play,
        value,
        runs,
    }
}

fn ramp() -> Keyframes<f32> {
    Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 100.0)])
}

impl Rig {
    #[track_caller]
    fn after(&mut self, millis: u64, expected: f32) {
        self.ui.advance(millis);
        self.ui.frame();
        let value = self.value.get();
        assert!((value - expected).abs() < 0.01, "{value}, not {expected}");
    }

    fn wakeup(&self) -> Wakeup {
        self.ui.ui.next_wakeup()
    }
}

#[test]
fn a_paused_script_holds_its_place_and_sleeps() {
    let mut rig = rig(ramp);
    assert_eq!(rig.wakeup(), Wakeup::NextFrame);
    rig.after(30, 30.0);
    rig.play.pause();
    assert!(rig.play.is_paused());
    assert_eq!(
        rig.wakeup(),
        Wakeup::NextFrame,
        "one more, to rest on pixels"
    );
    let runs = rig.runs.get();
    rig.after(500, 30.0);
    rig.after(500, 30.0);
    assert_eq!(rig.runs.get(), runs, "nothing is computed again");
    assert_eq!(rig.wakeup(), Wakeup::Idle);
    rig.play.resume();
    assert_eq!(rig.wakeup(), Wakeup::NextFrame);
    // However long it takes to the next frame, it goes on from its place.
    rig.after(70, 30.0);
    rig.after(20, 50.0);
    rig.play.resume();
    rig.after(20, 70.0);
    assert_eq!(rig.play.time(), ms(70));
}

#[test]
fn it_ends_once_and_can_be_played_again() {
    let mut rig = rig(ramp);
    assert!(!rig.play.ended());
    rig.after(99, 99.0);
    assert!(!rig.play.ended());
    rig.after(20, 100.0);
    assert!(rig.play.ended());
    assert_eq!(rig.wakeup(), Wakeup::Idle);
    rig.play.restart();
    assert!(!rig.play.ended());
    assert_eq!(rig.wakeup(), Wakeup::NextFrame);
    rig.after(16, 0.0);
    rig.after(40, 40.0);
    rig.play.pause();
    rig.play.restart();
    assert!(!rig.play.is_paused());
    rig.after(16, 0.0);
}

#[test]
fn it_can_turn_around_jump_and_change_its_speed() {
    let mut rig = rig(ramp);
    rig.after(60, 60.0);
    rig.play.reverse();
    rig.after(20, 40.0);
    rig.play.set_speed(-2.0);
    rig.after(10, 20.0);
    rig.after(30, 0.0);
    assert!(rig.play.ended(), "at the start, backwards");
    assert_eq!(rig.wakeup(), Wakeup::Idle);
    // Turning around at the end plays it again.
    rig.play.set_speed(0.5);
    assert!(!rig.play.ended());
    rig.after(0, 0.0);
    rig.after(40, 20.0);
    rig.play.seek(ms(80));
    rig.after(16, 80.0);
    rig.after(10, 85.0);
    rig.play.set_speed(f32::NAN);
    assert_eq!(rig.play.speed(), 0.5);
    rig.play.set_speed(0.0);
    rig.after(100, 85.0);
    assert_eq!(rig.wakeup(), Wakeup::Idle);
    rig.play.set_speed(-1.0);
    rig.play.restart();
    rig.after(16, 100.0);
    rig.after(10, 90.0);
}

#[test]
fn jumping_while_paused_shows_the_place_and_sleeps_again() {
    let mut rig = rig(ramp);
    rig.play.pause();
    rig.after(16, 0.0);
    for place in [30, 70, 10] {
        rig.play.seek(ms(place));
        assert_eq!(rig.wakeup(), Wakeup::NextFrame);
        rig.after(16, place as f32);
        assert_eq!(rig.wakeup(), Wakeup::Idle);
    }
    rig.play.seek(ms(5000));
    rig.after(16, 100.0);
    assert!(rig.play.ended());
}

#[test]
fn delays_and_rounds_work_in_both_directions() {
    let mut rig = rig(|| ramp().delay(ms(200)).repeat(2).alternate());
    rig.after(50, 0.0);
    let left = match rig.wakeup() {
        Wakeup::At(at) => at.duration_since(rig.ui.now()),
        other => panic!("{other:?}"),
    };
    assert!(left.abs_diff(ms(150)) < ms(1), "{left:?}");
    rig.after(180, 30.0);
    rig.after(100, 70.0);
    rig.play.reverse();
    rig.after(50, 80.0);
    rig.after(100, 0.0);
    assert!(!rig.play.ended(), "the delay is left");
    rig.after(200, 0.0);
    assert!(rig.play.ended());
}

#[test]
fn endless_scripts_stop_only_backwards() {
    let mut rig = rig(|| ramp().forever());
    rig.after(100_030, 30.0);
    assert!(!rig.play.ended());
    rig.play.seek(ms(150));
    rig.after(16, 50.0);
    rig.play.reverse();
    rig.after(100, 50.0);
    rig.after(100, 0.0);
    assert!(rig.play.ended());
    assert_eq!(rig.wakeup(), Wakeup::Idle);
}

#[test]
fn scripts_on_one_handle_stay_in_step() {
    let shown = Rc::new(RefCell::new((0.0, 0.0)));
    let (handle, seen) = (Rc::new(Cell::new(None)), shown.clone());
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let play = cx.playback();
        out.set(Some(play));
        let short = ramp().play_on(play);
        let long = Keyframes::new(ms(200), [(0.0, 0.0), (1.0, 100.0)]).play_on(play);
        cx.effect(move || *seen.borrow_mut() = (short.get(), long.get()));
        row()
    });
    let play = handle.get().expect("mounted");
    let mut at = |millis| {
        ui.advance(millis);
        ui.frame();
        *shown.borrow()
    };
    assert_eq!(at(50), (50.0, 25.0));
    assert_eq!(at(100), (100.0, 75.0));
    assert!(!play.ended(), "the longer one is left");
    play.reverse();
    assert_eq!(at(100), (50.0, 25.0));
    play.reverse();
    assert_eq!(at(200), (100.0, 100.0));
    assert!(play.ended());
}

#[test]
fn reduced_motion_shows_the_end_or_the_first_value() {
    let mut finite = rig(ramp);
    finite.after(30, 30.0);
    finite.ui.send(WindowEvent::ReducedMotionChanged(true));
    finite.after(0, 100.0);
    assert!(finite.play.ended());
    assert_eq!(finite.wakeup(), Wakeup::Idle);
    finite.play.restart();
    assert_eq!(finite.wakeup(), Wakeup::NextFrame);
    finite.after(16, 100.0);
    assert!(finite.play.ended());
    // A place chosen by hand is not motion.
    finite.play.pause();
    finite.play.seek(ms(40));
    finite.after(16, 40.0);
    assert_eq!(finite.wakeup(), Wakeup::Idle);

    let mut endless = rig(|| ramp().forever());
    endless.after(30, 30.0);
    endless.ui.send(WindowEvent::ReducedMotionChanged(true));
    endless.after(0, 0.0);
    assert_eq!(endless.wakeup(), Wakeup::Idle);
    assert!(!endless.play.ended());
    endless.ui.send(WindowEvent::ReducedMotionChanged(false));
    assert_eq!(endless.wakeup(), Wakeup::NextFrame);
    endless.after(0, 30.0);
    endless.after(16, 46.0);
}

#[test]
fn a_handle_outlives_its_view_without_harm() {
    let mut rig = rig(ramp);
    rig.after(10, 10.0);
    let play = rig.play;
    drop(rig);
    play.pause();
    play.resume();
    play.seek(ms(10));
    play.reverse();
    play.restart();
    assert!(play.ended() && play.is_paused());
}

#[test]
fn steps_and_a_curve_for_each_part() {
    let mut stepped = rig(|| ramp().ease(Ease::steps(4)));
    stepped.after(24, 0.0);
    stepped.after(2, 25.0);
    stepped.after(60, 75.0);
    stepped.after(20, 100.0);
    let mut parts = rig(|| {
        Keyframes::new(ms(100), [(0.0, 0.0), (0.5, 100.0), (1.0, 0.0)])
            .ease(Ease::steps_start(2))
            .ease_at(0.5, Ease::LINEAR)
    });
    parts.after(10, 50.0);
    parts.after(30, 100.0);
    parts.after(20, 80.0);
    parts.after(30, 20.0);
}

#[test]
fn what_it_moves_is_between_pixels_only_while_it_runs() {
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let play = cx.playback();
        out.set(Some(play));
        let x = Keyframes::new(ms(100), [(0.0, 0.0), (1.0, 33.0)]).play_on(play);
        let block = row().size(20.0).bg(Color::BLACK);
        column().child(block.translate_rx(move || (x.get(), 0.0)))
    });
    let play = handle.get().expect("mounted");
    step(&mut ui, 50);
    assert_eq!(drawn(&ui)[4], 16.5);
    step(&mut ui, 0);
    assert_eq!(drawn(&ui)[4], 16.5, "another frame at the same time");
    play.pause();
    step(&mut ui, 16);
    assert_eq!(drawn(&ui)[4], 17.0, "sharp while paused");
    play.resume();
    step(&mut ui, 16);
    step(&mut ui, 10);
    assert!((drawn(&ui)[4] - 19.8).abs() < 0.01);
}

/// The transform of the first rectangle.
fn drawn(ui: &Harness) -> [f32; 6] {
    let mut ops = ui.ui.scene().ops().iter();
    ops.find_map(|op| match op {
        Op::Rect(rect) => Some(rect.transform.0),
        _ => None,
    })
    .expect("a rectangle")
}

fn step(ui: &mut Harness, millis: u64) {
    ui.advance(millis);
    ui.frame();
}

#[test]
fn a_shake_rides_on_a_glide() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut ui = Harness::new(move |cx| {
        let away = cx.signal(false);
        handle.set(Some(away));
        let shake = Keyframes::new(ms(1000), [(0.0, 0.0), (1.0, 10.0)]).play();
        let block = row()
            .size(20.0)
            .bg(Color::BLACK)
            .translate_rx(move || (if away.get() { 100.0 } else { 0.0 }, 0.0))
            .transition(Transition::new([Prop::All], ms(100), Ease::LINEAR))
            .add_translate_rx(move || (shake.get(), 0.0))
            .add_translate(0.0, 7.0)
            .add_translate(0.0, 5.0);
        column().child(block)
    });
    step(&mut ui, 200);
    assert_eq!(drawn(&ui)[4..], [2.0, 12.0]);
    out.get().expect("mounted").set(true);
    ui.frame();
    step(&mut ui, 50);
    let [.., x, y] = drawn(&ui);
    assert!((x - 52.5).abs() < 0.01 && y == 12.0, "{x} {y}");
    step(&mut ui, 50);
    assert!((drawn(&ui)[4] - 103.0).abs() < 0.01);
    step(&mut ui, 1000);
    assert_eq!(drawn(&ui)[4], 110.0);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn added_turns_and_scales_combine_with_the_own_ones() {
    let turned = |view: fn() -> Element| {
        let ui = Harness::new(move |_| column().align(Align::Start).child(view()));
        drawn(&ui)
    };
    let block = || row().size(20.0).bg(Color::BLACK);
    let one = turned(|| row().size(20.0).bg(Color::BLACK).rotate(40.0).scale(1.5));
    let two = turned(|| {
        row()
            .size(20.0)
            .bg(Color::BLACK)
            .add_rotate(30.0)
            .add_scale(3.0)
            .rotate(10.0)
            .scale(0.5)
    });
    for (a, b) in one.iter().zip(two) {
        assert!((a - b).abs() < 1e-3, "{one:?} {two:?}");
    }
    let mut ui = Harness::new(move |_| {
        // Adding and taking away again leaves nothing behind.
        column().child(block().add_translate(3.0, 0.0).add_translate(-3.0, 0.0))
    });
    ui.frame();
    assert_eq!(drawn(&ui), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
}

#[test]
fn an_element_follows_a_path_and_turns_with_it() {
    let mut ui = Harness::new(|_| {
        let corner = Path::from_svg("M0 0 H100 V100").expect("path data");
        let done = Keyframes::new(ms(200), [(0.0, 0.0), (1.0, 1.0)]).play();
        let way = Route::new(&corner).turning();
        let block = row().size(20.0).bg(Color::BLACK).along_rx(&way, done);
        column().align(Align::Start).child(block)
    });
    // Where its center is, 10 px into the box.
    let center = |ui: &Harness| {
        let [a, b, c, d, x, y] = drawn(ui);
        (10.0 * (a + c) + x, 10.0 * (b + d) + y, a, b)
    };
    step(&mut ui, 50);
    let (x, y, cos, _) = center(&ui);
    assert!((x - 60.0).abs() < 0.01 && (y - 10.0).abs() < 0.01 && cos == 1.0);
    step(&mut ui, 100);
    let (x, y, _, sin) = center(&ui);
    assert!((x - 110.0).abs() < 0.01 && (y - 60.0).abs() < 0.01);
    assert!((sin - 1.0).abs() < 1e-3, "pointing down");
}
