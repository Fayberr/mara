//! 3D pictures through the renderer, with shaders as small as they get, so that every pixel can
//! be worked out by hand.
#![cfg(feature = "3d")]

mod common;

use common::DemoFont;
use mara_gpu::{Canvas, Gpu};
use mara_scene::{
    Clip, Damage, DamageTracker, Image, Layer, Op, RectOp, Scene, Shape, Space, SpaceDepth,
    SpaceDraw, SpaceId, SpaceMesh, SpaceOp, SpaceShader,
};
use mara_types::{Affine, Color, Corners, Rect};
use std::sync::Arc;

/// Corners in clip space plus an offset per instance, and a color per instance.
const FLAT: &str = "
    struct Out { @builtin(position) at: vec4<f32>, @location(0) color: vec4<f32> }
    @vertex fn vs_main(
        @location(0) at: vec3<f32>, @location(1) by: vec3<f32>, @location(2) color: vec4<f32>,
    ) -> Out { return Out(vec4<f32>(at + by, 1.0), color); }
    @fragment fn fs_main(in: Out) -> @location(0) vec4<f32> { return in.color; }
";

fn shader(wgsl: &'static str) -> Arc<SpaceShader> {
    Arc::new(SpaceShader {
        wgsl: wgsl.into(),
        vertex: &[3],
        instance: &[3, 4],
    })
}

/// A box of clip space from `(-half, -half)` to `(half, half)` at depth 0, seen from the front.
fn square(half: f32) -> Arc<SpaceMesh> {
    let h = half;
    let corners = [-h, -h, 0.0, h, -h, 0.0, h, h, 0.0, -h, h, 0.0];
    Arc::new(SpaceMesh::new(3, corners, [0, 1, 2, 0, 2, 3]).expect("a square"))
}

fn draw(mesh: &Arc<SpaceMesh>, first: u32) -> SpaceDraw {
    SpaceDraw {
        shader: shader(FLAT),
        mesh: Arc::clone(mesh),
        images: [None, None, None],
        first: first * 7,
        count: 1,
        see_through: false,
        two_sided: false,
    }
}

fn space(size: (u32, u32), instances: &[f32], draws: Vec<SpaceDraw>) -> Space {
    Space {
        id: SpaceId::unique(),
        revision: 1,
        size,
        clear: Color::TRANSPARENT,
        globals: Arc::from([]),
        instances: instances.into(),
        depth: None,
        draws,
    }
}

const RED: [f32; 7] = [0.0, 0.0, 0.5, 1.0, 0.0, 0.0, 1.0];

/// A red square over the middle half of a picture.
fn red(size: (u32, u32)) -> Space {
    space(size, &RED, vec![draw(&square(0.5), 0)])
}

fn on_white(size: (u32, u32), ops: impl IntoIterator<Item = Op>) -> Scene {
    let mut scene = Scene::new(size, Color::WHITE);
    for op in ops {
        scene.push(op);
    }
    scene
}

struct Test {
    gpu: Gpu,
    canvas: Canvas,
}

impl Test {
    fn new() -> Self {
        Self {
            gpu: Gpu::headless(common::adapter()).expect("a software driver"),
            canvas: Canvas::default(),
        }
    }

    fn draw(&mut self, scene: &Scene, damage: Damage) -> Vec<u32> {
        self.gpu
            .render(&mut self.canvas, scene, damage, &mut DemoFont)
            .expect("renders");
        self.gpu.read(&self.canvas).expect("reads")
    }

    fn full(&mut self, scene: &Scene) -> Vec<u32> {
        let pixels = self.draw(scene, Damage::Full);
        assert_eq!(self.gpu.space_error(), None);
        pixels
    }
}

const W: u32 = 0xffff_ffff;
const R: u32 = 0xffff_0000;

fn at(pixels: &[u32], width: u32, x: u32, y: u32) -> u32 {
    pixels[(y * width + x) as usize]
}

#[test]
fn a_square_covers_exactly_its_pixels() {
    let mut test = Test::new();
    let op = SpaceOp::new(Arc::new(red((40, 20))), Rect::new(10.0, 5.0, 40.0, 20.0));
    let pixels = test.full(&on_white((60, 30), [Op::Space(op)]));
    for y in 0..30 {
        for x in 0..60 {
            let inside = (20..40).contains(&x) && (10..20).contains(&y);
            let want = if inside { R } else { W };
            assert_eq!(at(&pixels, 60, x, y), want, "{x} {y}");
        }
    }
}

#[test]
fn nearer_things_hide_farther_ones_in_any_order_and_see_through_ones_mix() {
    let mut test = Test::new();
    let mesh = square(1.0);
    // Blue nearer than red, drawn first; then half transparent green nearer than both, and one
    // behind them that must not show.
    let numbers = [
        [0.0, 0.0, 0.2, 0.0, 0.0, 1.0, 1.0],
        RED,
        [0.0, 0.0, 0.1, 0.0, 0.5, 0.0, 0.5],
        [0.0, 0.0, 0.9, 0.5, 0.5, 0.5, 0.5],
    ]
    .concat();
    let mut draws: Vec<_> = (0..4).map(|i| draw(&mesh, i)).collect();
    draws[2].see_through = true;
    draws[3].see_through = true;
    let op = SpaceOp::new(
        Arc::new(space((8, 8), &numbers, draws)),
        Rect::new(0.0, 0.0, 8.0, 8.0),
    );
    let pixels = test.full(&on_white((8, 8), [Op::Space(op)]));
    // Half of 255 is between two levels, and cards round it either way.
    let half = |p: u32| matches!(p & 255, 0x7f | 0x80);
    assert!(
        pixels
            .iter()
            .all(|&p| p >> 16 == 0xff00 && half(p) && half(p >> 8)),
        "{:x}",
        pixels[0]
    );
}

#[test]
fn the_back_of_a_triangle_shows_only_when_asked_for() {
    let mut test = Test::new();
    let back = SpaceMesh::new(
        3,
        [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0],
        [0, 2, 1],
    );
    let back = Arc::new(back.expect("a triangle"));
    for two_sided in [false, true] {
        let mut draws = vec![draw(&back, 0)];
        draws[0].two_sided = two_sided;
        let op = SpaceOp::new(
            Arc::new(space((8, 8), &RED, draws)),
            Rect::new(0.0, 0.0, 8.0, 8.0),
        );
        let pixels = test.full(&on_white((8, 8), [Op::Space(op)]));
        assert_eq!(at(&pixels, 8, 6, 6), if two_sided { R } else { W });
    }
}

#[test]
fn slanted_edges_are_smooth() {
    let mut test = Test::new();
    let triangle = [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 0.7, 0.0];
    let mesh = Arc::new(SpaceMesh::new(3, triangle, [0, 1, 2]).expect("a triangle"));
    let op = SpaceOp::new(
        Arc::new(space((32, 32), &RED, vec![draw(&mesh, 0)])),
        Rect::new(0.0, 0.0, 32.0, 32.0),
    );
    let pixels = test.full(&on_white((32, 32), [Op::Space(op)]));
    // With four samples the white left in an edge pixel is a quarter, a half or three.
    let mut seen = std::collections::BTreeSet::new();
    let mut area = 0.0;
    for p in &pixels {
        let white = p & 255;
        seen.insert(white);
        area += 1.0 - f64::from(white) / 255.0;
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
    // Half of 32 by 27.2 pixels.
    assert!((area - 435.2).abs() < 4.0, "{area}");
}

/// Everything an image goes through, compared with the same red square as a plain rect.
#[test]
fn a_picture_is_clipped_faded_turned_and_covered_like_any_content() {
    let mut test = Test::new();
    let full = square(1.0);
    for scale in [1.0_f32, 1.25] {
        let px = |v: f32| v * scale;
        let size = (px(64.0) as u32, px(48.0) as u32);
        let canvas = (px(120.0) as u32, px(120.0) as u32);
        let filled = Arc::new(space(size, &RED, vec![draw(&full, 0)]));
        let rect = Rect::new(px(20.0), px(24.0), size.0 as f32, size.1 as f32);
        let mut round = Shape::rect(rect);
        round.radii = Corners::from(px(12.0));
        let turned = Affine::translate(px(50.0), px(50.0))
            * Affine::rotate(0.4)
            * Affine::translate(px(-50.0), px(-50.0));
        let mut layer = Layer::new(Rect::new(0.0, 0.0, px(70.0), px(120.0)));
        let mut cut = Shape::rect(Rect::new(px(10.0), px(10.0), px(50.0), px(50.0)));
        cut.radii = Corners::from(px(20.0));
        layer.clip = Some(Clip::Shape(cut));
        layer.opacity = 0.6;
        for (what, shape, transform, layer) in [
            ("round", round, Affine::IDENTITY, None),
            ("turned", round, turned, None),
            ("in a layer", round, Affine::IDENTITY, Some(layer.clone())),
            ("turned in a layer", Shape::rect(rect), turned, Some(layer)),
        ] {
            let mut op = SpaceOp::new(Arc::clone(&filled), shape);
            op.transform = transform;
            let mut plain = RectOp::new(shape, Color::new(1.0, 0.0, 0.0, 1.0));
            plain.transform = transform;
            let top = RectOp::new(
                Rect::new(px(40.0), px(40.0), px(30.0), px(10.0)),
                Color::new(0.0, 0.0, 0.0, 0.5),
            );
            let wrap = |op: Op| {
                let inside = [op, Op::Rect(top.clone())];
                let ops: Vec<Op> = match &layer {
                    Some(layer) => std::iter::once(Op::PushLayer(layer.clone()))
                        .chain(inside)
                        .chain([Op::PopLayer])
                        .collect(),
                    None => inside.into(),
                };
                on_white(canvas, ops)
            };
            let got = test.full(&wrap(Op::Space(op)));
            let want = test.full(&wrap(Op::Rect(plain)));
            let worst = got
                .iter()
                .zip(&want)
                .flat_map(|(a, b)| a.to_le_bytes().into_iter().zip(b.to_le_bytes()))
                .map(|(a, b)| a.abs_diff(b))
                .max();
            assert!(worst <= Some(2), "{what} at {scale}: off by {worst:?}");
        }
    }
}

#[test]
fn opacity_of_the_operation() {
    let mut test = Test::new();
    let mut op = SpaceOp::new(Arc::new(red((16, 16))), Rect::new(0.0, 0.0, 16.0, 16.0));
    op.opacity = 0.5;
    let pixels = test.full(&on_white((16, 16), [Op::Space(op)]));
    assert_eq!(
        at(&pixels, 16, 8, 8) & 0xffff_fefe,
        0xffff_7e7e & 0xffff_fefe
    );
}

/// Binding 1 to 3, smooth and repeated, and colors read as light.
#[test]
fn pictures_are_read_as_light_and_missing_ones_as_white() {
    const TEXTURED: &str = "
        @group(0) @binding(1) var one: texture_2d<f32>;
        @group(0) @binding(2) var two: texture_2d<f32>;
        @group(0) @binding(5) var smooth_: sampler;
        struct Out { @builtin(position) at: vec4<f32>, @location(0) uv: vec2<f32> }
        @vertex fn vs_main(
            @location(0) at: vec3<f32>, @location(1) by: vec3<f32>, @location(2) color: vec4<f32>,
        ) -> Out { return Out(vec4<f32>(at + by, 1.0), at.xy); }
        @fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
            return textureSample(one, smooth_, in.uv) * textureSample(two, smooth_, in.uv);
        }
    ";
    let mut test = Test::new();
    let gray = Image::from_premul_bgra8(2, 2, vec![0xff80_8080; 4].into()).expect("gray");
    let mut one = draw(&square(1.0), 0);
    one.shader = shader(TEXTURED);
    one.images[0] = Some(gray);
    let op = SpaceOp::new(
        Arc::new(space((8, 8), &RED, vec![one])),
        Rect::new(0.0, 0.0, 8.0, 8.0),
    );
    let pixels = test.full(&on_white((8, 8), [Op::Space(op)]));
    // 0x80 is 0.2159 of full light, which this shader writes without encoding it again.
    assert!(pixels.iter().all(|&p| p == 0xff37_3737), "{:x}", pixels[0]);
}

/// A depth map drawn from the same side, read back at binding 4.
#[test]
fn a_depth_map_holds_the_nearest_depth() {
    const READS: &str = "
        @group(0) @binding(0) var<uniform> shift: vec4<f32>;
        @group(0) @binding(4) var map: texture_depth_2d;
        struct Out { @builtin(position) at: vec4<f32>, @location(0) color: vec4<f32> }
        @vertex fn vs_main(
            @location(0) at: vec3<f32>, @location(1) by: vec3<f32>, @location(2) color: vec4<f32>,
        ) -> Out { return Out(vec4<f32>(at + by, 1.0), color); }
        @vertex fn vs_depth(
            @location(0) at: vec3<f32>, @location(1) by: vec3<f32>,
        ) -> @builtin(position) vec4<f32> { return vec4<f32>(at + by + shift.xyz, 1.0); }
        @fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
            let depth = textureLoad(map, vec2<i32>(in.at.xy), 0);
            return vec4<f32>(depth, shift.y, 0.0, 1.0);
        }
    ";
    let mut test = Test::new();
    let mut behind = draw(&square(1.0), 0);
    behind.shader = shader(READS);
    let mut small = behind.clone();
    small.mesh = square(0.5);
    let mut picture = space((16, 16), &RED, vec![behind]);
    picture.globals = Arc::from([0.0, 1.0, 0.0, 0.0]);
    picture.depth = Some(SpaceDepth {
        size: 16,
        globals: Arc::from([0.0, 0.0, -0.25, 0.0]),
        draws: vec![small],
    });
    let op = SpaceOp::new(Arc::new(picture), Rect::new(0.0, 0.0, 16.0, 16.0));
    let pixels = test.full(&on_white((16, 16), [Op::Space(op)]));
    assert_eq!(
        at(&pixels, 16, 8, 8),
        0xff40_ff00,
        "depth 0.25 in the middle"
    );
    assert_eq!(at(&pixels, 16, 1, 8), 0xffff_ff00, "nothing at the edge");
}

#[test]
fn only_a_changed_picture_is_drawn_again_and_only_changed_numbers_are_sent() {
    let mut test = Test::new();
    let mesh = square(0.01);
    let mut numbers: Vec<f32> = (0..500).flat_map(|_| RED).collect();
    let mut all = draw(&mesh, 0);
    all.count = 500;
    let mut picture = space((64, 64), &numbers, vec![all]);
    let scene = |picture: &Space, top: Color| {
        let op = SpaceOp::new(Arc::new(picture.clone()), Rect::new(0.0, 0.0, 64.0, 64.0));
        let top = RectOp::new(Rect::new(30.0, 30.0, 8.0, 8.0), top);
        on_white((64, 64), [Op::Space(op), Op::Rect(top)])
    };
    let mut tracker = DamageTracker::new();
    let first = scene(&picture, Color::BLACK);
    let damage = tracker.update(&first);
    test.draw(&first, damage);
    let stats = test.gpu.stats();
    assert!(stats.uploaded_bytes > 14_000, "{stats:?}");

    let hovered = scene(&picture, Color::WHITE);
    let damage = tracker.update(&hovered);
    test.draw(&hovered, damage);
    let stats = test.gpu.stats();
    assert_eq!(stats.passes, 1, "something on top reuses the picture");
    assert!(stats.painted_pixels <= 100, "{stats:?}");

    // Number 300 moves into the corner.
    numbers[300 * 7] = -0.9;
    picture.instances = numbers.as_slice().into();
    picture.revision = 2;
    let moved = scene(&picture, Color::WHITE);
    let damage = tracker.update(&moved);
    let partial = test.draw(&moved, damage);
    let stats = test.gpu.stats();
    assert_eq!(stats.passes, 2);
    assert!(stats.uploaded_bytes < 2_000, "{stats:?}");
    assert_eq!(partial, Test::new().full(&moved));
}

#[test]
fn a_picture_that_is_gone_frees_its_memory() {
    let mut test = Test::new();
    let op = SpaceOp::new(Arc::new(red((200, 100))), Rect::new(0.0, 0.0, 200.0, 100.0));
    let shown = on_white((200, 100), [Op::Space(op)]);
    let empty = on_white((200, 100), []);
    let mut finished = 0;
    for _ in 0..3 {
        test.full(&shown);
        finished = test.gpu.memory().space_bytes;
        assert!(finished > 200 * 100 * 4, "{finished}");
        test.full(&empty);
        let left = test.gpu.memory().space_bytes;
        assert_eq!(left, 256 * 128 * 32, "only the shared targets stay");
    }
    for _ in 0..40 {
        test.full(&empty);
    }
    assert_eq!(test.gpu.memory().space_bytes, 0);

    let before = test.full(&shown);
    assert_eq!(test.gpu.memory().space_bytes, finished);
    test.gpu.trim();
    assert_eq!(test.gpu.memory().space_bytes, 0);
    assert_eq!(test.full(&shown), before, "comes back after a trim");
    // What a lost device leaves behind is the scene, which a new one draws.
    assert_eq!(Test::new().full(&shown), before);
    let canvas = std::mem::take(&mut test.canvas);
    test.gpu.release(canvas);
    assert_eq!(test.gpu.memory().space_bytes, 256 * 128 * 32);
}

#[test]
fn pictures_of_several_sizes_and_a_resized_one_in_one_frame() {
    let mut test = Test::new();
    let mut growing = red((40, 40));
    let small = Arc::new(red((20, 20)));
    for side in [40_u32, 63, 90, 200, 50] {
        growing.size = (side, side);
        growing.revision += 1;
        let side = side as f32;
        let ops = [
            SpaceOp::new(Arc::new(growing.clone()), Rect::new(0.0, 0.0, side, side)),
            SpaceOp::new(Arc::clone(&small), Rect::new(200.0, 0.0, 20.0, 20.0)),
        ];
        // The window changes its size along with it.
        let scene = on_white((220 + side as u32, 200), ops.map(Op::Space));
        let pixels = test.full(&scene);
        assert_eq!(pixels, Test::new().full(&scene), "{side}");
        let middle = (side / 2.0) as u32;
        assert_eq!(at(&pixels, 220 + side as u32, middle, middle), R);
        assert_eq!(at(&pixels, 220 + side as u32, 210, 10), R);
    }
}

/// The same picture twice in one frame with different content, the first as it was before.
#[test]
fn an_older_content_shown_beside_a_newer_one_keeps_its_own() {
    let mut test = Test::new();
    let old = Arc::new(space((8, 8), &RED, vec![draw(&square(1.0), 0)]));
    let mut new = Space::clone(&old);
    new.revision = 2;
    new.instances = Arc::from([0.0, 0.0, 0.5, 0.0, 0.0, 1.0, 1.0]);
    let place = |space: &Arc<Space>, x| {
        Op::Space(SpaceOp::new(Arc::clone(space), Rect::new(x, 0.0, 8.0, 8.0)))
    };
    test.full(&on_white((16, 8), [place(&old, 0.0)]));
    let pixels = test.full(&on_white(
        (16, 8),
        [place(&old, 0.0), place(&Arc::new(new), 8.0)],
    ));
    assert_eq!(
        (at(&pixels, 16, 4, 4), at(&pixels, 16, 12, 4)),
        (R, 0xff00_00ff)
    );
}

#[test]
fn what_cannot_be_drawn_is_a_gray_box_with_a_reason() {
    let mut test = Test::new();
    let broken = |change: &dyn Fn(&mut Space)| {
        let mut picture = red((32, 32));
        change(&mut picture);
        let op = SpaceOp::new(Arc::new(picture), Rect::new(0.0, 0.0, 32.0, 32.0));
        on_white((32, 32), [Op::Space(op)])
    };
    type Change<'a> = &'a dyn Fn(&mut Space);
    let cases: [(Change, &str); 6] = [
        (&|p| p.draws[0].shader = shader("fn vs_main("), "expected"),
        (&|p| p.draws[0].shader = shader("@vertex fn other() {}"), ""),
        (&|p| p.draws[0].first = 1, "outside"),
        (&|p| p.draws[0].count = 2, "outside"),
        (&|p| p.size = (1 << 20, 4), "pixels"),
        (&|p| p.globals = vec![0.0; 1 << 20].into(), "buffer"),
    ];
    for (change, reason) in cases {
        let pixels = test.draw(&broken(change), Damage::Full);
        let error = test.gpu.space_error().expect("a reason").to_owned();
        assert!(error.contains(reason), "{error}");
        // 35% of gray over white.
        assert!(
            pixels
                .iter()
                .all(|p| (0xffd2_d2d2..=0xffd3_d3d3).contains(p)),
            "{:x}",
            pixels[0]
        );
    }
    let fine = on_white(
        (32, 32),
        [Op::Space(SpaceOp::new(
            Arc::new(red((32, 32))),
            Rect::new(0.0, 0.0, 32.0, 32.0),
        ))],
    );
    assert_eq!(
        at(&test.full(&fine), 32, 16, 16),
        R,
        "the device still works"
    );
    // The processor draws the same box.
    let cpu = common::cpu_pixels(&fine);
    assert!(
        (0xffd2_d2d2..=0xffd3_d3d3).contains(&cpu[0]),
        "{:x}",
        cpu[0]
    );
}
