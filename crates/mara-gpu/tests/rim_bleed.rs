//! Rim-bleed regression tests on GPU: when a covering child paints over a
//! contrasting parent background inside a clip, every rim pixel must lie on
//! the straight mix between the canvas color and the child color (<= 2/255).

use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::*;
use mara_types::{Color, Point, Rect};
use std::sync::Arc;

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

fn channels(px: u32) -> [f32; 3] {
    [
        ((px >> 16) & 0xff) as f32,
        ((px >> 8) & 0xff) as f32,
        (px & 0xff) as f32,
    ]
}

fn segment_distance(px: u32, a: u32, b: u32) -> f32 {
    let p = channels(px);
    let a = channels(a);
    let b = channels(b);
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if len2 == 0.0 {
        return (p[0] - a[0])
            .abs()
            .max((p[1] - a[1]).abs())
            .max((p[2] - a[2]).abs());
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / len2)
        .clamp(0.0, 1.0);
    let er = a[0] + d[0] * t;
    let eg = a[1] + d[1] * t;
    let eb = a[2] + d[2] * t;
    (p[0] - er)
        .abs()
        .max((p[1] - eg).abs())
        .max((p[2] - eb).abs())
}

fn scene_for(kind: &str, scale: f32) -> (Scene, u32, u32) {
    let w = (120.0 * scale).round() as u32;
    let h = (120.0 * scale).round() as u32;
    let bg = Color::WHITE;
    let parent = Color::hex(0x0f172a);
    let child = Color::hex(0xf59e0b);
    let r = Rect::new(20.0 * scale, 20.0 * scale, 80.0 * scale, 80.0 * scale);
    let mut s = Scene::new((w, h), bg);
    let mut layer = Layer::new(r);
    layer.clip = Some(match kind {
        "circle" => Clip::Shape(Shape::rounded(r, 40.0 * scale)),
        "rounded" => Clip::Shape(Shape::rounded(r, 18.0 * scale)),
        "pentagon" => {
            let pts = [
                (0.5, 0.0),
                (1.0, 0.38),
                (0.82, 1.0),
                (0.18, 1.0),
                (0.0, 0.38),
            ];
            let mut p = Path::new();
            for (i, (fx, fy)) in pts.iter().enumerate() {
                let pt = Point::new(r.x + r.width * fx, r.y + r.height * fy);
                if i == 0 {
                    p.move_to(pt);
                } else {
                    p.line_to(pt);
                }
            }
            p.close();
            Clip::Path(Arc::new(p), FillRule::NonZero)
        }
        "hole" => {
            let mut p = Path::rect(r);
            let cx = r.x + r.width * 0.5;
            let cy = r.y + r.height * 0.5;
            let hole = Path::circle(Point::new(cx, cy), 22.0 * scale);
            for verb in hole.verbs() {
                match *verb {
                    PathVerb::MoveTo(pt) => {
                        p.move_to(pt);
                    }
                    PathVerb::LineTo(pt) => {
                        p.line_to(pt);
                    }
                    PathVerb::QuadTo(c, pt) => {
                        p.quad_to(c, pt);
                    }
                    PathVerb::CubicTo(a, b, pt) => {
                        p.cubic_to(a, b, pt);
                    }
                    PathVerb::Close => {
                        p.close();
                    }
                }
            }
            Clip::Path(Arc::new(p), FillRule::EvenOdd)
        }
        _ => unreachable!(),
    });
    s.push_layer(layer);
    s.push(Op::Rect(RectOp::new(r, parent)));
    s.push(Op::Rect(RectOp::new(r, child)));
    s.pop_layer();
    (s, bg.to_premul_bgra8(), child.to_premul_bgra8())
}

#[test]
fn covering_child_has_no_parent_bleed_on_gpu_rim() -> Result<(), Box<dyn std::error::Error>> {
    let mut gpu = Gpu::headless(Adapter::Software)?;
    let mut canvas = Canvas::default();
    for scale in [1.0, 1.25] {
        for kind in ["circle", "rounded", "pentagon", "hole"] {
            let (scene, bg, child) = scene_for(kind, scale);
            gpu.render(&mut canvas, &scene, &Damage::Full, &mut NoGlyphs)?;
            let px = gpu.read(&canvas)?;
            let worst = px
                .iter()
                .map(|&p| segment_distance(p, bg, child))
                .fold(0.0f32, f32::max);
            assert!(
                worst <= 2.0,
                "gpu {kind} scale={scale}: worst rim bleed {worst:.2} > 2.0"
            );
        }
    }
    Ok(())
}

struct BoxGlyphs;
impl GlyphSource for BoxGlyphs {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap> {
        let w = 6usize;
        let h = 9usize;
        let mut data = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                if (x + y + key.glyph as usize) % 2 == 0 {
                    data[y * w + x] = 220;
                }
            }
        }
        Some(GlyphBitmap {
            width: w as u32,
            height: h as u32,
            left: 0,
            top: 8,
            format: GlyphFormat::A8,
            data,
        })
    }
}

fn large_window_rrect() -> Scene {
    let (w, h) = (1200u32, 800u32);
    let r = Rect::new(0.0, 0.0, w as f32, h as f32);
    let mut s = Scene::new((w, h), Color::WHITE);
    let mut layer = Layer::new(r);
    layer.clip = Some(Clip::Shape(Shape::rounded(r, 14.0)));
    s.push_layer(layer);
    s.push(Op::Rect(RectOp::new(r, Color::hex(0x0f172a))));
    s.push(Op::Rect(RectOp::new(r, Color::hex(0xf59e0b))));
    s.pop_layer();
    s
}

fn single_draw_clipped() -> Scene {
    let r = Rect::new(20.0, 20.0, 300.0, 300.0);
    let mut s = Scene::new((400, 400), Color::WHITE);
    let mut layer = Layer::new(r);
    layer.clip = Some(Clip::Shape(Shape::rounded(r, 16.0)));
    s.push_layer(layer);
    s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
    s.pop_layer();
    s
}

fn cards50() -> Scene {
    let mut s = Scene::new((1280, 960), Color::hex(0xf4f5f7));
    let image = Image::new(
        ImageId(9),
        (64, 48),
        0,
        (0..64 * 48)
            .map(|i| 0xff30_0000 | ((i * 733) & 0x00cf_ffff))
            .collect::<Vec<_>>(),
    );
    for i in 0..50u32 {
        let x = 16.0 + (i % 10) as f32 * 124.0;
        let y = 16.0 + (i / 10) as f32 * 184.0;
        let r = Rect::new(x, y, 112.0, 168.0);
        let shape = Shape::rounded(r, 12.0);
        let mut layer = Layer::new(r);
        layer.clip = Some(Clip::Shape(shape));
        s.push_layer(layer);
        s.push(Op::Rect(RectOp::new(r, Color::WHITE)));
        s.push(Op::Image(ImageOp::new(
            image.clone(),
            Rect::new(x, y, 112.0, 84.0),
        )));
        let glyphs: Vec<Glyph> = "Card title"
            .chars()
            .enumerate()
            .map(|(k, c)| Glyph::new(c as u32, x + 8.0 + k as f32 * 8.0, y + 108.0))
            .collect();
        s.push(Op::Glyphs(GlyphRun::new(
            FontId(1),
            12.0,
            Color::hex(0x0f172a),
            glyphs,
        )));
        s.pop_layer();
    }
    s
}

fn clip_bench_scene(kind: &str) -> Scene {
    let r = Rect::new(50.0, 50.0, 300.0, 300.0);
    let mut s = Scene::new((400, 400), Color::WHITE);
    match kind {
        "unclipped" => {
            s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
            s.push(Op::Border(BorderOp::new(r, 2.0, Color::hex(0x0f172a))));
            s.push(Op::Rect(RectOp::new(
                Rect::new(70.0, 70.0, 120.0, 120.0),
                Color::hex(0xf59e0b),
            )));
        }
        "circle_clip" => {
            let mut layer = Layer::new(r);
            layer.clip = Some(Clip::Shape(Shape::rounded(r, 150.0)));
            s.push_layer(layer);
            s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
            s.push(Op::Border(BorderOp::new(r, 2.0, Color::hex(0x0f172a))));
            s.push(Op::Rect(RectOp::new(
                Rect::new(70.0, 70.0, 120.0, 120.0),
                Color::hex(0xf59e0b),
            )));
            s.pop_layer();
        }
        "pentagon_clip" => {
            let pts = [
                (0.5, 0.0),
                (1.0, 0.38),
                (0.82, 1.0),
                (0.18, 1.0),
                (0.0, 0.38),
            ];
            let mut p = Path::new();
            for (i, (fx, fy)) in pts.iter().enumerate() {
                let pt = Point::new(r.x + r.width * fx, r.y + r.height * fy);
                if i == 0 {
                    p.move_to(pt);
                } else {
                    p.line_to(pt);
                }
            }
            p.close();
            let mut layer = Layer::new(r);
            layer.clip = Some(Clip::Path(Arc::new(p), FillRule::NonZero));
            s.push_layer(layer);
            s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
            s.push(Op::Border(BorderOp::new(r, 2.0, Color::hex(0x0f172a))));
            s.push(Op::Rect(RectOp::new(
                Rect::new(70.0, 70.0, 120.0, 120.0),
                Color::hex(0xf59e0b),
            )));
            s.pop_layer();
        }
        "hole_clip" => {
            let mut p = Path::rect(r);
            let i = 75.0;
            p.move_to(Point::new(r.x + i, r.y + i))
                .line_to(Point::new(r.right() - i, r.y + i))
                .line_to(Point::new(r.right() - i, r.bottom() - i))
                .line_to(Point::new(r.x + i, r.bottom() - i))
                .close();
            let mut layer = Layer::new(r);
            layer.clip = Some(Clip::Path(Arc::new(p), FillRule::EvenOdd));
            s.push_layer(layer);
            s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
            s.push(Op::Border(BorderOp::new(r, 2.0, Color::hex(0x0f172a))));
            s.push(Op::Rect(RectOp::new(
                Rect::new(70.0, 70.0, 120.0, 120.0),
                Color::hex(0xf59e0b),
            )));
            s.pop_layer();
        }
        _ => unreachable!(),
    }
    s
}

#[test]
fn gpu_rim_pool_is_lazy_bounded_and_released() -> Result<(), Box<dyn std::error::Error>> {
    let mut gpu = Gpu::headless(Adapter::Software)?;
    let mut canvas = Canvas::default();

    let plain = clip_bench_scene("unclipped");
    gpu.render(&mut canvas, &plain, &Damage::Full, &mut NoGlyphs)?;
    assert_eq!(
        gpu.memory().pooled_bytes,
        0,
        "unclipped must allocate 0 pooled bytes"
    );
    println!("unclipped: stats={:?} mem={:?}", gpu.stats(), gpu.memory());

    let single = single_draw_clipped();
    gpu.render(&mut canvas, &single, &Damage::Full, &mut NoGlyphs)?;
    assert_eq!(
        gpu.memory().pooled_bytes,
        0,
        "single-draw clip must allocate 0 pooled bytes"
    );
    println!(
        "single_draw_clip: stats={:?} mem={:?}",
        gpu.stats(),
        gpu.memory()
    );

    for kind in ["circle_clip", "pentagon_clip", "hole_clip"] {
        let mut isolated = Gpu::headless(Adapter::Software)?;
        let mut iso_canvas = Canvas::default();
        let sc = clip_bench_scene(kind);
        isolated.render(&mut iso_canvas, &sc, &Damage::Full, &mut NoGlyphs)?;
        let stats = isolated.stats();
        let mem = isolated.memory();
        println!(
            "{kind}: stats={stats:?} pooled={} mask={}",
            mem.pooled_bytes, mem.mask_bytes
        );
        assert!(stats.passes <= 3, "{kind} used {} passes > 3", stats.passes);
        assert!(
            mem.pooled_bytes <= 1024 * 1024,
            "{kind} exceeded 1 MB rim budget: {}",
            mem.pooled_bytes
        );
    }

    let win = large_window_rrect();
    gpu.render(&mut canvas, &win, &Damage::Full, &mut NoGlyphs)?;
    let stats = gpu.stats();
    let mem = gpu.memory();
    println!(
        "window_1200x800_r14: stats={stats:?} pooled={}",
        mem.pooled_bytes
    );
    assert!(stats.passes <= 3, "window used {} passes > 3", stats.passes);
    assert!(
        mem.pooled_bytes <= 64 * 1024,
        "rounded window allocated too much: {}",
        mem.pooled_bytes
    );

    let cards = cards50();
    gpu.render(&mut canvas, &cards, &Damage::Full, &mut BoxGlyphs)?;
    let stats = gpu.stats();
    let mem = gpu.memory();
    println!("cards50: stats={stats:?} pooled={}", mem.pooled_bytes);
    assert!(
        stats.passes <= 4,
        "cards50 used {} passes > 4",
        stats.passes
    );
    assert!(
        mem.pooled_bytes <= 256 * 1024,
        "cards50 allocated too much: {}",
        mem.pooled_bytes
    );

    // Idle frames release the pooled rim texture back to 0.
    for _ in 0..32 {
        gpu.render(&mut canvas, &plain, &Damage::Full, &mut NoGlyphs)?;
    }
    assert_eq!(
        gpu.memory().pooled_bytes,
        0,
        "pooled rim texture must be released after idle frames"
    );
    Ok(())
}
