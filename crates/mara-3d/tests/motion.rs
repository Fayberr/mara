//! Movements of model files, with time that only passes when a test says so.

mod common;
#[path = "common/glb.rs"]
mod glb;

use common::Stage;
use glb::{arm, pushed};
use mara_3d::{Camera, Light, ModelFile, Play, model, scene3d};
use mara_reactive::Signal;
use mara_scene::{Damage, host::Wakeup, host::WindowContent};
use mara_testing::Pixels;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// What is made inside the view, for the test to use.
type Out<T> = Rc<Cell<Option<T>>>;

/// 50 pixels are 1, and height 1 is in the middle of 200 pixels.
fn camera() -> Camera {
    Camera::new((0.0, 1.0, 10.0), (0.0, 1.0, 0.0)).flat(4.0)
}

fn there(pixels: &Pixels, x: u32, y: u32) -> bool {
    pixels.rgba_at(x, y) != [255; 4]
}

/// Where the tip of the upper half is: up, halfway to the left, or to the left.
fn tip(pixels: &Pixels) -> [bool; 3] {
    [(100, 56), (69, 69), (56, 100)].map(|(x, y)| there(pixels, x, y))
}

const UP: [bool; 3] = [true, false, false];
const HALF: [bool; 3] = [false, true, false];
const LEFT: [bool; 3] = [false, false, true];

#[test]
fn an_arm_bends_pauses_and_goes_to_a_time() {
    let file = ModelFile::open(arm()).expect("a model");
    let clips: Vec<_> = file.clips().collect();
    let second = Duration::from_secs(1);
    assert_eq!(
        clips,
        [("Bend", second), ("Rise", second * 2), ("Blink", second)]
    );
    let out: Out<Playback> = Rc::default();
    let give = Rc::clone(&out);
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |cx| {
        let playback = cx.playback();
        give.set(Some(playback));
        let arm = model(&file).play(Play::new("Bend").once().on(playback));
        scene3d()
            .camera(camera())
            .node(arm)
            .size(200.0)
            .into_element()
    });
    let playback = out.get().expect("made");
    assert_eq!(tip(&stage.draw()), UP);
    stage.app.advance(500);
    assert_eq!(tip(&stage.draw()), HALF);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::NextFrame);

    playback.pause();
    stage.app.advance(50);
    stage.draw();
    stage.app.advance(5000);
    assert_eq!(tip(&stage.draw()), HALF);
    assert_eq!(stage.damage, Damage::None);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
    playback.seek(Duration::ZERO);
    stage.app.advance(16);
    assert_eq!(tip(&stage.draw()), UP);

    playback.resume();
    stage.app.advance(16);
    stage.app.advance(1200);
    assert_eq!(tip(&stage.draw()), LEFT);
    assert!(playback.ended());
    stage.app.advance(16);
    stage.draw();
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
    assert_eq!(stage.damage, Damage::None);
}

#[test]
fn movements_are_mixed_by_their_shares() {
    let share: Out<Signal<f32>> = Rc::default();
    let give = Rc::clone(&share);
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |cx| {
        let share = cx.signal(1.0_f32);
        give.set(Some(share));
        let end = |name| {
            let playback = cx.playback();
            playback.pause();
            playback.seek(Duration::from_secs(9));
            Play::new(name).once().on(playback)
        };
        let arm = model(ModelFile::open(arm()).expect("a model"))
            .play(end("Bend").mix(share))
            .play(end("Rise").mix(move || 1.0 - share.get()));
        scene3d()
            .camera(camera())
            .node(arm)
            .size(200.0)
            .into_element()
    });
    let share = share.get().expect("made");
    let foot = |p: &Pixels| [there(p, 100, 145), there(p, 100, 95)];
    let pixels = stage.draw();
    assert_eq!((tip(&pixels), foot(&pixels)), (LEFT, [true, true]));
    // All of it stands 1 higher, with its foot in the middle of the picture.
    share.set(0.0);
    let pixels = stage.draw();
    assert!(!there(&pixels, 100, 105) && there(&pixels, 100, 45) && there(&pixels, 100, 5));
    // Half of each: bent by half, and half as high.
    share.set(0.5);
    let pixels = stage.draw();
    assert!(there(&pixels, 69, 69 - 25) && !there(&pixels, 100, 56 - 25));
    assert!(there(&pixels, 100, 120) && !there(&pixels, 100, 130));
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
}

#[test]
fn a_movement_without_end_asks_for_frames_only_while_it_is_seen() {
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |_| {
        let arm = model(ModelFile::open(arm()).expect("a model")).play("Bend");
        let scene = scene3d().camera(camera()).node(arm).size(200.0).shrink(0.0);
        column()
            .test_id("list")
            .size(200.0)
            .overflow(Overflow::Scroll)
            .child(scene)
            .child(column().height(900.0).width(200.0).shrink(0.0))
            .into_element()
    });
    stage.draw();
    stage.app.advance(500);
    assert_eq!(tip(&stage.draw()), HALF);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::NextFrame);
    // It starts again after a second.
    stage.app.advance(1000);
    assert_eq!(tip(&stage.draw()), HALF);

    stage.app.move_to(100.0, 100.0);
    stage
        .app
        .scroll(mara_testing::test_id("list"), (0.0, -600.0));
    for _ in 0..40 {
        stage.app.advance(16);
    }
    assert!(!there(&stage.draw(), 100, 130));
    // Until the scroll bar is gone.
    stage.app.advance(3000);
    stage.app.advance(16);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
    stage.app.advance(10_000);
    stage
        .app
        .scroll(mara_testing::test_id("list"), (0.0, 600.0));
    for _ in 0..40 {
        stage.app.advance(16);
    }
    assert!(there(&stage.draw(), 100, 130));
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::NextFrame);
    let before = stage.draw().to_rgba_bytes();
    stage.app.advance(300);
    assert!(stage.draw().to_rgba_bytes() != before, "it moves again");
}

#[test]
fn a_shape_key_bends_a_shape_and_leaves_nothing_behind() {
    let out: Out<Playback> = Rc::default();
    let give = Rc::clone(&out);
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |cx| {
        let playback = cx.playback();
        playback.pause();
        give.set(Some(playback));
        let file = ModelFile::open(pushed()).expect("a model");
        let rest = model(&file).at((0.0, 2.0, 0.0)).size((1.0, 0.4, 1.0));
        let moved = model(&file).play(Play::new("Push").once().on(playback));
        scene3d()
            .camera(camera())
            .light(Light::around(Color::WHITE, Color::WHITE))
            .node(rest)
            .node(moved.at((0.0, 0.5, 0.0)).size((1.0, 0.4, 1.0)))
            .size(200.0)
            .into_element()
    });
    let playback = out.get().expect("made");
    // The first and the last pixel of a row that are blue.
    let row = |p: &Pixels, y| {
        let blue = (0..200).filter(|&x| p.rgba_at(x, y) == [0, 0, 255, 255]);
        let blue: Vec<u32> = blue.collect();
        (blue[0], blue[blue.len() - 1] + 1)
    };
    let pixels = stage.draw();
    assert_eq!(row(&pixels, 50), (75, 175), "half of the key at rest");
    assert_eq!(
        row(&pixels, 125),
        (50, 150),
        "the movement starts without it"
    );
    let bytes = stage.gpu.memory().space_bytes;
    for step in 1..=10_u64 {
        playback.seek(Duration::from_millis(step * 100));
        let pixels = stage.draw();
        let left = 50 + step as u32 * 5;
        assert_eq!(row(&pixels, 125), (left, left + 100));
        assert_eq!(row(&pixels, 50), (75, 175));
        assert_eq!(stage.gpu.memory().space_bytes, bytes, "old forms are freed");
    }
}
