//! Model files: what they look like, their parts, and files that are broken.

mod common;
#[path = "common/glb.rs"]
mod glb;

use common::{Stage, apart, reference};
use glb::{Glb, QUARTERS, arm, chest, square};
use mara_3d::{
    Camera, Light, Material, Mesh, ModelError, ModelExt, ModelFile, ModelState, Node, Turn, Vec3,
    Vertex, model, node, scene3d,
};
use mara_reactive::{Runtime, Signal};
use mara_scene::{Damage, Image};
use mara_testing::Pixels;
use mara_ui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn front() -> Camera {
    Camera::new((0.0, 0.0, 10.0), Vec3::ZERO).flat(2.0)
}

fn file(bytes: Vec<u8>) -> ModelFile {
    let file = ModelFile::open(bytes).expect("a model");
    assert_eq!(file.notes(), [""; 0]);
    file
}

/// A picture of 40 x 40 pixels that `node` fills if it is 2 wide and high.
fn shot(node: impl FnOnce() -> Node + 'static, lights: &'static [Light]) -> Pixels {
    let mut stage = Stage::new((40.0, 40.0), 1.0, move |_| {
        let scene = scene3d().camera(front()).node(node()).size(40.0);
        let lit = lights
            .iter()
            .fold(scene, |scene, light| scene.light(*light));
        lit.into_element()
    });
    stage.draw()
}

/// The same with the usual light.
fn usual(bytes: Vec<u8>) -> Pixels {
    let file = file(bytes);
    shot(move || model(file), &[])
}

fn same(a: &Pixels, b: &Pixels, by: u8, what: &str) {
    for y in 0..a.height {
        for x in 0..a.width {
            let (p, q) = (a.rgba_at(x, y), b.rgba_at(x, y));
            assert!(apart(p, q) <= by, "{what}: {p:?} {q:?} at {x} {y}");
        }
    }
}

fn plane(normal: Vec3) -> Mesh {
    let corner = |x: f32, y: f32| Vertex {
        at: Vec3::new(x, y, 0.0),
        normal,
        uv: (x * 0.5 + 0.5, 0.5 - y * 0.5),
    };
    let corners = [
        corner(-1.0, 1.0),
        corner(-1.0, -1.0),
        corner(1.0, -1.0),
        corner(1.0, 1.0),
    ];
    Mesh::new(corners, [0, 1, 2, 0, 2, 3]).expect("a mesh")
}

fn image(width: u32, pixels: &[[u8; 4]]) -> Image {
    Image::from_straight_rgba8(width, pixels.len() as u32 / width, pixels.as_flattened())
        .expect("a picture")
}

const FRONT: Vec3 = Vec3::new(0.0, 0.0, 1.0);

#[test]
fn a_square_with_a_picture_is_the_same_as_one_made_in_code() {
    let got = usual(square(
        &[(2, &QUARTERS)],
        r#""pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.25, "roughnessFactor": 0.5}"#,
    ));
    let by_hand = shot(
        || {
            let material = Material::default().picture(image(2, &QUARTERS));
            node(plane(FRONT)).material(material.metal(0.25).rough(0.5))
        },
        &[],
    );
    same(&got, &by_hand, 0, "plain");
}

/// The other shader, given nothing to do, agrees with the usual one.
#[test]
fn maps_that_say_nothing_change_nothing() {
    let level = [[128, 128, 255, 255]];
    let white = [[255; 4]];
    let got = usual(square(
        &[(2, &QUARTERS), (1, &level), (1, &white)],
        r#""pbrMetallicRoughness": {"baseColorTexture": {"index": 0},
            "metallicRoughnessTexture": {"index": 2}, "metallicFactor": 0.25, "roughnessFactor": 0.5},
        "normalTexture": {"index": 1}, "occlusionTexture": {"index": 2},
        "emissiveTexture": {"index": 2}"#,
    ));
    let by_hand = shot(
        || {
            let material = Material::default().picture(image(2, &QUARTERS));
            node(plane(FRONT)).material(material.metal(0.25).rough(0.5))
        },
        &[],
    );
    same(&got, &by_hand, 1, "level");
}

/// A normal map that tilts everywhere the same looks like a surface whose normals do.
#[test]
fn a_normal_map_tilts_the_light() {
    let lights: &[Light] = &[
        Light::sun(Vec3::new(-0.3, -0.5, -1.0)).strength(0.6),
        Light::around(Color::WHITE, Color::BLACK).strength(0.5),
    ];
    let lights: &'static [Light] = Box::leak(lights.to_vec().into());
    let mut tilted = 0;
    for (pixel, normal) in [
        // To the right, up, and both by 3-4-5 triangles.
        ([204, 128, 230, 255], Vec3::new(0.6, 0.0, 0.8)),
        ([128, 204, 230, 255], Vec3::new(0.0, 0.6, 0.8)),
        ([52, 128, 230, 255], Vec3::new(-0.6, 0.0, 0.8)),
    ] {
        let bytes = square(
            &[(1, &[pixel])],
            r#""pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.5, 0.5, 1], "metallicFactor": 0, "roughnessFactor": 0.4},
            "normalTexture": {"index": 0}"#,
        );
        let file = file(bytes);
        let got = shot(move || model(file), lights);
        let material = || Material::new(Color::hex(0xbcbcbc)).rough(0.4);
        let by_hand = shot(move || node(plane(normal)).material(material()), lights);
        same(&got, &by_hand, 3, &format!("{normal:?}"));
        let level = shot(move || node(plane(FRONT)).material(material()), lights);
        tilted += u32::from(apart(level.rgba_at(20, 20), got.rgba_at(20, 20)) > 8);
    }
    assert!(tilted >= 2, "it can be told from a level one");
}

fn encode(light: f32) -> u8 {
    let v = if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round() as u8
}

/// Worked out by hand: a rough surface of half the light reflects 0.48 of a sun in front of it
/// and mirrors 0.01. Soft light does not get to where occlusion is 0.
#[test]
fn occlusion_takes_the_soft_light_and_not_the_sun() {
    let sun = Light::sun(-FRONT);
    let around = Light::around(Color::WHITE, Color::WHITE);
    let lights: &'static [Light] = Box::leak(vec![sun, around].into());
    // Left half dark, right half open.
    let pixels = [[0, 0, 0, 255], [0, 0, 0, 255], [255; 4], [255; 4]];
    let material = r#""pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.5, 0.5, 1], "metallicFactor": 0},
        "occlusionTexture": {"index": 0}"#;
    let dark = file(square(&[(4, &pixels)], material));
    let got = shot(move || model(dark), lights);
    let want = encode(0.5 * 0.96 + 0.01);
    assert!(
        got.rgba_at(10, 20)[0].abs_diff(want) <= 1,
        "{:?} {want}",
        got.rgba_at(10, 20)
    );
    assert!(got.rgba_at(30, 20)[0] > want + 40);
}

#[test]
fn metal_rough_and_glow_come_from_their_pictures() {
    // Glow: nothing on the left, orange on the right.
    let glow = [
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [255, 128, 0, 255],
        [255, 128, 0, 255],
    ];
    let dark: &'static [Light] = Box::leak(vec![Light::sun(FRONT)].into());
    let bytes = square(
        &[(4, &glow)],
        r#""emissiveFactor": [1, 1, 1], "emissiveTexture": {"index": 0}"#,
    );
    let lamp = file(bytes);
    let got = shot(move || model(lamp), dark);
    assert_eq!(got.rgba_at(8, 20), [0, 0, 0, 255]);
    assert!(apart(got.rgba_at(32, 20), [255, 128, 0, 255]) <= 1);

    // Roughness in green, metal in blue: left rough plastic, right smooth metal.
    let surface = [
        [0, 255, 0, 255],
        [0, 255, 0, 255],
        [0, 64, 255, 255],
        [0, 64, 255, 255],
    ];
    let bytes = square(
        &[(4, &surface)],
        r#""pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.3, 0.1, 1], "metallicRoughnessTexture": {"index": 0}}"#,
    );
    let mixed = file(bytes);
    let got = shot(move || model(mixed), &[]);
    for (x, metal, rough) in [(8, 0.0, 1.0), (32, 1.0, 64.0 / 255.0)] {
        let color = [0.8, 0.3, 0.1].map(|v| f32::from(encode(v)) / 255.0);
        let material = Material::new(Color::new(color[0], color[1], color[2], 1.0));
        let material = material.metal(metal).rough(rough);
        let want = shot(move || node(plane(FRONT)).material(material), &[]);
        let (got, want) = (got.rgba_at(x, 20), want.rgba_at(x, 20));
        assert!(apart(got, want) <= 3, "{got:?} {want:?}");
    }
}

#[test]
fn alpha_is_solid_cut_or_see_through_as_the_file_says() {
    let pixels = [
        [200, 40, 40, 102],
        [200, 40, 40, 102],
        [40, 200, 40, 204],
        [40, 200, 40, 204],
    ];
    let look = |mode: &str| {
        usual(square(
            &[(4, &pixels)],
            &format!(
                r#""extensions": {{"KHR_materials_unlit": {{}}}}, {mode}
                "pbrMetallicRoughness": {{"baseColorTexture": {{"index": 0}}}}"#
            ),
        ))
    };
    let at = |p: &Pixels| [p.rgba_at(8, 20), p.rgba_at(32, 20)];
    let (red, green) = ([200, 40, 40, 255], [40, 200, 40, 255]);
    let near = |got: [[u8; 4]; 2], want: [[u8; 4]; 2]| {
        assert!(
            got.iter().zip(want).all(|(a, b)| apart(*a, b) <= 1),
            "{got:?} {want:?}"
        );
    };
    let white = [255; 4];
    near(at(&look("")), [red, green]);
    near(at(&look(r#""alphaMode": "MASK","#)), [white, green]);
    near(
        at(&look(r#""alphaMode": "MASK", "alphaCutoff": 0.9,"#)),
        [white, white],
    );
    // Two fifths and four fifths of the color over white.
    let over = |c: [u8; 4], a: f32| c.map(|v| (f32::from(v) * a + 255.0 * (1.0 - a)).round() as u8);
    near(
        at(&look(r#""alphaMode": "BLEND","#)),
        [over(red, 0.4), over(green, 0.8)],
    );
}

/// A cut that runs across pixels covers them in part, as the edge of a shape does.
#[test]
fn a_cut_edge_has_no_steps() {
    // From nothing at the left to everything at the right, more so further down.
    let pixels: Vec<[u8; 4]> = (0..64 * 64)
        .map(|i| {
            let (x, y) = (i % 64, i / 64);
            [0, 0, 0, (x * 8 + y * 2 - 190).clamp(0, 255) as u8]
        })
        .collect();
    let got = usual(square(
        &[(64, &pixels)],
        r#""alphaMode": "MASK", "extensions": {"KHR_materials_unlit": {}},
        "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}"#,
    ));
    let grays = (0..40).flat_map(|y| (0..40).map(move |x| (x, y)));
    let grays: Vec<u8> = grays.map(|(x, y)| got.rgba_at(x, y)[0]).collect();
    let between = grays.iter().filter(|v| (1..255).contains(*v)).count();
    assert!((20..=80).contains(&between), "{between}");
    let mut kinds: Vec<u8> = grays;
    kinds.sort_unstable();
    kinds.dedup();
    assert!(kinds.len() >= 4, "{kinds:?}");
}

#[test]
fn colors_of_corners_and_missing_normals() {
    let mut file = Glb::default();
    let at = file.floats(
        3,
        &[
            -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0,
        ],
    );
    let paint = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
    let paint = file.floats(3, &paint);
    // A fan, and no normals: they come from the triangles.
    let bytes = file.finish(&format!(
        r#""nodes": [{{"mesh": 0}}], "materials": [{{"pbrMetallicRoughness": {{"metallicFactor": 0}}}}],
        "meshes": [{{"primitives": [{{"mode": 6, "material": 0, "attributes": {{"POSITION": {at}, "COLOR_0": {paint}}}}}]}}]"#
    ));
    let got = usual(bytes);
    let (top, bottom) = (got.rgba_at(20, 1), got.rgba_at(20, 38));
    assert!(top[2] > 200 && top[0] < 100, "{top:?}");
    assert!(bottom[0] > 200 && bottom[2] < 100, "{bottom:?}");
    let plain = shot(
        || node(plane(FRONT)).material(Material::new(Color::hex(0xff0000)).rough(1.0)),
        &[],
    );
    let (got, want) = (got.rgba_at(0, 39), plain.rgba_at(0, 39));
    // A hundredth of the corner above is in it.
    assert!(apart(got, want) <= 14, "{got:?} {want:?}");
}

fn look_at_chest() -> Camera {
    Camera::new((2.5, 3.0, 5.0), (0.0, 0.6, 0.0)).angle(32.0)
}

#[test]
fn a_chest_and_an_arm_look_as_before() {
    for (scale, name) in [(1.0, "models"), (1.25, "models-125")] {
        let mut stage = Stage::new((360.0, 220.0), scale, |_| {
            let chest = file(chest());
            let lid = |lid: Node| lid.turn(Turn::x(-50.0));
            let bend = |upper: Node| upper.turn(Turn::z(60.0));
            scene3d()
                .camera(look_at_chest())
                .light(Light::sun((-1.0, -2.0, -1.0)).strength(0.9).shadow())
                .light(Light::around(Color::hex(0xdbe7ff), Color::hex(0x8a7f72)).strength(0.5))
                .node(
                    node(Mesh::plane(9.0, 9.0))
                        .material(Color::hex(0xe7e5e4))
                        .no_shadow(),
                )
                .node(model(&chest).at((-0.9, 0.0, 0.0)).part("Lid", lid))
                .node(model(arm()).at((1.6, 0.0, 0.0)).part("Upper", bend))
                .width(360.0)
                .height(220.0)
                .into_element()
        });
        reference(name, &stage.draw());
    }
}

/// A signal made inside the view, for the test to change.
type Out<T> = Rc<Cell<Option<Signal<T>>>>;

#[test]
fn parts_are_found_by_name_clicked_colored_hidden_and_turned() {
    let chest = file(chest());
    assert_eq!(
        chest.parts().collect::<Vec<_>>(),
        ["Chest", "Body", "Lid", "Front", "Lamp"]
    );
    assert_eq!(chest.surfaces().collect::<Vec<_>>(), ["Boards", "Wood"]);
    assert_eq!(chest.triangles(), 24);
    assert_eq!(
        chest.bounds(),
        (Vec3::new(-1.0, 0.0, -0.6), Vec3::new(1.0, 1.3, 0.6))
    );
    let (name, camera) = chest.cameras().next().expect("a camera");
    // 4 high, at the height of the middle of the body.
    assert_eq!((name, camera.at), ("Front", Vec3::new(0.0, 0.5, 8.0)));
    assert_eq!(chest.lights().count(), 1);

    let log: Rc<RefCell<Vec<&str>>> = Rc::default();
    let (shown, angle, paint): (Out<bool>, Out<f32>, Out<Color>) = Default::default();
    let (say, make) = (
        Rc::clone(&log),
        (shown.clone(), angle.clone(), paint.clone()),
    );
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |cx| {
        let (shown, angle) = (cx.signal(true), cx.signal(0.0));
        let paint = cx.signal(Color::hex(0x00ff00));
        make.0.set(Some(shown));
        make.1.set(Some(angle));
        make.2.set(Some(paint));
        let said = |what: &'static str| {
            let log = Rc::clone(&say);
            move || log.borrow_mut().push(what)
        };
        let chest = model(&chest)
            .on_click(said("chest"))
            .surface_rx("Wood", paint)
            .part("Lid", |lid| {
                let lid = lid.turn_rx(move || Turn::x(angle.get()));
                lid.shown_rx(shown).on_click(said("lid"))
            });
        scene3d()
            .camera(camera)
            .node(chest)
            .size(200.0)
            .into_element()
    });
    let click = |stage: &mut Stage, x, y| {
        stage.app.click_at(x, y);
        log.take()
    };
    let pixels = stage.draw();
    // 50 pixels are 1 in the scene, whose height 0.5 is in the middle.
    let lid = pixels.rgba_at(100, 67);
    assert!(lid[1] > 150 && lid[0] < 90 && lid[2] < 90, "{lid:?}");
    assert_eq!(click(&mut stage, 100.0, 67.0), ["lid", "chest"]);
    assert_eq!(click(&mut stage, 100.0, 100.0), ["chest"]);
    assert_eq!(click(&mut stage, 100.0, 10.0), [""; 0]);

    let get = |out: &Out<Color>| out.get().expect("made");
    get(&paint).set(Color::hex(0x0000ff));
    let lid = stage.draw().rgba_at(100, 67);
    assert!(lid[2] > 150 && lid[1] < 90, "{lid:?}");
    // Turned up by a quarter it stands on the hinge: 1.2 high.
    angle.get().expect("made").set(-90.0);
    let pixels = stage.draw();
    assert!(
        pixels.rgba_at(100, 20)[2] > 100,
        "{:?}",
        pixels.rgba_at(100, 20)
    );
    assert_eq!(click(&mut stage, 100.0, 20.0), ["lid", "chest"]);
    shown.get().expect("made").set(false);
    assert_eq!(stage.draw().rgba_at(100, 20), [255; 4]);
    assert_eq!(click(&mut stage, 100.0, 20.0), [""; 0]);
    // Nothing changed: nothing is painted.
    stage.draw();
    assert_eq!(stage.damage, Damage::None);
}

#[test]
fn a_bent_arm_is_hit_where_it_shows() {
    let hits: Rc<Cell<u32>> = Rc::default();
    let count = Rc::clone(&hits);
    let arm = file(arm());
    let (low, high) = arm.bounds();
    assert!(
        (high.y - 2.0).abs() < 1e-5 && low.y.abs() < 1e-5 && high.x < 0.3,
        "{high:?}"
    );
    let mut stage = Stage::new((200.0, 200.0), 1.0, move |_| {
        let camera = Camera::new((0.0, 1.0, 10.0), (0.0, 1.0, 0.0)).flat(4.0);
        // Shares its bones with the one in front, and stands elsewhere.
        let other = model(&arm).at((1.2, 0.0, 0.0));
        let arm = model(&arm).part("Upper", |upper| upper.turn(Turn::z(90.0)));
        let arm = arm.on_click(move || count.set(count.get() + 1));
        scene3d()
            .camera(camera)
            .node(arm)
            .node(other)
            .size(200.0)
            .into_element()
    });
    let pixels = stage.draw();
    // 50 pixels are 1: the middle is at height 1, where the upper half lies to the left.
    let there = |x, y| pixels.rgba_at(x, y) != [255; 4];
    assert!(there(60, 100) && !there(100, 60) && there(100, 130));
    assert!(there(160, 60) && there(160, 130));
    for (x, y, want) in [
        (60.0, 100.0, 1),
        (100.0, 60.0, 1),
        (100.0, 130.0, 2),
        (160.0, 60.0, 2),
    ] {
        stage.app.click_at(x, y);
        assert_eq!(hits.get(), want, "{x} {y}");
    }
}

#[test]
fn one_file_is_kept_once_and_freed_when_nobody_shows_it() {
    let folder = std::env::temp_dir().join(format!("mara-3d-model-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join("chest.glb");
    std::fs::write(&path, chest()).expect("writes");
    let first = ModelFile::open(path.clone()).expect("a model");
    assert_eq!(first, ModelFile::open(path.clone()).expect("the same"));
    assert_ne!(first, ModelFile::open(chest()).expect("another"));
    drop(first);

    let shown: Out<bool> = Rc::default();
    let (make, from) = (Rc::clone(&shown), path.clone());
    let mut stage = Stage::new((100.0, 100.0), 1.0, move |cx| {
        let shown = cx.signal(true);
        make.set(Some(shown));
        scene3d()
            .camera(look_at_chest())
            .nodes_rx(move || {
                let some = |x: f32| model(from.as_path()).at((x, 0.0, 0.0));
                if shown.get() {
                    vec![some(-1.0), some(1.0)]
                } else {
                    Vec::new()
                }
            })
            .size(100.0)
            .into_element()
    });
    let wait = std::time::Instant::now();
    while stage.draw().rgba_at(50, 50) == [255; 4] {
        assert!(wait.elapsed().as_secs() < 20, "it never comes");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let full = stage.gpu.memory().space_bytes;
    // Two chests: their two meshes and one picture are there once. 48 corners of 8 numbers, 72
    // indices, and the picture with its smaller versions.
    let once = 48 * 32 + 72 * 4 + (256 + 64 + 16 + 4 + 1) * 4;
    shown.get().expect("made").set(false);
    stage.draw();
    let left = stage.gpu.memory().space_bytes;
    assert!(full - left >= once, "{full} {left}");
    assert!(full - left < 2 * once, "{full} {left}");
    std::fs::remove_file(&path).expect("removes");
    std::fs::remove_dir(&folder).expect("removes");
}

/// The guide shows this chest. `MARA_UPDATE_SNAPSHOTS=1` writes its file.
#[test]
fn the_chest_of_the_guide_is_this_one() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../mara/examples/support/chest.glb"
    );
    if std::env::var_os("MARA_UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path, chest()).expect("writes");
    }
    // Not where only the test itself was brought to.
    if let Ok(kept) = std::fs::read(path) {
        assert!(kept == chest(), "{path} is not what the code makes");
    }
}

#[test]
fn a_model_that_cannot_be_read_says_why() {
    let state: Rc<Cell<Option<mara_3d::ModelLoad>>> = Rc::default();
    let out = Rc::clone(&state);
    let mut stage = Stage::new((40.0, 40.0), 1.0, move |cx| {
        let load = cx.load_model("/not/there.glb");
        assert_eq!(load.state(), ModelState::Loading, "nobody waits for it");
        out.set(Some(load));
        scene3d().node(model(load)).size(40.0).into_element()
    });
    stage.draw();
    let load = state.get().expect("made");
    let wait = std::time::Instant::now();
    while load.state() == ModelState::Loading {
        assert!(wait.elapsed().as_secs() < 20, "it never comes");
        std::thread::sleep(std::time::Duration::from_millis(5));
        Runtime::flush();
    }
    assert!(matches!(
        load.state(),
        ModelState::Failed(ModelError::File(_))
    ));

    let error = |bytes: &[u8]| {
        ModelFile::open(bytes.to_vec())
            .expect_err("refused")
            .to_string()
    };
    assert!(error(b"hello").contains("broken"));
    for (needs, word) in [
        ("KHR_draco_mesh_compression", "Draco"),
        ("KHR_texture_basisu", "KTX"),
        ("EXT_meshopt_compression", "EXT_meshopt_compression"),
    ] {
        let rest = format!(r#""extensionsRequired": ["{needs}"]"#);
        assert!(
            error(&Glb::default().finish(&rest)).contains(word),
            "{needs}"
        );
    }
    let text = |rest: &str| error(&Glb::default().finish(rest));
    assert!(
        text(r#""nodes": [{"children": [0]}], "scenes": [{"nodes": [0]}]"#).contains("two places")
    );
    assert!(text(r#""nodes": [{"mesh": 3}]"#).contains("mesh 3"));
    let deep: Vec<String> = (1..2000)
        .map(|i| format!(r#"{{"children": [{i}]}}"#))
        .collect();
    assert!(text(&format!(r#""nodes": [{}, {{}}]"#, deep.join(","))).contains("deep"));
    assert!(
        text(r#""buffers": [], "accessors": [{"count": 2000000000, "componentType": 5126, "type": "VEC3"}],
            "nodes": [{"mesh": 0}], "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]"#)
        .contains("too large")
    );
}

/// Cuts files short everywhere and changes bytes: an error or a model, but no panic.
#[test]
fn broken_files_never_panic() {
    let normal = [[128, 128, 255, 255], [90, 128, 220, 255]];
    let maps = square(
        &[(2, &QUARTERS), (2, &normal)],
        r#""pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicRoughnessTexture": {"index": 1}},
        "normalTexture": {"index": 1}, "alphaMode": "MASK""#,
    );
    // Every run is the same, whatever the machine.
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let (mut read, mut refused) = (0, 0);
    for file in [chest(), arm(), maps] {
        let mut check = |bytes: Vec<u8>| match ModelFile::open(bytes) {
            Ok(model) => {
                let _ = (model.bounds(), model.triangles(), model.parts().count());
                read += 1;
            }
            Err(error) => {
                assert!(!error.to_string().contains("panicked"));
                refused += 1;
            }
        };
        for end in (0..file.len()).step_by(37) {
            check(file[..end].to_vec());
        }
        for round in 0..4000 {
            let mut bytes = file.clone();
            for _ in 0..=random(3) {
                let at = random(bytes.len());
                bytes[at] = match round % 4 {
                    0 => b'0' + random(10) as u8,
                    1 => bytes[at] ^ (1 << random(8)),
                    2 => [0, 255, 127, 128][random(4)],
                    _ => random(256) as u8,
                };
            }
            check(bytes);
        }
    }
    println!("{read} read, {refused} refused");
    assert!(read > 1000 && refused > 1000, "{read} {refused}");
}
