//! Scenes as elements: where things are, what light does, and what is painted again.

mod common;

use common::{Stage, apart, reference, repeat};
use mara_3d::{Camera, Light, Material, Mesh, Turn, Vec3, group, node, scene3d};
use mara_reactive::Signal;
use mara_scene::{Damage, host::Wakeup, host::WindowContent};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Straight from the front without perspective: 1 in the scene is 20 logical pixels.
fn front() -> Camera {
    Camera::new((0.0, 0.0, 10.0), Vec3::ZERO).flat(5.0)
}

fn flat(color: u32) -> Material {
    Material::new(Color::hex(color)).unlit()
}

/// A signal made inside the view, for the test to change.
type Out<T> = Rc<Cell<Option<Signal<T>>>>;

fn out<T: 'static>() -> (Out<T>, Out<T>) {
    let cell = Rc::default();
    (Rc::clone(&cell), cell)
}

#[test]
fn a_node_is_where_its_place_size_and_group_say() {
    for scale in [1.0, 1.25] {
        let mut stage = Stage::new((200.0, 100.0), scale, |_| {
            let bar = node(Mesh::cube(1.0))
                .material(flat(0x2563eb))
                .at((1.0, 0.0, 0.0))
                .size((2.0, 0.5, 1.0));
            scene3d()
                .camera(front())
                // Turned a quarter, the bar stands above the middle of its group.
                .node(group().at((-2.0, -1.0, 0.0)).turn(Turn::z(90.0)).child(bar))
                .width(200.0)
                .height(100.0)
                .into_element()
        });
        let pixels = stage.draw();
        // From (-2.25, -1) to (-1.75, 1) in the scene, whose middle is at (100, 50).
        let (left, top, right, bottom) = (55.0, 30.0, 65.0, 70.0);
        for y in 0..pixels.height {
            for x in 0..pixels.width {
                let (cx, cy) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                let edge = [cx - left, right - cx, cy - top, bottom - cy]
                    .into_iter()
                    .fold(f32::INFINITY, f32::min);
                let want = if edge > 0.0 {
                    [0x25, 0x63, 0xeb]
                } else {
                    [255; 3]
                };
                if edge.abs() * scale > 0.51 {
                    assert_eq!(pixels.rgb_at(x, y), want, "{x} {y} at {scale}");
                }
            }
        }
    }
}

/// Worked out by hand: white light of strength 1 straight on a surface of roughness 1 gives
/// its color times 0.96, and 0.01 mirrored.
#[test]
fn a_lit_plane_has_the_color_the_formulas_give() {
    let encode = |light: f32| {
        let v = if light <= 0.003_130_8 {
            light * 12.92
        } else {
            1.055 * light.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    // 0x80 is 0.2159 of full light.
    let base = 0.2159_f32;
    let tilt = 60.0_f32;
    let cases = [
        (0.0, 1.0, base * 0.96 + 0.01),
        (0.0, 0.5, (base * 0.96 + 0.01) * 0.5),
    ];
    for (angle, strength, want) in cases {
        let mut stage = Stage::new((40.0, 40.0), 1.0, move |_| {
            let light = Light::sun(Turn::y(angle).apply(Vec3::new(0.0, 0.0, -1.0)));
            scene3d()
                .camera(front())
                .light(light.strength(strength))
                .node(
                    node(Mesh::cube(4.0)).material(Material::new(Color::hex(0x808080)).rough(1.0)),
                )
                .size(40.0)
                .into_element()
        });
        let got = stage.draw().rgba_at(20, 20);
        let gray = encode(want);
        assert!(apart(got, [gray, gray, gray, 255]) <= 1, "{got:?} {gray}");
    }
    // From the side, the dull part of a strong color falls with the cosine.
    let mut stage = Stage::new((40.0, 40.0), 1.0, move |_| {
        let light = Light::sun(Turn::y(tilt).apply(Vec3::new(0.0, 0.0, -1.0)));
        scene3d()
            .camera(front())
            .light(light)
            .node(node(Mesh::cube(4.0)).material(Material::new(Color::hex(0x808080)).rough(1.0)))
            .size(40.0)
            .into_element()
    });
    let got = f32::from(stage.draw().rgba_at(20, 20)[0]);
    // Half the light; the mirrored part is between 0.002 and 0.02.
    let (least, most) = (encode(base * 0.48 + 0.002), encode(base * 0.48 + 0.02));
    assert!(
        (f32::from(least)..=f32::from(most)).contains(&got),
        "{got} {least} {most}"
    );
}

#[test]
fn soft_light_comes_from_above_and_below() {
    let mut stage = Stage::new((40.0, 40.0), 1.0, |_| {
        scene3d()
            .camera(Camera::new((0.0, 10.0, 0.0), Vec3::ZERO).flat(4.0))
            .light(Light::around(Color::hex(0xff0000), Color::hex(0x0000ff)))
            .node(node(Mesh::cube(8.0)).material(Material::new(Color::WHITE).rough(1.0)))
            .size(40.0)
            .into_element()
    });
    let [r, g, b, _] = stage.draw().rgba_at(20, 20);
    assert!(r > 240 && g == 0 && b < 40, "{r} {g} {b}");
}

fn shapes(shadow: bool) -> Element {
    let sun = Light::sun((-1.0, -1.6, -0.9)).strength(0.9);
    scene3d()
        .camera(Camera::new((1.2, 2.6, 5.6), (0.0, 0.35, 0.0)).angle(34.0))
        .light(if shadow { sun.shadow() } else { sun })
        .light(Light::around(Color::hex(0xdbe7ff), Color::hex(0x8a7f72)).strength(0.45))
        .node(
            node(Mesh::plane(7.0, 5.0))
                .material(Material::new(Color::hex(0xe8e4dc)).rough(0.9))
                .no_shadow(),
        )
        .node(
            node(Mesh::cube(1.0))
                .material(Material::new(Color::hex(0xe11d48)).rough(0.4))
                .at((-1.5, 0.5, 0.0))
                .turn(Turn::y(28.0)),
        )
        .node(
            node(Mesh::ball(0.6))
                .material(Material::new(Color::hex(0xffcf70)).metal(1.0).rough(0.3))
                .at((0.0, 0.6, 0.2)),
        )
        .node(
            node(Mesh::cylinder(0.45, 1.2))
                .material(Material::new(Color::hex(0x0d9488)).rough(0.7))
                .at((1.5, 0.6, -0.3)),
        )
        .width(360.0)
        .height(240.0)
        .bg(Color::hex(0xf1f5f9))
        .radius(20.0)
        .into_element()
}

#[test]
fn shapes_light_and_shadow_look_as_before() {
    for (scale, name) in [(1.0, "shapes"), (1.25, "shapes-125")] {
        let pixels = Stage::new((360.0, 240.0), scale, |_| shapes(true)).draw();
        reference(name, &pixels);
        // The corner is cut round and smooth.
        assert_eq!(pixels.rgb_at(0, 0), [255; 3]);
    }
}

#[test]
fn a_shadow_darkens_the_floor_behind_the_box_and_nothing_else() {
    let [lit, dark] =
        [false, true].map(|shadow| Stage::new((360.0, 240.0), 1.0, move |_| shapes(shadow)).draw());
    let darker = |x: u32, y: u32| i32::from(lit.rgb_at(x, y)[1]) - i32::from(dark.rgb_at(x, y)[1]);
    let mut count = 0;
    for y in 0..240 {
        for x in 0..360 {
            assert!(darker(x, y) >= -2, "brighter at {x} {y}");
            count += u32::from(darker(x, y) > 40);
        }
    }
    assert!(
        (1500..20000).contains(&count),
        "{count} pixels in the shadow"
    );
    // The front of the floor, and the top of the box, which faces the sun.
    assert!(darker(180, 225).abs() <= 1, "{}", darker(180, 225));
}

fn glass(_: Scope) -> Element {
    let pane = |x: f32, z: f32, color: u32| {
        node(Mesh::cube((1.6, 1.6, 0.1)))
            .material(Material::new(Color::hex(color).with_alpha(0.45)).rough(0.1))
            .at((x, 0.0, z))
    };
    scene3d()
        .camera(Camera::new((1.5, 1.2, 5.0), Vec3::ZERO))
        // Named from the front to the back, drawn the other way round.
        .node(pane(0.5, 1.0, 0x2563eb))
        .node(pane(-0.1, 0.0, 0xfacc15))
        .node(pane(-0.6, -1.0, 0xdc2626))
        .node(
            node(Mesh::ball(0.5))
                .material(Color::hex(0x334155))
                .at((0.0, 0.0, -2.0)),
        )
        .width(240.0)
        .height(200.0)
        .into_element()
}

#[test]
fn glass_shows_what_is_behind_it() {
    for (scale, name) in [(1.0, "glass"), (1.25, "glass-125")] {
        reference(name, &Stage::new((240.0, 200.0), scale, glass).draw());
    }
}

/// The same scene is the same picture, whatever was drawn before it.
#[test]
fn equal_draws_give_equal_pictures() {
    repeat("shadow", (360.0, 240.0), |_| shapes(true));
    repeat("no-shadow", (360.0, 240.0), |_| shapes(false));
    repeat("glass", (240.0, 200.0), glass);
}

/// A picture of four colors, read at each side of a box.
#[test]
fn a_picture_lies_upright_on_a_box() {
    let colors = [0xffff_0000, 0xff00_ff00, 0xff00_00ff, 0xffff_ff00];
    let pixels: Vec<u32> = (0..64).map(|i| colors[i % 8 / 4 + i / 32 * 2]).collect();
    let picture = Image::from_premul_bgra8(8, 8, pixels.into()).expect("a picture");
    let seen = |eye: (f32, f32, f32)| {
        let picture = picture.clone();
        let pixels = Stage::new((80.0, 80.0), 1.0, move |_| {
            scene3d()
                .camera(Camera::new(eye, Vec3::ZERO).flat(1.0))
                .node(node(Mesh::cube(1.0)).material(Material::default().picture(picture).unlit()))
                .size(80.0)
                .into_element()
        })
        .draw();
        [(20, 20), (60, 20), (20, 60), (60, 60)].map(|(x, y)| pixels.rgb_at(x, y))
    };
    let want = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
    for eye in [
        (0.0, 0.0, 9.0),
        (0.0, 0.0, -9.0),
        (9.0, 0.0, 0.0),
        (-9.0, 0.0, 0.0),
    ] {
        assert_eq!(seen(eye), want, "from {eye:?}");
    }
}

#[test]
fn a_moved_node_repaints_only_its_scene_and_then_it_is_still() {
    let (give, angle) = out::<f32>();
    let mut stage = Stage::new((400.0, 200.0), 1.0, move |cx| {
        let angle = cx.signal(0.0_f32);
        give.set(Some(angle));
        row()
            .child(
                scene3d()
                    .node(
                        node(Mesh::cube(1.0))
                            .turn_rx(move || Turn::y(angle.get()))
                            .material(Color::hex(0x2563eb)),
                    )
                    .nodes(
                        (0..50)
                            .map(|i| node(Mesh::cube(0.1)).at((i as f32 * 0.1 - 2.5, -1.0, 0.0))),
                    )
                    .size(200.0),
            )
            .child(text("beside"))
    });
    let before = stage.draw();
    stage.app.settle();
    stage.draw();
    assert!(stage.damage == Damage::None, "{:?}", stage.damage);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);

    let angle = angle.get().expect("mounted");
    angle.set(40.0);
    let after = stage.draw();
    let Damage::Rects(rects) = &stage.damage else {
        panic!("{:?}", stage.damage);
    };
    assert!(rects.iter().all(|r| r.right() <= 200), "{rects:?}");
    // One instance and the shared numbers, not 51 and no mesh.
    assert!(stage.stats.uploaded_bytes < 2500, "{:?}", stage.stats);
    assert_ne!(before.raw(), after.raw());
    angle.set(40.0);
    stage.draw();
    assert!(stage.damage == Damage::None);
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
}

#[test]
fn transitions_scripts_and_lists_move_nodes() {
    let (give, far) = out::<bool>();
    let (give_count, count) = out::<usize>();
    let mut stage = Stage::new((200.0, 100.0), 1.0, move |cx| {
        let far = cx.signal(false);
        let count = cx.signal(1_usize);
        give.set(Some(far));
        give_count.set(Some(count));
        let place = move || Vec3::new(if far.get() { 3.0 } else { -3.0 }, 0.0, 0.0);
        let place = animated(place, (ms(200), Ease::LINEAR));
        let blink = Keyframes::new(
            ms(100),
            [(0.0, Color::hex(0xff0000)), (1.0, Color::hex(0x0000ff))],
        )
        .play();
        scene3d()
            .camera(front())
            .node(node(Mesh::cube(1.0)).material(flat(0x16a34a)).at_rx(place))
            .node(
                node(Mesh::cube(1.0))
                    .material_rx(move || Material::new(blink.get()).unlit())
                    .at((0.0, 1.5, 0.0)),
            )
            .nodes_rx(move || {
                let small = |i| {
                    node(Mesh::cube(0.5))
                        .material(flat(0))
                        .at((i as f32, -2.0, 0.0))
                };
                (0..count.get()).map(small).collect()
            })
            .width(200.0)
            .height(100.0)
            .into_element()
    });
    let start = stage.draw();
    assert_eq!(start.rgb_at(40, 50), [0x16, 0xa3, 0x4a]);
    assert_eq!(start.rgb_at(100, 20), [255, 0, 0]);
    far.get().expect("mounted").set(true);
    count.get().expect("mounted").set(3);
    stage.app.advance(100);
    let middle = stage.draw();
    let green = (0..200).filter(|&x| middle.rgb_at(x, 50) == [0x16, 0xa3, 0x4a]);
    let green: Vec<u32> = green.collect();
    assert!(
        green.iter().all(|x| (70..130).contains(x)) && green.len() > 15,
        "{green:?}"
    );
    assert_eq!(middle.rgb_at(40, 50), [255; 3]);
    stage.app.advance(400);
    let end = stage.draw();
    assert_eq!(end.rgb_at(160, 50), [0x16, 0xa3, 0x4a]);
    assert_eq!(end.rgb_at(100, 20), [0, 0, 255]);
    for x in [100, 120, 140] {
        assert_eq!(end.rgb_at(x, 90), [0; 3]);
    }
    assert_eq!(stage.app.ui().next_wakeup(), Wakeup::Idle);
}
