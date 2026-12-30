//! Rim tiles drawn ahead in one pass: what a frame may cost in passes and
//! memory, and that neither damage nor subpixel text changes the picture.

use mara_cpu::{CpuRenderer, Target};
use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::*;
use mara_types::{Color, IntRect, Rect};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Glyphs with a different coverage in each subpixel.
struct Subpixels;
impl GlyphSource for Subpixels {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        let (width, height) = (7usize, 10usize);
        let lcd = key.mode == GlyphMode::Lcd;
        let channels = if lcd { 3 } else { 1 };
        let data = (0..width * height * channels)
            .map(|i| ((i * 37 + key.glyph as usize * 11) % 256) as u8)
            .collect();
        Some(GlyphBitmap {
            width: width as u32,
            height: height as u32,
            left: 0,
            top: 8,
            format: if lcd {
                GlyphFormat::Lcd
            } else {
                GlyphFormat::A8
            },
            data,
        })
    }
}

fn text(x: f32, y: f32) -> Op {
    let glyphs: Vec<Glyph> = (0..9)
        .map(|k| Glyph::new(65 + k, x + k as f32 * 8.0, y))
        .collect();
    Op::Glyphs(GlyphRun::new(
        FontId(1),
        12.0,
        Color::hex(0x0f172a),
        glyphs,
    ))
}

fn clip(rect: Rect, radius: f32) -> Layer {
    let mut layer = Layer::new(rect);
    layer.clip = Some(Clip::Shape(Shape::rounded(rect, radius)));
    layer
}

fn fill(rect: Rect, color: Color) -> Op {
    Op::Rect(RectOp::new(rect, color))
}

/// Twelve cards with a header, a border and text, some of it in the corners,
/// over backgrounds that do and do not cover their tile.
fn cards(scale: f32) -> Scene {
    let size = ((520.0 * scale) as u32, (340.0 * scale) as u32);
    let mut s = Scene::new(size, Color::hex(0xf4f5f7));
    for i in 0..12u32 {
        let (x, y) = (8.0 + (i % 4) as f32 * 126.0, 8.0 + (i / 4) as f32 * 108.0);
        let r = Rect::new(x * scale, y * scale, 112.0 * scale, 100.0 * scale);
        let radius = 12.0 * scale;
        s.push_layer(clip(r, radius));
        let back = match i % 3 {
            0 => fill(r, Color::WHITE),
            1 => {
                let mut op = RectOp::new(r, Color::hex(0xfde68a));
                op.shape = Shape::rounded(r, radius);
                Op::Rect(op)
            }
            _ => fill(r, Color::WHITE.with_alpha(0.5)),
        };
        s.push(back);
        let header = Rect::new(r.x, r.y, r.width, 40.0 * scale);
        s.push(fill(header, Color::hex(0x2563eb).with_alpha(0.8)));
        s.push(Op::Border(BorderOp::new(
            r.outset(-1.0),
            2.0,
            Color::hex(0x0f172a).with_alpha(0.7),
        )));
        let pad = if i % 2 == 0 { 1.0 } else { 16.0 };
        s.push(text(r.x + pad, r.y + 9.0 * scale + pad));
        s.push(text(r.x + pad, r.bottom() - 2.0));
        s.pop_layer();
    }
    s
}

fn cpu(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut pixels = vec![0; (w * h) as usize];
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        &mut Subpixels,
        &mut Target::new(&mut pixels, w, h),
    );
    pixels
}

fn worst(a: &[u32], b: &[u32]) -> u8 {
    a.iter()
        .zip(b)
        .flat_map(|(a, b)| {
            let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
            (0..4).map(move |c| a[c].abs_diff(b[c]))
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn large_and_fractional_clips_take_one_pass_more() -> TestResult {
    for (name, size, r, radius) in [
        (
            "card",
            (400, 260),
            Rect::new(16.25, 16.25, 300.0, 200.0),
            15.0,
        ),
        (
            "window",
            (1201, 801),
            Rect::new(0.5, 0.5, 1200.0, 800.0),
            17.5,
        ),
        (
            "screen",
            (1921, 1081),
            Rect::new(0.5, 0.5, 1920.0, 1080.0),
            17.5,
        ),
        (
            "sharp",
            (1201, 801),
            Rect::new(0.5, 0.5, 1200.0, 800.0),
            0.0,
        ),
    ] {
        let child = Color::hex(0xf59e0b);
        let mut scene = Scene::new(size, Color::WHITE);
        scene.push_layer(clip(r, radius));
        // Both reach past the clip, so only the clip cuts the edge.
        scene.push(fill(r.outset(10.0), Color::hex(0x0f172a)));
        scene.push(fill(r.outset(10.0), child));
        scene.pop_layer();

        let mut gpu = Gpu::headless(Adapter::Software)?;
        let mut canvas = Canvas::default();
        gpu.render(&mut canvas, &scene, &Damage::Full, &mut Subpixels)?;
        let (stats, memory) = (gpu.stats(), gpu.memory());
        assert_eq!(stats.passes, 2, "{name}");
        assert!(
            memory.pooled_bytes <= 1024 * 1024,
            "{name}: {} bytes",
            memory.pooled_bytes
        );
        // Every pixel is a mix of the canvas and the covering child.
        let blue = child.to_premul_bgra8().to_le_bytes();
        for px in gpu.read(&canvas)? {
            let px = px.to_le_bytes();
            let share = f32::from(255 - px[0]) / f32::from(255 - blue[0]);
            for c in 1..3 {
                let expected = 255.0 - share * f32::from(255 - blue[c]);
                let off = (f32::from(px[c]) - expected).abs();
                assert!(off <= 2.0, "{name}: parent shows through by {off}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_nested_clip_adds_one_pass_per_level() -> TestResult {
    let mut scene = Scene::new((300, 300), Color::WHITE);
    let window = Rect::new(10.0, 10.0, 280.0, 280.0);
    let card = Rect::new(10.0, 10.0, 120.0, 100.0);
    scene.push_layer(clip(window, 40.0));
    scene.push(fill(window, Color::hex(0x1f2937)));
    scene.push_layer(clip(card, 16.0));
    scene.push(fill(card, Color::WHITE));
    scene.push(fill(card, Color::hex(0xf59e0b).with_alpha(0.5)));
    scene.pop_layer();
    scene.pop_layer();

    let mut gpu = Gpu::headless(Adapter::Software)?;
    let mut canvas = Canvas::default();
    gpu.render(&mut canvas, &scene, &Damage::Full, &mut Subpixels)?;
    // The card's tiles, then the window's that hold them, then the frame.
    assert_eq!(gpu.stats().passes, 3);
    let off = worst(&gpu.read(&canvas)?, &cpu(&scene));
    assert!(off <= 2, "{off} levels from mara-cpu");
    Ok(())
}

#[test]
fn subpixel_text_and_partial_redraws_keep_the_picture() -> TestResult {
    let mut gpu = Gpu::headless(Adapter::Software)?;
    for scale in [1.0, 1.25] {
        let scene = cards(scale);
        let mut canvas = Canvas::default();
        gpu.render(&mut canvas, &scene, &Damage::Full, &mut Subpixels)?;
        let full = gpu.read(&canvas)?;
        let off = worst(&full, &cpu(&scene));
        assert!(off <= 3, "scale {scale}: {off} levels from mara-cpu");

        // The first rows of two corners, above the letters in them, and parts
        // that cut cards in other places.
        let at = |v: f32| (v * scale) as i32;
        let parts = [
            IntRect::new(at(260.0), at(8.0), at(12.0), 3),
            IntRect::new(at(8.0), at(224.0), at(12.0), 3),
            IntRect::new(95, 80, 60, 50),
            IntRect::new(at(380.0), at(150.0), 40, 40),
        ];
        gpu.render(
            &mut canvas,
            &scene,
            &Damage::from_rects(parts),
            &mut Subpixels,
        )?;
        let again = gpu.read(&canvas)?;
        let changed = full.iter().zip(&again).filter(|(a, b)| a != b).count();
        assert_eq!(
            changed, 0,
            "scale {scale}: a redrawn part changed the picture"
        );
        gpu.release(canvas);
    }
    Ok(())
}
