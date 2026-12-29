//! What the shared scenes do not reach: partial redraws, caches that overflow
//! in the middle of a frame, resources rebuilt after `trim` or a resize, and
//! application shaders that do not compile.

mod common;

use std::error::Error;
use std::sync::Arc;

use common::*;
use mara_gpu::{Canvas, Gpu};
use mara_scene::*;
use mara_types::{Affine, Color, Insets, IntRect, Point, Rect};

type Outcome = Result<(), Box<dyn Error>>;

/// Fails unless the two tiers agree.
fn assert_tiers_match(gpu: &mut Gpu, name: &str, scene: &Scene) -> Outcome {
    assert_tiers_within(gpu, name, scene, 2, 0)
}

/// As [`assert_tiers_match`], but lets `few` pixels differ by up to `max`.
fn assert_tiers_within(gpu: &mut Gpu, name: &str, scene: &Scene, max: u8, few: usize) -> Outcome {
    let expected = cpu_pixels(scene);
    let actual = gpu_pixels(gpu, scene)?;
    let d = compare(&expected, &actual);
    if d.max > max || d.visible > few {
        let out = output_directory();
        save(&out.join(format!("{name}-cpu.png")), scene.size, &expected)?;
        save(&out.join(format!("{name}-gpu.png")), scene.size, &actual)?;
        let diff = difference_image(&expected, &actual);
        save(&out.join(format!("{name}-diff.png")), scene.size, &diff)?;
        panic!(
            "{name}: max {} over {} pixels, pictures in {}",
            d.max,
            d.visible,
            out.display()
        );
    }
    Ok(())
}

fn noise(id: u64, width: u32, height: u32) -> Image {
    let pixels: Vec<u32> = (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            let checker = if (x / 3 + y / 5) % 2 == 0 { 230 } else { 30 };
            0xff00_0000 | (checker << 16) | ((x * 255 / width) << 8) | (y * 255 / height)
        })
        .collect();
    Image::new(ImageId(id), (width, height), 0, pixels)
}

fn image_at(image: &Image, x: f32, y: f32, w: f32, h: f32) -> Op {
    Op::Image(ImageOp::new(image.clone(), Rect::new(x, y, w, h)))
}

fn rect(shape: impl Into<Shape>, brush: impl Into<Brush>) -> Op {
    Op::Rect(RectOp::new(shape, brush))
}

fn circle(center: Point, radius: f32) -> Arc<Path> {
    let (x, y, r) = (center.x, center.y, radius);
    let k = radius * 0.552_284_8;
    let mut path = Path::new();
    path.move_to(Point::new(x + r, y))
        .cubic_to(
            Point::new(x + r, y + k),
            Point::new(x + k, y + r),
            Point::new(x, y + r),
        )
        .cubic_to(
            Point::new(x - k, y + r),
            Point::new(x - r, y + k),
            Point::new(x - r, y),
        )
        .cubic_to(
            Point::new(x - r, y - k),
            Point::new(x - k, y - r),
            Point::new(x, y - r),
        )
        .cubic_to(
            Point::new(x + k, y - r),
            Point::new(x + r, y - k),
            Point::new(x + r, y),
        )
        .close();
    Arc::new(path)
}

fn path_clip(bounds: Rect, path: Arc<Path>) -> Layer {
    let mut layer = Layer::new(bounds);
    layer.clip = Some(Clip::Path(path, FillRule::NonZero));
    layer
}

/// The same picture at full size needs no mips and shrunk it does; the second
/// use must not pull the texture away from the first, which is still queued.
#[test]
fn one_image_at_full_and_reduced_size_in_one_frame() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let image = noise(1, 200, 150);
    for (name, order) in [("large-first", false), ("small-first", true)] {
        let mut ops = vec![
            image_at(&image, 0.0, 0.0, 200.0, 150.0),
            image_at(&image, 210.0, 0.0, 40.0, 30.0),
        ];
        if order {
            ops.reverse();
        }
        let mut scene = Scene::new((260, 160), Color::BLACK);
        for op in ops {
            scene.push(op);
        }
        assert_tiers_match(&mut gpu, name, &scene)?;
        gpu.trim();
    }
    Ok(())
}

/// A path clip too large for the initial atlas forces it to grow while an
/// outer path clip already lives in it.
#[test]
fn path_clips_survive_an_atlas_that_grows_between_them() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let (w, h) = (1400.0, 900.0);
    let frame = Rect::new(0.0, 0.0, w, h);
    let mut scene = Scene::new((w as u32, h as u32), Color::hex(0x101418));
    let small = circle(Point::new(110.0, 110.0), 100.0);
    // Something ahead of the clip in the atlas, so that rebuilding it moves
    // the clip's mask.
    scene.push(Op::Path(PathOp::new(
        circle(Point::new(1300.0, 800.0), 90.0),
        PathPaint::Fill(FillRule::NonZero),
        Color::WHITE,
    )));
    // Both clips span the window, so the second one cannot fit the atlas.
    scene.push_layer(path_clip(frame, small));
    scene.push(rect(frame, Color::hex(0x3a6ea5)));
    scene.push_layer(path_clip(frame, circle(Point::new(180.0, 180.0), 170.0)));
    scene.push(rect(frame, Color::hex(0xe96999)));
    scene.pop_layer();
    scene.push(rect(
        Rect::new(0.0, 0.0, 120.0, 120.0),
        Color::hex(0x8fd5c4),
    ));
    scene.pop_layer();
    assert_tiers_match(&mut gpu, "clip-grow", &scene)
}

/// Far more distinct masks and glyphs than the atlases start with, all inside
/// a path clip that has to stay where it is.
#[test]
fn atlases_overflow_inside_a_clip_without_losing_it() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let frame = Rect::new(0.0, 0.0, 1000.0, 700.0);
    let mut scene = Scene::new((1000, 700), Color::hex(0x101418));
    scene.push(Op::Path(PathOp::new(
        circle(Point::new(80.0, 80.0), 70.0),
        PathPaint::Fill(FillRule::NonZero),
        Color::WHITE,
    )));
    scene.push_layer(path_clip(frame, circle(Point::new(500.0, 350.0), 340.0)));
    for i in 0..260_u32 {
        let center = Point::new(40.0 + (i % 20) as f32 * 48.0, 40.0 + (i / 20) as f32 * 50.0);
        scene.push(Op::Path(PathOp::new(
            circle(center, 30.0 + (i % 13) as f32),
            PathPaint::Fill(FillRule::NonZero),
            Color::hex(0x6c8cff).with_alpha(0.5),
        )));
    }
    for i in 0..140_u32 {
        let glyphs: Vec<Glyph> = "MARAGPU◆"
            .chars()
            .enumerate()
            .map(|(k, c)| {
                Glyph::new(
                    c as u32,
                    20.0 + k as f32 * 40.0 + (i % 6) as f32 * 140.0,
                    60.0 + (i % 11) as f32 * 60.0,
                )
            })
            .collect();
        scene.push(Op::Glyphs(GlyphRun::new(
            FontId(1),
            12.0 + i as f32 * 0.5,
            Color::WHITE,
            glyphs,
        )));
    }
    scene.pop_layer();
    assert_tiers_match(&mut gpu, "atlas-overflow", &scene)
}

/// A path too large for the atlas inside a path clip: each needs its own mask
/// texture in the same draw.
#[test]
fn a_large_path_inside_a_path_clip_reads_both_masks() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let frame = Rect::new(0.0, 0.0, 800.0, 600.0);
    let mut scene = Scene::new((800, 600), Color::hex(0x101418));
    scene.push_layer(path_clip(frame, circle(Point::new(400.0, 300.0), 280.0)));
    scene.push(Op::Path(PathOp::new(
        circle(Point::new(330.0, 270.0), 260.0),
        PathPaint::Fill(FillRule::NonZero),
        Color::hex(0x8fd5c4),
    )));
    scene.pop_layer();
    assert_tiers_match(&mut gpu, "large-path-clipped", &scene)
}

/// Fills, borders, clips and layers that share an outline cover each edge
/// pixel once on both tiers, so nothing shows a fringe on either.
#[test]
fn shared_outlines_are_covered_once() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let mut scene = Scene::new((640, 420), Color::hex(0x101418));
    let box_at = |x: f32, y: f32| Shape::rounded(Rect::new(x, y, 130.0, 90.0), 22.0);
    let white = Color::WHITE;
    let rim = Color::hex(0x3a6ea5);
    let border = |shape, width: f32, color: Color| Op::Border(BorderOp::new(shape, width, color));
    // Fill and border, straight and at a fraction of a pixel.
    for (x, y) in [(10.0, 10.0), (160.3, 10.6)] {
        scene.push(rect(box_at(x, y), white));
        scene.push(border(box_at(x, y), 3.0, rim));
    }
    // The fill halfway under an opaque rim.
    let outer = box_at(310.0, 10.0);
    let inner = Shape::rounded(outer.rect.inset(Insets::from(2.0)), 20.0);
    scene.push(rect(inner, white));
    scene.push(border(outer, 4.0, rim));
    // An image with a rim, and a translucent rim over a gradient fill.
    let shape = box_at(460.0, 10.0);
    scene.push(Op::Image(ImageOp::new(noise(9, 130, 90), shape)));
    scene.push(border(shape, 2.0, white.with_alpha(0.6)));
    let gradient = Brush::Linear(Arc::new(LinearGradient::new(
        Point::new(10.0, 120.0),
        Point::new(140.0, 210.0),
        [
            GradientStop::new(0.0, Color::hex(0xe96999)),
            GradientStop::new(1.0, Color::hex(0x6c8cff)),
        ],
    )));
    scene.push(rect(box_at(10.0, 120.0), gradient));
    scene.push(border(box_at(10.0, 120.0), 1.0, white.with_alpha(0.5)));
    // A clip and a group opacity with the outline of what they hold.
    for (x, opacity) in [(160.0, 1.0), (310.0, 0.6)] {
        let shape = box_at(x, 120.0);
        let mut layer = Layer::new(shape.rect);
        layer.clip = Some(Clip::Shape(shape));
        layer.opacity = opacity;
        scene.push_layer(layer);
        scene.push(rect(shape, white));
        scene.pop_layer();
    }
    // Nested clips with one outline, and a path clipped by itself.
    let shape = box_at(460.0, 120.0);
    for _ in 0..2 {
        let mut layer = Layer::new(shape.rect);
        layer.clip = Some(Clip::Shape(shape));
        scene.push_layer(layer);
    }
    scene.push(rect(shape.rect, white));
    scene.pop_layer().pop_layer();
    let path = circle(Point::new(70.0, 290.0), 55.0);
    scene.push_layer(path_clip(
        Rect::new(10.0, 230.0, 130.0, 120.0),
        path.clone(),
    ));
    scene.push(Op::Path(PathOp::new(
        path,
        PathPaint::Fill(FillRule::NonZero),
        white,
    )));
    scene.pop_layer();
    // Hard shadows, outer and inset.
    for (x, inset) in [(160.0, false), (310.0, true)] {
        let shape = box_at(x + 0.4, 240.3);
        let mut shadow = ShadowOp::new(shape, Color::hex(0xf2b880), Point::new(3.0, 5.0), 0.0);
        shadow.inset = inset;
        if inset {
            scene.push(rect(shape, white));
        }
        scene.push(Op::Shadow(shadow));
        if !inset {
            scene.push(rect(shape, white.with_alpha(0.4)));
        }
    }
    // Where a hard shadow's outline crosses its caster's inside one pixel, the
    // CPU tier intersects the two exactly and the shader takes the smaller.
    assert_tiers_within(&mut gpu, "shared-outlines", &scene, 6, 4)
}

/// Dashes and dots on a border too large for one pattern mask, clipped.
#[test]
fn large_patterned_borders_match() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let frame = Rect::new(0.0, 0.0, 900.0, 640.0);
    let mut scene = Scene::new((900, 640), Color::hex(0x101418));
    scene.push_layer(path_clip(frame, circle(Point::new(450.0, 320.0), 420.0)));
    for (i, style) in [BorderStyle::Dashed, BorderStyle::Dotted]
        .into_iter()
        .enumerate()
    {
        let inset = 10.0 + i as f32 * 30.0;
        let shape = Shape::rounded(frame.inset(Insets::from(inset)), 80.0);
        let mut op = BorderOp::new(shape, 7.0, Color::hex(0x8fd5c4));
        op.style = style;
        op.brushes[1] = Color::hex(0xf2b880).into();
        scene.push(Op::Border(op));
    }
    scene.pop_layer();
    assert_tiers_match(&mut gpu, "large-patterns", &scene)
}

/// More brush records than one row of the record texture, so that it has to
/// grow after earlier frames made a small one.
#[test]
fn thousands_of_gradients_grow_the_record_texture() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let mut first = Scene::new((600, 400), Color::BLACK);
    first.push(rect(Rect::new(0.0, 0.0, 9.0, 9.0), Color::WHITE));
    assert_tiers_match(&mut gpu, "records-small", &first)?;
    let mut scene = Scene::new((600, 400), Color::BLACK);
    for i in 0..3000_u32 {
        let r = Rect::new((i % 60) as f32 * 10.0, (i / 60) as f32 * 8.0, 9.0, 7.0);
        let brush = Brush::Linear(Arc::new(LinearGradient::new(
            r.origin(),
            Point::new(r.right(), r.y),
            [
                GradientStop::new(0.0, Color::hex(i * 1237)),
                GradientStop::new(1.0, Color::hex(i * 911)),
            ],
        )));
        scene.push(rect(r, brush));
    }
    assert_tiers_match(&mut gpu, "records-large", &scene)
}

struct Rng(u64);

impl Rng {
    fn range(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 32) as u32) % n
    }

    fn color(&mut self) -> Color {
        Color::hex(self.range(0x0100_0000)).with_alpha(0.25 + self.range(76) as f32 * 0.01)
    }
}

/// One movable thing of the random scenes.
#[derive(Clone, Copy)]
struct Item {
    kind: u32,
    at: Point,
    size: (f32, f32),
    color: Color,
}

fn item(rng: &mut Rng) -> Item {
    Item {
        kind: rng.range(9),
        at: Point::new(rng.range(1000) as f32 * 0.25, rng.range(700) as f32 * 0.25),
        size: (16.0 + rng.range(70) as f32, 14.0 + rng.range(50) as f32),
        color: rng.color(),
    }
}

fn build(items: &[Item], image: &Image) -> Scene {
    let mut s = Scene::new((300, 220), Color::hex(0x151720));
    for item in items {
        let r = Rect::new(item.at.x, item.at.y, item.size.0, item.size.1);
        let shape = Shape::rounded(r, 9.0);
        match item.kind {
            0 => {
                s.push(rect(shape, item.color));
            }
            1 => {
                s.push(Op::Shadow(ShadowOp::new(
                    shape,
                    item.color,
                    Point::new(2.0, 3.5),
                    14.0,
                )));
            }
            2 => {
                s.push(image_at(image, r.x, r.y, r.width, r.height));
            }
            3 => {
                let glyphs = [Glyph::new('M' as u32, r.x, r.y + 14.0)];
                s.push(Op::Glyphs(GlyphRun::new(
                    FontId(1),
                    17.0,
                    item.color,
                    glyphs,
                )));
            }
            4 | 5 => {
                let mut layer = Layer::new(r);
                let mut backdrop = Backdrop::new(shape);
                backdrop.filters = Arc::from([Filter::Blur(2.0 + r.width * 0.12)]);
                if item.kind == 5 {
                    backdrop.glass = Some(Glass {
                        refraction: 7.0,
                        thickness: 9.0,
                        dispersion: 1.5,
                        rim_light: 0.4,
                        noise: 0.01,
                    });
                }
                layer.backdrop = Some(Arc::new(backdrop));
                s.push_layer(layer);
                s.push(rect(shape, item.color.with_alpha(0.15)));
                s.pop_layer();
            }
            6 => {
                let mut layer = Layer::new(r.outset(20.0));
                layer.opacity = 0.8;
                layer.blend = BlendMode::Screen;
                layer.filters = Arc::from([Filter::Blur(3.0)]);
                s.push_layer(layer);
                s.push(rect(shape, item.color));
                s.pop_layer();
            }
            7 => {
                let radius = r.width.min(r.height) * 0.5;
                s.push_layer(path_clip(r, circle(r.center(), radius)));
                s.push(rect(r, item.color));
                s.pop_layer();
            }
            _ => {
                let mut layer = Layer::new(r.outset(12.0));
                layer.filters = Arc::from([Filter::DropShadow {
                    offset: Point::new(-3.0, 4.0),
                    blur: 3.0,
                    color: Color::BLACK.with_alpha(0.7),
                }]);
                s.push_layer(layer);
                let mut op = RectOp::new(shape, item.color);
                op.transform = Affine::translate(r.x, r.y)
                    * Affine::rotate(0.1)
                    * Affine::translate(-r.x, -r.y);
                s.push(Op::Rect(op));
                s.pop_layer();
            }
        }
    }
    s
}

/// The key test of ARCHITECTURE.md: drawing only the damage into the previous
/// frame gives the same pixels as drawing the whole frame.
#[test]
fn damage_redraws_equal_full_redraws() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let image = noise(2, 48, 32);
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut partial_steps = 0;
    for seed in 0..12 {
        let mut items: Vec<Item> = (0..14).map(|_| item(&mut rng)).collect();
        let mut tracker = DamageTracker::new();
        let mut kept = Canvas::default();
        let first = build(&items, &image);
        tracker.update(&first);
        gpu.render(&mut kept, &first, &Damage::Full, &mut DemoFont)?;
        for step in 0..6 {
            match rng.range(4) {
                0 => {
                    let i = rng.range(items.len() as u32) as usize;
                    items[i].at.x += rng.range(17) as f32 - 8.0;
                    items[i].at.y += rng.range(17) as f32 - 8.0;
                }
                1 => {
                    let i = rng.range(items.len() as u32) as usize;
                    items[i].color = rng.color();
                }
                2 if items.len() > 4 => {
                    items.remove(rng.range(items.len() as u32) as usize);
                }
                _ => {
                    let i = rng.range(items.len() as u32) as usize;
                    items.insert(i, item(&mut rng));
                }
            }
            let scene = build(&items, &image);
            let damage = tracker.update(&scene);
            partial_steps += usize::from(matches!(damage, Damage::Rects(_)));
            gpu.render(&mut kept, &scene, &damage, &mut DemoFont)?;
            let partial = gpu.read(&kept)?;
            let full = gpu_pixels(&mut gpu, &scene)?;
            let wrong = partial.iter().zip(&full).position(|(a, b)| a != b);
            if let Some(i) = wrong {
                let out = output_directory();
                save(&out.join("damage-partial.png"), scene.size, &partial)?;
                save(&out.join("damage-full.png"), scene.size, &full)?;
                panic!(
                    "seed {seed} step {step} ({}, {}): partial {:08x} full {:08x}, {damage:?}",
                    i % 300,
                    i / 300,
                    partial[i],
                    full[i]
                );
            }
        }
        gpu.release(kept);
    }
    assert!(
        partial_steps > 40,
        "only {partial_steps} steps redrew a part"
    );
    Ok(())
}

/// Damage that does not come from the tracker: arbitrary rects, repeated and
/// overlapping, over a scene with a backdrop blur.
#[test]
fn any_rects_of_an_unchanged_scene_leave_it_unchanged() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let image = noise(3, 48, 32);
    let mut rng = Rng(0x0bad_cafe_0000_0007);
    let items: Vec<Item> = (0..30).map(|_| item(&mut rng)).collect();
    let scene = build(&items, &image);
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
    let full = gpu.read(&canvas)?;
    for _ in 0..24 {
        let rects: Vec<IntRect> = (0..=rng.range(7))
            .map(|_| {
                IntRect::new(
                    rng.range(300) as i32 - 10,
                    rng.range(220) as i32 - 10,
                    1 + rng.range(90) as i32,
                    1 + rng.range(60) as i32,
                )
            })
            .collect();
        let damage = Damage::from_rects(rects.iter().copied());
        gpu.render(&mut canvas, &scene, &damage, &mut DemoFont)?;
        assert!(gpu.read(&canvas)? == full, "changed by {rects:?}");
    }
    Ok(())
}

#[test]
fn trim_and_resize_rebuild_everything() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let image = noise(4, 48, 32);
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let items: Vec<Item> = (0..25).map(|_| item(&mut rng)).collect();
    let scene = build(&items, &image);
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
    let before = gpu.read(&canvas)?;
    let warm = gpu.memory();
    gpu.trim();
    let trimmed = gpu.memory();
    assert!(trimmed.total() < warm.total(), "{trimmed:?} {warm:?}");
    assert_eq!(
        (
            trimmed.pooled_bytes,
            trimmed.image_bytes,
            trimmed.lens_bytes
        ),
        (0, 0, 0)
    );
    // Nothing is damaged, but the canvas must still hold the picture.
    gpu.render(&mut canvas, &scene, &Damage::None, &mut DemoFont)?;
    assert!(gpu.read(&canvas)? == before);
    gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
    assert!(gpu.read(&canvas)? == before);
    // A new size is drawn completely even when the damage says nothing.
    let mut larger = Scene::new((420, 260), Color::hex(0x20242c));
    for op in scene.ops() {
        larger.push(op.clone());
    }
    gpu.render(&mut canvas, &larger, &Damage::None, &mut DemoFont)?;
    assert_eq!(canvas.size(), Some((420, 260)));
    assert!(gpu.read(&canvas)? == gpu_pixels(&mut gpu, &larger)?);
    Ok(())
}

/// The atlas gives its memory back, and pooled targets go away once unused.
#[test]
fn memory_returns_after_a_large_frame() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let small = {
        let mut s = Scene::new((200, 100), Color::BLACK);
        s.push(rect(Rect::new(5.0, 5.0, 40.0, 40.0), Color::WHITE));
        s
    };
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, &small, &Damage::Full, &mut DemoFont)?;
    gpu.trim();
    let idle = gpu.memory();
    let frame = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let mut big = Scene::new((1200, 800), Color::BLACK);
    big.push_layer(path_clip(frame, circle(Point::new(600.0, 400.0), 390.0)));
    let mut layer = Layer::new(frame);
    layer.filters = Arc::from([Filter::Blur(20.0)]);
    big.push_layer(layer);
    big.push(rect(Rect::new(100.0, 100.0, 900.0, 500.0), Color::WHITE));
    big.pop_layer().pop_layer();
    gpu.render(&mut canvas, &big, &Damage::Full, &mut DemoFont)?;
    gpu.render(&mut canvas, &small, &Damage::Full, &mut DemoFont)?;
    gpu.trim();
    let after = gpu.memory();
    assert_eq!(after.pooled_bytes, 0);
    assert!(
        after.total() <= idle.total() + 64 * 1024,
        "{after:?} {idle:?}"
    );
    Ok(())
}

#[test]
fn a_broken_shader_is_reported_with_its_line_and_the_rest_draws() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    let area = Rect::new(10.0, 10.0, 60.0, 40.0);
    let mut scene = Scene::new((120, 80), Color::BLACK);
    let broken = "fn effect(in: MaraInput) -> vec4<f32> {\n    return vec4<f32>(missing, 0.0, 0.0, 1.0);\n}\n";
    let effect = ShaderEffect::new(broken, Vec::new());
    scene.push(Op::Shader(ShaderOp::new(area, effect)));
    scene.push(rect(Rect::new(80.0, 10.0, 30.0, 30.0), Color::WHITE));
    let pixels = gpu_pixels(&mut gpu, &scene)?;
    assert_eq!(pixels[25 * 120 + 40], 0xff00_0000);
    assert_eq!(pixels[25 * 120 + 95], 0xffff_ffff);
    let errors = gpu.take_shader_errors();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].message.contains("missing") && errors[0].message.contains(":2:"),
        "{}",
        errors[0].message
    );
    // Reported once, and the next frame still works.
    gpu_pixels(&mut gpu, &scene)?;
    assert!(gpu.take_shader_errors().is_empty());

    let working = "@group(0) @binding(1) var<uniform> tint: vec4<f32>;\n\
                   fn effect(in: MaraInput) -> vec4<f32> {\n    return tint;\n}\n";
    let uniforms: Vec<u8> = [0.0_f32, 1.0, 0.0, 1.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let mut scene = Scene::new((120, 80), Color::BLACK);
    scene.push(Op::Shader(ShaderOp::new(
        area,
        ShaderEffect::new(working, uniforms),
    )));
    let pixels = gpu_pixels(&mut gpu, &scene)?;
    assert!(gpu.take_shader_errors().is_empty());
    assert_eq!(pixels[25 * 120 + 40], 0xff00_ff00);
    Ok(())
}

fn focus_ring_scene(scale: f32, bg: Color, inner: Color, outer: Color, radius: f32) -> Scene {
    let w = (72.0 * scale).ceil() as u32;
    let h = (72.0 * scale).ceil() as u32;
    let shape = Shape::rounded(
        Rect::new(14.0 * scale, 14.0 * scale, 44.0 * scale, 44.0 * scale),
        radius * scale,
    );
    let mut scene = Scene::new((w, h), bg);
    let mut outer_op = ShadowOp::new(shape, outer, Point::ZERO, 0.0);
    outer_op.spread = 3.0 * scale;
    let mut inner_op = ShadowOp::new(shape, inner, Point::ZERO, 0.0);
    inner_op.spread = 1.0 * scale;
    scene.push(Op::Shadow(outer_op));
    scene.push(Op::Shadow(inner_op));
    scene
}

#[test]
fn two_tone_focus_ring_matches_on_both_tiers() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    for (name, bg, inner, outer) in [
        (
            "light",
            Color::hex(0xebdfcf),
            Color::WHITE,
            Color::hex(0x1e3a8a),
        ),
        (
            "dark",
            Color::hex(0x4a3f32),
            Color::BLACK,
            Color::hex(0xadc6ff),
        ),
    ] {
        for scale in [1.0_f32, 1.25_f32, 1.5_f32, 2.0_f32] {
            for radius in [0.0_f32, 8.0_f32, 22.0_f32] {
                let scene = focus_ring_scene(scale, bg, inner, outer, radius);
                assert_tiers_within(
                    &mut gpu,
                    &format!("focus-ring-{name}-{scale}-r{radius}"),
                    &scene,
                    4,
                    0,
                )?;
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "writes 8x zoomed focus ring crops to .tmp-focus for visual inspection"]
fn save_focus_ring_crops() -> Outcome {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp-focus");
    std::fs::create_dir_all(&dir)?;
    let mut gpu = Gpu::headless(adapter())?;
    for (name, bg, inner, outer) in [
        (
            "light",
            Color::hex(0xebdfcf),
            Color::WHITE,
            Color::hex(0x1e3a8a),
        ),
        (
            "dark",
            Color::hex(0x4a3f32),
            Color::BLACK,
            Color::hex(0xadc6ff),
        ),
    ] {
        for scale in [1.0_f32, 1.25_f32, 1.5_f32, 2.0_f32] {
            let scene = focus_ring_scene(scale, bg, inner, outer, 22.0);
            let cpu = cpu_pixels(&scene);
            let gpu_px = gpu_pixels(&mut gpu, &scene)?;
            save(
                &dir.join(format!("cpu-{name}-{scale}.png")),
                scene.size,
                &cpu,
            )?;
            save(
                &dir.join(format!("gpu-{name}-{scale}.png")),
                scene.size,
                &gpu_px,
            )?;
        }
    }
    Ok(())
}
