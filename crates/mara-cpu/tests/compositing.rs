//! Modes that go by what is covered: adding light, cutting, swapping, erasing, masking.

use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Color, IntRect, Rect};

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

const MODES: [BlendMode; 7] = [
    BlendMode::PlusLighter,
    BlendMode::In,
    BlendMode::Out,
    BlendMode::Atop,
    BlendMode::Xor,
    BlendMode::Erase,
    BlendMode::Keep,
];

fn draw(s: &mut Scene, shape: impl Into<Shape>, color: Color) {
    s.push(Op::Rect(RectOp::new(shape, color)));
}

fn render(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut pixels = vec![0; (w * h) as usize];
    let mut target = Target::new(&mut pixels, w, h);
    CpuRenderer::new().render(scene, &Damage::Full, &mut NoGlyphs, &mut target);
    pixels
}

const GREEN: Color = Color::rgb8(0, 128, 0);
const RED: Color = Color::rgb8(255, 0, 0);

/// A green bar from 0 to 20 and over it a red one from 10 to 30, half as opaque, in a group
/// of 40 pixels. `mode` puts the red one on it.
fn bars(mode: BlendMode) -> Scene {
    let mut s = Scene::new((40, 4), Color::TRANSPARENT);
    let all = Rect::new(0.0, 0.0, 40.0, 4.0);
    let mut group = Layer::new(all);
    group.isolated = true;
    s.push_layer(group);
    draw(&mut s, Rect::new(0.0, 0.0, 20.0, 4.0), GREEN);
    let mut layer = Layer::new(all);
    layer.blend = mode;
    s.push_layer(layer);
    let red = Rect::new(10.0, 0.0, 20.0, 4.0);
    draw(&mut s, red, RED.with_alpha(0.5));
    s.pop_layer().pop_layer();
    s
}

#[test]
fn every_mode_keeps_the_parts_it_is_named_for() {
    // Only green, both, only red, neither.
    let expected = [
        [0xff008000, 0xff808000, 0x80800000, 0],
        [0, 0x80800000, 0, 0],
        [0, 0, 0x80800000, 0],
        [0xff008000, 0xff804000, 0, 0],
        [0xff008000, 0x7f004000, 0x80800000, 0],
        [0xff008000, 0x7f004000, 0, 0],
        [0, 0x80004000, 0, 0],
    ];
    for (mode, expected) in MODES.into_iter().zip(expected) {
        let pixels = render(&bars(mode));
        let got = [5, 15, 25, 35].map(|x| pixels[40 + x]);
        for (got, expected) in got.into_iter().zip(expected) {
            let pairs = got
                .to_le_bytes()
                .into_iter()
                .zip(u32::to_le_bytes(expected));
            let near = pairs.fold(0, |most, (a, b)| most.max(a.abs_diff(b)));
            assert!(near <= 1, "{mode:?}: {got:08x} instead of {expected:08x}");
        }
    }
}

#[test]
fn an_unseen_layer_still_clears_and_a_clip_around_it_limits_that() {
    let mut s = Scene::new((40, 4), Color::TRANSPARENT);
    let all = Rect::new(0.0, 0.0, 40.0, 4.0);
    let mut group = Layer::new(all);
    group.isolated = true;
    s.push_layer(group);
    draw(&mut s, all, GREEN);
    // Half of the pixels from 20 to 21 are inside.
    s.push_layer(Layer::new(Rect::new(20.5, 0.0, 10.0, 4.0)));
    let mut layer = Layer::new(all);
    layer.blend = BlendMode::Keep;
    layer.opacity = 0.0;
    s.push_layer(layer).pop_layer().pop_layer().pop_layer();
    let alpha = |x: usize, p: &[u32]| p[40 + x] >> 24;
    let pixels = render(&s);
    assert_eq!(
        [19, 20, 21, 29, 31].map(|x| alpha(x, &pixels)),
        [255, 127, 0, 0, 255]
    );
}

#[test]
fn erasing_inside_a_round_clip_of_a_group_leaves_no_rim_behind() {
    let mut s = Scene::new((60, 60), Color::TRANSPARENT);
    let all = Rect::new(0.0, 0.0, 60.0, 60.0);
    let mut group = Layer::new(all);
    group.isolated = true;
    s.push_layer(group);
    let mut round = Layer::new(all);
    round.clip = Some(Clip::Shape(Shape::rounded(all, 30.0)));
    s.push_layer(round);
    draw(&mut s, all, GREEN);
    draw(&mut s, all, RED);
    let mut eraser = Layer::new(all);
    eraser.blend = BlendMode::Erase;
    s.push_layer(eraser);
    draw(&mut s, all, Color::BLACK);
    s.pop_layer().pop_layer().pop_layer();
    // Also not where the clip covers half a pixel, which would show as a fine ring.
    let most = render(&s).iter().map(|p| p >> 24).max();
    assert!(most <= Some(1), "{most:?}");
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }

    fn rect(&mut self) -> Rect {
        let mut at = |n: u32| (self.next() % (n * 4)) as f32 * 0.25;
        Rect::new(at(90), at(60), 10.0 + at(60), 10.0 + at(40))
    }

    fn shape(&mut self) -> Shape {
        let rect = self.rect();
        Shape::rounded(rect, (self.next() % 20) as f32)
    }

    fn color(&mut self) -> Color {
        let alpha = 0.3 + (self.next() % 70) as f32 * 0.01;
        Color::hex(self.next() & 0xff_ffff).with_alpha(alpha)
    }
}

/// Two groups with layers of every mode, some cut, faded, filtered or masked.
fn random_scene(rng: &mut Rng, changed: bool) -> Scene {
    let mut s = Scene::new((160, 110), Color::hex(0x203040));
    for i in 0..2 {
        let shape = Shape::rounded(Rect::new(5.0, 5.0, 150.0, 100.0), 18.0);
        let mut group = Layer::new(shape.rect);
        group.isolated = true;
        group.opacity = 0.9;
        group.clip = (i == 1).then_some(Clip::Shape(shape));
        s.push_layer(group);
        for _ in 0..4 {
            let (shape, color) = (rng.shape(), rng.color());
            draw(&mut s, shape, color);
        }
        let first = rng.next() as usize;
        for k in 0..3 {
            let mode = MODES[(first + k) % MODES.len()];
            let mut layer = Layer::new(Rect::new(5.0, 5.0, 150.0, 100.0));
            layer.blend = mode;
            layer.opacity = 0.75;
            let clip = rng.shape();
            match rng.next() % 4 {
                0 => layer.clip = Some(Clip::Shape(clip)),
                1 => layer.filters = [Filter::Blur(2.5)].into(),
                2 => layer.mask = Some(Mask::new(rng.color(), MaskMode::Luminance)),
                _ => {}
            }
            s.push_layer(layer);
            let (shape, mut color) = (rng.shape(), rng.color());
            if changed && k == 1 {
                color = Color::WHITE;
            }
            draw(&mut s, shape, color);
            let (shape, color) = (rng.shape(), rng.color());
            draw(&mut s, shape, color);
            s.pop_layer();
        }
        s.pop_layer();
    }
    s
}

#[test]
fn partial_repaints_equal_full_ones_with_every_mode() {
    let mut touched = 0;
    for seed in 1..60_u64 {
        let seed = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let before = random_scene(&mut Rng(seed), false);
        let after = random_scene(&mut Rng(seed), true);
        let mut tracker = DamageTracker::new();
        tracker.update(&before);
        let damage = tracker.update(&after);
        let mut pixels = render(&before);
        let (w, h) = after.size;
        let mut target = Target::new(&mut pixels, w, h);
        CpuRenderer::new().render(&after, &damage, &mut NoGlyphs, &mut target);
        let full = render(&after);
        assert!(pixels == full, "seed {seed}: {damage:?}");
        touched += usize::from(damage.rects(after.size).len() > 0);
        // Any other cut of the work comes to the same pixels.
        let mut pixels = vec![0; full.len()];
        let tiles: Vec<_> = (0..12)
            .map(|i| IntRect::new(i % 4 * 40, i / 4 * 37, 40, 37))
            .collect();
        let mut target = Target::new(&mut pixels, w, h);
        CpuRenderer::new().render_rects(&after, &tiles, &mut NoGlyphs, &mut target);
        assert!(pixels == full, "seed {seed} in tiles");
    }
    assert!(touched > 40, "{touched}");
}
