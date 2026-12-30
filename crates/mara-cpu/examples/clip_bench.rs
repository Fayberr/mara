//! Profiles CPU cost of large clipped layers, plain large circles, and rounded rects.
//! Run with:
//! `scripts/cargo build --release -p mara-cpu --example clip_bench`
//! `perf stat -e instructions:u <bin> <case> <frames>`

use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Color, Corners, Point, Rect};
use std::sync::Arc;
use std::time::Instant;

struct NoGlyphs;
impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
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

fn cards50_scene() -> Scene {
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

fn pentagon(rect: Rect) -> Arc<Path> {
    let pts = [
        (0.5, 0.0),
        (1.0, 0.38),
        (0.82, 1.0),
        (0.18, 1.0),
        (0.0, 0.38),
    ];
    let mut p = Path::new();
    for (i, (fx, fy)) in pts.iter().enumerate() {
        let pt = Point::new(rect.x + rect.width * fx, rect.y + rect.height * fy);
        if i == 0 {
            p.move_to(pt);
        } else {
            p.line_to(pt);
        }
    }
    p.close();
    Arc::new(p)
}

fn hole(rect: Rect) -> Arc<Path> {
    let mut p = Path::rect(rect);
    let i = 75.0;
    p.move_to(Point::new(rect.x + i, rect.y + i))
        .line_to(Point::new(rect.right() - i, rect.y + i))
        .line_to(Point::new(rect.right() - i, rect.bottom() - i))
        .line_to(Point::new(rect.x + i, rect.bottom() - i))
        .close();
    Arc::new(p)
}

fn build_scene(
    kind: &str,
    frame: u32,
    penta: &Arc<Path>,
    hole_p: &Arc<Path>,
    size: (u32, u32),
) -> Scene {
    let mut s = Scene::new(size, Color::WHITE);
    match kind {
        "unclipped" => {
            let r = Rect::new(50.0, 50.0, 300.0, 300.0);
            s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
            s.push(Op::Border(BorderOp::new(r, 2.0, Color::hex(0x0f172a))));
            s.push(Op::Rect(RectOp::new(
                Rect::new(70.0, 70.0, 120.0, 120.0),
                Color::hex(0xf59e0b),
            )));
        }
        "circle_clip" | "anim_circle" => {
            let r = Rect::new(50.0, 50.0, 300.0, 300.0);
            let rad = if kind == "anim_circle" {
                100.0 + (frame % 50) as f32
            } else {
                150.0
            };
            let cx = r.x + 150.0;
            let cy = r.y + 150.0;
            let clip_rect = Rect::new(cx - rad, cy - rad, 2.0 * rad, 2.0 * rad);
            let mut layer = Layer::new(clip_rect);
            layer.clip = Some(Clip::Shape(Shape::rounded(clip_rect, rad)));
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
            let r = Rect::new(50.0, 50.0, 300.0, 300.0);
            let mut layer = Layer::new(r);
            layer.clip = Some(Clip::Path(Arc::clone(penta), FillRule::NonZero));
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
            let r = Rect::new(50.0, 50.0, 300.0, 300.0);
            let mut layer = Layer::new(r);
            layer.clip = Some(Clip::Path(Arc::clone(hole_p), FillRule::EvenOdd));
            s.push_layer(layer);
            s.push(Op::Rect(RectOp::new(r, Color::hex(0x2563eb))));
            s.push(Op::Border(BorderOp::new(r, 2.0, Color::hex(0x0f172a))));
            s.push(Op::Rect(RectOp::new(
                Rect::new(70.0, 70.0, 120.0, 120.0),
                Color::hex(0xf59e0b),
            )));
            s.pop_layer();
        }
        "plain_circle" => {
            let r = Rect::new(50.0, 50.0, 300.0, 300.0);
            s.push(Op::Rect(RectOp::new(
                Shape::rounded(r, 150.0),
                Color::hex(0x2563eb),
            )));
        }
        "large_rrect" => {
            let r = Rect::new(20.0, 20.0, 600.0, 400.0);
            s.push(Op::Rect(RectOp::new(
                Shape::new(r, Corners::from(140.0), 0.8),
                Color::hex(0x2563eb),
            )));
        }
        "cards50" => return cards50_scene(),
        other => panic!("unknown case: {other}"),
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let kind = args.get(1).map(String::as_str).unwrap_or("all");
    let frames: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    let mode = args.get(3).map(String::as_str).unwrap_or("time");
    let size = match kind {
        "large_rrect" => (640, 440),
        "cards50" => (1280, 960),
        _ => (400, 400),
    };
    let r = Rect::new(50.0, 50.0, 300.0, 300.0);
    let penta = pentagon(r);
    let hole_p = hole(r);
    let mut renderer = CpuRenderer::new();
    let mut px = vec![0u32; (size.0 * size.1) as usize];
    let mut box_glyphs = BoxGlyphs;
    let mut no_glyphs = NoGlyphs;
    let glyphs: &mut dyn GlyphSource = if kind == "cards50" {
        &mut box_glyphs
    } else {
        &mut no_glyphs
    };
    if mode == "count" {
        for f in 0..frames {
            let scene = build_scene(kind, f, &penta, &hole_p, size);
            renderer.render(
                &scene,
                &Damage::Full,
                glyphs,
                &mut Target::new(&mut px, size.0, size.1),
            );
        }
        let m = renderer.memory();
        println!(
            "{kind}: frames={frames} path_bytes={} pooled_bytes={} checksum={:#x}",
            m.path_cache_bytes,
            m.pooled_bytes,
            px[200 * size.0 as usize + 200]
        );
        return;
    }
    let scene0 = build_scene(kind, 0, &penta, &hole_p, size);
    // Warmup
    renderer.render(
        &scene0,
        &Damage::Full,
        glyphs,
        &mut Target::new(&mut px, size.0, size.1),
    );
    let mut samples = Vec::new();
    for _ in 0..7 {
        let t0 = Instant::now();
        for f in 0..frames {
            let sc = if kind == "anim_circle" {
                build_scene(kind, f, &penta, &hole_p, size)
            } else {
                scene0.clone()
            };
            renderer.render(
                &sc,
                &Damage::Full,
                glyphs,
                &mut Target::new(&mut px, size.0, size.1),
            );
        }
        samples.push(t0.elapsed().as_secs_f64() * 1e3 / f64::from(frames));
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{kind:14} median {:.4} ms  min {:.4} ms  max {:.4} ms  (n=7, {frames} frames/run)",
        samples[3], samples[0], samples[6]
    );
}
