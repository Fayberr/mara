//! Frame times of both tiers on three loads: 30 cards with one moving, live
//! glass over a whole 2560x1440 window, and 5,000 rounded rects.
//!
//! ```text
//! scripts/cargo run --release -p mara-gpu --example frame_times [hardware|software] [frames]
//! ```
//!
//! "cpu" is the time until `render` returns (walking the scene, filling
//! buffers, submitting), "gpu" what then passes until the GPU is idle.

#[path = "../../mara-cpu/examples/showcase/art.rs"]
#[allow(dead_code)]
mod art;

use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use art::DemoFont;
use mara_cpu::{CpuRenderer, Target};
use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::*;
use mara_types::{Color, Point, Rect};

fn cards(frame: u32) -> Scene {
    let mut s = Scene::new((1280, 800), Color::hex(0xf4f5f7));
    for i in 0..30_u32 {
        let lift = if i == 7 {
            (frame % 60) as f32 * 0.5
        } else {
            0.0
        };
        let x = 24.0 + (i % 6) as f32 * 208.0;
        let y = 24.0 + (i / 6) as f32 * 152.0 - lift;
        let shape = Shape::new(Rect::new(x, y, 192.0, 136.0), 14.0.into(), 0.8);
        s.push(Op::Shadow(ShadowOp::new(
            shape,
            Color::BLACK.with_alpha(0.16),
            Point::new(0.0, 4.0),
            16.0,
        )));
        s.push(Op::Rect(RectOp::new(shape, Color::WHITE)));
        s.push(Op::Border(BorderOp::new(shape, 1.0, Color::hex(0xe2e8f0))));
        for (line, text) in ["CARD TITLE", "A SECOND LINE OF TEXT", "AND A THIRD ONE"]
            .into_iter()
            .enumerate()
        {
            let glyphs: Vec<Glyph> = text
                .chars()
                .enumerate()
                .map(|(k, c)| {
                    Glyph::new(
                        c as u32,
                        x + 14.0 + k as f32 * 8.0,
                        y + 28.0 + line as f32 * 24.0,
                    )
                })
                .collect();
            s.push(Op::Glyphs(GlyphRun::new(
                FontId(1),
                12.0,
                Color::hex(0x0f172a),
                glyphs,
            )));
        }
    }
    s
}

fn glass(frame: u32, wallpaper: &Image) -> Scene {
    let (w, h) = (2560.0, 1440.0);
    let mut s = Scene::new((w as u32, h as u32), Color::hex(0x101418));
    s.push(Op::Image(ImageOp::new(
        wallpaper.clone(),
        Rect::new(0.0, 0.0, w, h),
    )));
    for i in 0..12_u32 {
        let x = ((frame * 7 + i * 217) % 2400) as f32;
        let shape = Shape::rounded(Rect::new(x, 90.0 + i as f32 * 105.0, 160.0, 80.0), 24.0);
        s.push(Op::Rect(RectOp::new(
            shape,
            Color::hex(0xf2b880 + i * 0x0900),
        )));
    }
    let area = Rect::new(8.0, 8.0, w - 16.0, h - 16.0);
    let shape = Shape::rounded(area, 40.0);
    let mut backdrop = Backdrop::new(shape);
    backdrop.filters = Arc::from([Filter::Blur(18.0), Filter::Saturate(1.4)]);
    backdrop.glass = Some(Glass {
        refraction: 22.0,
        thickness: 36.0,
        dispersion: 3.0,
        rim_light: 0.35,
        noise: 0.012,
    });
    let mut layer = Layer::new(area);
    layer.backdrop = Some(Arc::new(backdrop));
    s.push_layer(layer);
    s.push(Op::Rect(RectOp::new(shape, Color::WHITE.with_alpha(0.08))));
    s.pop_layer();
    s
}

fn rects(frame: u32) -> Scene {
    let mut s = Scene::new((1920, 1080), Color::hex(0x0e131c));
    for i in 0..5000_u32 {
        let x = ((i * 37 + frame) % 1890) as f32;
        let y = (i * 53 % 1055) as f32;
        let color = Color::hex(i.wrapping_mul(2_654_435_761) >> 8).with_alpha(0.85);
        let shape = Shape::rounded(Rect::new(x, y, 30.0, 22.0), 6.0);
        s.push(Op::Rect(RectOp::new(shape, color)));
    }
    s
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

fn milliseconds(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.0
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let adapter = match args.next().as_deref() {
        Some("software") => Adapter::Software,
        _ => Adapter::Hardware,
    };
    let frames: u32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(120);
    let pixels: Vec<u32> = (0..640 * 360_u32)
        .map(|i| {
            let (x, y) = (i % 640, i / 640);
            0xff00_0000 | ((x * 255 / 640) << 16) | ((y * 255 / 360) << 8) | ((x ^ y) & 255)
        })
        .collect();
    let wallpaper = Image::new(ImageId(1), (640, 360), 0, pixels);
    let loads: [(&str, &dyn Fn(u32) -> Scene); 3] = [
        ("30 cards, one moving", &cards),
        ("glass 2560x1440", &|f| glass(f, &wallpaper)),
        ("5000 rounded rects", &rects),
    ];

    let mut gpu = Gpu::headless(adapter)?;
    println!("adapter: {}", gpu.description());
    println!("load                   gpu tier: cpu ms  gpu ms  draws   | cpu tier ms");
    for (name, scene) in loads {
        let mut canvas = Canvas::default();
        let mut tracker = DamageTracker::new();
        let (mut record, mut wait) = (Vec::new(), Vec::new());
        // A few frames first: pipelines, atlases and pools.
        for frame in 0..frames + 8 {
            let scene = scene(frame);
            let damage = tracker.update(&scene);
            let begun = Instant::now();
            gpu.render(&mut canvas, &scene, &damage, &mut DemoFont)?;
            let recorded = milliseconds(begun);
            let submitted = Instant::now();
            gpu.finish()?;
            if frame >= 8 {
                record.push(recorded);
                wait.push(milliseconds(submitted));
            }
        }
        let draws = gpu.stats().draw_calls;
        gpu.release(canvas);

        let mut cpu = CpuRenderer::new();
        let mut tracker = DamageTracker::new();
        let (width, height) = scene(0).size;
        let mut buffer = vec![0; (width * height) as usize];
        let mut times = Vec::new();
        // The CPU tier is slow on the big loads; a handful of frames do.
        let begun_all = Instant::now();
        for frame in 0..frames {
            let scene = scene(frame);
            let damage = tracker.update(&scene);
            let begun = Instant::now();
            let mut target = Target::new(&mut buffer, width, height);
            cpu.render(&scene, &damage, &mut DemoFont, &mut target);
            times.push(milliseconds(begun));
            if begun_all.elapsed().as_secs() >= 10 {
                break;
            }
        }
        // The first frame draws everything and fills the caches.
        if times.len() > 1 {
            times.remove(0);
        }
        println!(
            "{name:22} {:14.3} {:7.3} {draws:6}   | {:10.3}",
            median(record),
            median(wait),
            median(times)
        );
    }
    let memory = gpu.memory();
    println!("gpu resources after the last load: {memory:?}");
    Ok(())
}
