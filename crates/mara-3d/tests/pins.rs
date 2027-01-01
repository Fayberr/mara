//! Elements that follow a place in a scene.

mod common;
#[cfg(feature = "gltf")]
#[path = "common/glb.rs"]
mod glb;

use common::{Stage, reference};
use mara_3d::{Camera, Light, Material, Mesh, Orbit, Spot, Turn, Vec3, group, node, pin, scene3d};
use mara_reactive::Signal;
use mara_scene::{Damage, host::Wakeup, host::WindowContent};
use mara_testing::{Pixels, TestApp};
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What is made inside the view, for the test to use.
type Out<T> = Rc<Cell<Option<T>>>;

const INK: [u8; 4] = [0xe1, 0x1d, 0x48, 255];

/// Straight from the front without perspective: 1 in the scene is 20 logical pixels.
fn front() -> Camera {
    Camera::new((0.0, 0.0, 10.0), Vec3::ZERO).flat(5.0)
}

fn tag(width: f32, height: f32) -> Element {
    row().width(width).height(height).bg(Color::hex(0xe11d48))
}

/// The box around all pixels of the tag: left, top, right, bottom.
fn found(pixels: &Pixels) -> Option<[u32; 4]> {
    let all = (0..pixels.height).flat_map(|y| (0..pixels.width).map(move |x| (x, y)));
    all.filter(|&(x, y)| pixels.rgba_at(x, y) == INK)
        .fold(None, |found, (x, y)| {
            let [l, t, r, b] = found.unwrap_or([x, y, x + 1, y + 1]);
            Some([l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)])
        })
}

#[test]
fn an_element_is_centered_moved_or_put_above_its_place() {
    for (scale, change, want) in [
        (1.0, 0, [130, 20, 150, 30]),
        (1.0, 1, [135, 27, 155, 37]),
        (1.0, 2, [130, 9, 150, 19]),
        (1.25, 0, [163, 25, 188, 38]),
        (1.25, 2, [163, 12, 188, 24]),
    ] {
        let mut stage = Stage::new((200.0, 100.0), scale, move |_| {
            // 2 to the right and 1.25 up is at (140, 25).
            let spot = Spot::new();
            let inner = group().at((0.0, 1.25, 0.0)).spot(spot);
            let tag = pin(spot, tag(20.0, 10.0));
            let tag = match change {
                1 => tag.offset(5.0, 7.0),
                2 => tag.above(6.0),
                _ => tag,
            };
            scene3d()
                .camera(front())
                .node(group().at((2.0, 0.0, 0.0)).child(inner))
                .pin(tag)
                .width(200.0)
                .height(100.0)
                .into_element()
        });
        let got = found(&stage.draw()).expect("it shows");
        for (got, want) in got.iter().zip(want) {
            // Half pixels may go either way at 1.25.
            let off = if scale == 1.0 { 0 } else { 1 };
            assert!(
                got.abs_diff(want) <= off,
                "{change} at {scale}: {got:?} {want:?}"
            );
        }
        assert_eq!(got[2] - got[0], (20.0 * scale) as u32);
    }
}

#[test]
fn moving_the_camera_moves_the_element_without_layout() {
    let out: Out<Orbit> = Rc::default();
    let give = Rc::clone(&out);
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |_| {
        let orbit = Orbit::new(Camera::new((0.0, 0.0, 5.0), Vec3::ZERO).angle(90.0));
        give.set(Some(orbit));
        let scene = scene3d()
            .orbit(orbit)
            .node(node(Mesh::cube(1.0)))
            .pin(pin((2.0, 0.0, 0.0), tag(10.0, 10.0)))
            .size(200.0)
            .shrink(0.0);
        let rows = (0..50).map(|i| text(format!("Row {i}")));
        column().child(scene).children(rows).into_element()
    });
    let orbit = out.get().expect("made");
    // 5 away with a right angle, half the height is 5: 2 is 40 of 100 pixels.
    assert_eq!(found(&stage.draw()), Some([135, 95, 145, 105]));
    let before = stage.app.ui().stats();
    // The camera goes around to the left side, so what was at the right is farther away.
    for _ in 0..9 {
        orbit.turn_by(-10.0, 0.0);
        stage.app.advance(16);
        stage.draw();
    }
    let pixels = stage.draw();
    let after = stage.app.ui().stats();
    assert_eq!(after.layout_passes, before.layout_passes);
    assert!(after.fragments_built - before.fragments_built <= 9 * 6);
    let [left, top, ..] = found(&pixels).unwrap_or([0; 4]);
    // Behind the cube now, but on top of the picture, as nothing else was asked for.
    assert_eq!((left, top), (95, 95));
    stage.draw();
    assert_eq!(stage.damage, Damage::None);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
}

#[test]
fn what_is_behind_something_or_the_camera_is_hidden() {
    let out: Out<(Signal<f32>, Signal<Camera>, Signal<bool>)> = Rc::default();
    let give = Rc::clone(&out);
    let mut stage = Stage::new((200.0, 100.0), 1.0, move |cx| {
        let (x, camera) = (cx.signal(0.0), cx.signal(front()));
        let there = cx.signal(true);
        give.set(Some((x, camera, there)));
        let ball = Spot::new();
        scene3d()
            .camera_rx(camera)
            .nodes_rx(move || {
                let made = node(Mesh::ball(0.5)).material(Material::new(Color::hex(0x2563eb)));
                if there.get() {
                    vec![made.spot(ball)]
                } else {
                    Vec::new()
                }
            })
            .node(node(Mesh::cube(1.0)).at_rx(move || (x.get(), 0.0, 3.0)))
            .pin(pin(ball, tag(10.0, 10.0)).hide_behind())
            .width(200.0)
            .height(100.0)
            .into_element()
    });
    let (x, camera, there) = out.get().expect("made");
    assert_eq!(found(&stage.draw()), None, "the cube is in front");
    x.set(2.0);
    // In the middle of the ball, which does not count itself.
    assert_eq!(found(&stage.draw()), Some([95, 45, 105, 55]));
    camera.set(Camera::new((0.0, 0.0, -3.0), (0.0, 0.0, -9.0)));
    assert_eq!(found(&stage.draw()), None, "behind the camera");
    camera.set(front());
    assert!(found(&stage.draw()).is_some());
    there.set(false);
    assert_eq!(found(&stage.draw()), None, "its node is gone");
    there.set(true);
    assert!(found(&stage.draw()).is_some());
}

#[test]
fn a_place_on_a_globe_is_hidden_when_the_globe_turns_it_away() {
    let out: Out<Signal<f32>> = Rc::default();
    let give = Rc::clone(&out);
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |cx| {
        let angle = cx.signal(0.0);
        give.set(Some(angle));
        let globe = Spot::new();
        scene3d()
            .camera(Camera::new((0.0, 0.0, 6.0), Vec3::ZERO).angle(40.0))
            .node(
                node(Mesh::ball(1.0))
                    .turn_rx(move || Turn::y(angle.get()))
                    .spot(globe),
            )
            .pin(pin(globe, tag(6.0, 6.0)).at((0.0, 0.0, 1.0)).hide_behind())
            .size(200.0)
            .into_element()
    });
    let angle = out.get().expect("made");
    for (degrees, seen) in [
        (0.0, true),
        (60.0, true),
        (100.0, false),
        (180.0, false),
        (290.0, true),
    ] {
        angle.set(degrees);
        assert_eq!(found(&stage.draw()).is_some(), seen, "{degrees}");
    }
}

#[test]
fn a_farther_element_is_smaller() {
    let out: Out<Signal<f32>> = Rc::default();
    let give = Rc::clone(&out);
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |cx| {
        let z = cx.signal(0.0);
        give.set(Some(z));
        let spot = Spot::new();
        scene3d()
            .camera(Camera::new((0.0, 0.0, 10.0), Vec3::ZERO))
            .node(group().at_rx(move || (0.0, 0.0, z.get())).spot(spot))
            .pin(pin(spot, tag(40.0, 20.0)).smaller_beyond(10.0))
            .size(200.0)
            .into_element()
    });
    let z = out.get().expect("made");
    for (at, half) in [(5.0, (20, 10)), (0.0, (20, 10)), (-10.0, (10, 5))] {
        z.set(at);
        let (w, h) = half;
        let want = [100 - w, 100 - h, 100 + w, 100 + h];
        assert_eq!(found(&stage.draw()), Some(want), "{at}");
    }
}

#[test]
fn pinned_elements_are_clicked_focused_and_read_like_others() {
    let log: Rc<RefCell<Vec<&str>>> = Rc::default();
    let write = Rc::clone(&log);
    let mut stage = Stage::new((200.0, 100.0), 1.0, move |_| {
        let say = |what: &'static str| {
            let log = Rc::clone(&write);
            move || log.borrow_mut().push(what)
        };
        let label = pin((-3.0, 0.0, 0.0), text("Left")).click_through();
        let button = row()
            .padding(4.0)
            .focusable(true)
            .child("Right")
            .on_click(say("button"));
        scene3d()
            .camera(front())
            .node(node(Mesh::cube((10.0, 5.0, 1.0))).on_click(say("wall")))
            .pin(label)
            .pin(pin((3.0, 0.0, 0.0), button))
            .width(200.0)
            .height(100.0)
            .into_element()
    });
    stage.draw();
    let at = |app: &TestApp, what: &str| {
        let id = app.find(what).expect("it is there");
        app.ui().bounds(id).expect("it has a place")
    };
    for (what, x) in [("Left", 40.0), ("Right", 160.0)] {
        let bounds = at(&stage.app, what);
        let middle = (
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
        );
        assert!(
            (middle.0 - x).abs() <= 1.0 && (middle.1 - 50.0).abs() <= 1.0,
            "{middle:?}"
        );
    }
    stage.app.click("Right");
    stage.app.click_at(40.0, 50.0);
    stage.app.click_at(100.0, 50.0);
    assert_eq!(log.take(), ["button", "wall", "wall"]);
    stage.app.key("Tab");
    stage.app.key("Enter");
    assert_eq!(log.take(), ["button"]);
}

#[cfg(feature = "gltf")]
#[test]
fn a_label_rides_on_a_moving_bone() {
    use mara_3d::{ModelFile, Play, model};
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |_| {
        let hand = Spot::new();
        let arm = model(ModelFile::open(glb::arm()).expect("a model"))
            .part("Upper", |upper| {
                upper.child(group().at((0.0, 1.0, 0.0)).spot(hand))
            })
            .play(Play::new("Bend").once());
        scene3d()
            .camera(Camera::new((0.0, 1.0, 10.0), (0.0, 1.0, 0.0)).flat(4.0))
            .node(arm)
            .pin(pin(hand, tag(10.0, 10.0)))
            .size(200.0)
            .into_element()
    });
    // The tip is 50 pixels from the joint in the middle of the picture.
    assert_eq!(found(&stage.draw()), Some([95, 45, 105, 55]));
    stage.app.advance(500);
    let step = (50.0 * std::f32::consts::FRAC_1_SQRT_2).round() as u32;
    let (x, y) = (100 - step, 100 - step);
    assert_eq!(found(&stage.draw()), Some([x - 5, y - 5, x + 5, y + 5]));
    stage.app.advance(600);
    assert_eq!(found(&stage.draw()), Some([45, 95, 55, 105]));
    stage.app.advance(16);
    stage.draw();
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
}

#[test]
fn labels_on_a_scene_look_as_before() {
    for (scale, name) in [(1.0, "pins"), (1.25, "pins-125")] {
        let mut stage = Stage::new((300.0, 200.0), scale, |_| {
            let [near, far] = [Spot::new(), Spot::new()];
            let label = |words: &'static str| {
                row()
                    .padding_x(8.0)
                    .padding_y(4.0)
                    .radius(6.0)
                    .bg(Color::hex(0x111827))
                    .color(Color::WHITE)
                    .child(text(words).font_size(13.0))
            };
            let ball = |color: u32| node(Mesh::ball(0.5)).material(Color::hex(color));
            scene3d()
                .camera(Camera::new((0.5, 2.0, 5.0), (0.0, 0.4, 0.0)).angle(40.0))
                .light(Light::sun((-1.0, -2.0, -1.0)).strength(0.8).shadow())
                .light(Light::around(Color::hex(0xdbe7ff), Color::hex(0x8a7f72)).strength(0.5))
                .node(
                    node(Mesh::plane(9.0, 9.0))
                        .material(Color::hex(0xe7e5e4))
                        .no_shadow(),
                )
                .node(ball(0x2563eb).at((-1.0, 0.5, 0.8)).spot(near))
                .node(ball(0xf59e0b).at((1.2, 0.5, -1.5)).spot(far))
                .pin(pin(near, label("Near")).above(34.0).smaller_beyond(5.0))
                .pin(pin(far, label("Far away")).above(26.0).smaller_beyond(5.0))
                .width(300.0)
                .height(200.0)
                .into_element()
        });
        reference(name, &stage.draw());
    }
}
