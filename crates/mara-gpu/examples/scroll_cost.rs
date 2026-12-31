//! What a scrolled frame costs with and without moving the kept pixels.
//!
//! ```text
//! scripts/cargo run --release -p mara-gpu --example scroll_cost
//! perf stat -e instructions:u <binary> <width> <height> <text rows> move|paint|idle|1..8 [frames]
//! ```
//!
//! Without arguments it prints the counters of one frame for some list sizes.
//! With them it scrolls one list, for `perf stat`; `idle` renders frames
//! without a change, to subtract. A number redraws that many tiny spots per
//! frame: the difference is what one more region costs. It draws on the software adapter, whose
//! instructions are the drawing itself. With `MARA_GPU_ADAPTER=hardware` it draws on the
//! real card, where the printed time per frame counts instead.

#[path = "../../mara-cpu/examples/showcase/art.rs"]
#[allow(dead_code)]
mod art;

use std::error::Error;

use art::DemoFont;
use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::*;
use mara_types::{Color, Rect};

/// Rows of a picture, two lines of text and a separator.
fn list((width, height): (u32, u32), with_text: bool, scroll: i32) -> Scene {
    let mut s = Scene::new((1280, 800), Color::hex(0x171a23));
    let area = Rect::new(40.0, 40.0, width as f32, height as f32);
    s.push_layer(Layer::new(area));
    let first = scroll / 48;
    for i in first..=first + height as i32 / 48 + 1 {
        let y = 40.0 + (i * 48 - scroll) as f32;
        let shade = (i as u32).wrapping_mul(2_654_435_761) >> 8;
        s.push(Op::Rect(RectOp::new(
            Shape::rounded(Rect::new(50.0, y + 6.0, 36.0, 36.0), 18.0),
            Color::hex(shade),
        )));
        s.push(Op::Rect(RectOp::new(
            Rect::new(40.0, y + 47.0, width as f32, 1.0),
            Color::hex(0x2c3142),
        )));
        if !with_text {
            continue;
        }
        for line in 0..2 {
            let glyphs: Vec<Glyph> = (0..(width as usize).saturating_sub(70) / 8)
                .map(|k| {
                    let letter = b'A' as u32 + (i as u32 * 7 + line * 3 + k as u32 * 5) % 26;
                    Glyph::new(letter, 96.0 + k as f32 * 8.0, y + 20.0 + line as f32 * 18.0)
                })
                .collect();
            s.push(Op::Glyphs(GlyphRun::new(
                FontId(1),
                12.0,
                Color::hex(0xd8dce8),
                glyphs,
            )));
        }
    }
    s.pop_layer();
    s
}

fn step(tracker: &mut DamageTracker, scene: &Scene, moves: bool) -> Update {
    if moves {
        tracker.update_scrolling(scene)
    } else {
        tracker.update(scene).into()
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let adapter = match std::env::var("MARA_GPU_ADAPTER").as_deref() {
        Ok("hardware") => Adapter::Hardware,
        _ => Adapter::Software,
    };
    let mut gpu = Gpu::headless(adapter)?;
    if let [width, height, text, mode, rest @ ..] = &args[..] {
        let size = (width.parse()?, height.parse()?);
        let frames: i32 = rest.first().map_or(Ok(200), |f| f.parse())?;
        let mut canvas = Canvas::default();
        let mut tracker = DamageTracker::new();
        let start = std::time::Instant::now();
        for frame in 0..frames {
            let scrolls = mode == "move" || mode == "paint";
            let at = if scrolls { frame * 7 } else { 0 };
            let mut scene = list(size, text != "0", at);
            for i in 0..mode.parse().unwrap_or(0) {
                scene.push(Op::Rect(RectOp::new(
                    Rect::new(
                        60.0 + 150.0 * i as f32,
                        60.0 + 150.0 * (i % 4) as f32,
                        2.0,
                        2.0,
                    ),
                    Color::hex(0x808080 + frame as u32 % 2),
                )));
            }
            let update = step(&mut tracker, &scene, mode == "move");
            gpu.render(&mut canvas, &scene, update, &mut DemoFont)?;
        }
        gpu.finish()?;
        let each = start.elapsed().as_secs_f64() * 1e6 / f64::from(frames.max(1));
        println!("{each:.1} us per frame, the scene and waiting for the card included");
        return Ok(());
    }
    println!("list       mode   painted    moved  draws  instances  passes  uploaded  at rest");
    for size in [(64, 64), (128, 128), (320, 300), (800, 700)] {
        for moves in [false, true] {
            let mut canvas = Canvas::default();
            let mut tracker = DamageTracker::new();
            for frame in 0..20 {
                let scene = list(size, true, frame * 7);
                let update = step(&mut tracker, &scene, moves);
                gpu.render(&mut canvas, &scene, update, &mut DemoFont)?;
            }
            let (s, memory) = (gpu.stats(), gpu.memory());
            gpu.trim();
            println!(
                "{:4}x{:<4} {:6} {:9} {:8} {:6} {:10} {:7} {:9}  {} (pooled while scrolling: {})",
                size.0,
                size.1,
                if moves { "move" } else { "paint" },
                s.painted_pixels,
                s.moved_pixels,
                s.draw_calls,
                s.instances,
                s.passes,
                s.uploaded_bytes,
                gpu.memory().total(),
                memory.pooled_bytes,
            );
            gpu.release(canvas);
        }
    }
    Ok(())
}
