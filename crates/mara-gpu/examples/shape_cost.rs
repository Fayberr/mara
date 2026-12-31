//! Draws many boxes on the software adapter, to count what their edges cost:
//!
//! ```text
//! scripts/cargo build --release -p mara-gpu --example shape_cost
//! perf stat -e instructions:u <binary> straight|turned plain|round|border <frames>
//! ```
//!
//! The software adapter runs the shaders on the processor, so the difference
//! between two frame counts is the price of the shaders.

use std::error::Error;

use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::*;
use mara_types::{Affine, Color, Rect};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [turn, kind, frames] = &args[..] else {
        return Err("straight|turned plain|round|border <frames>".into());
    };
    let mut scene = Scene::new((1200, 800), Color::hex(0x0e131c));
    for i in 0..600_u32 {
        let (x, y) = ((i % 30) as f32 * 40.0, (i / 30) as f32 * 40.0);
        let radius = if kind == "plain" { 0.0 } else { 6.0 };
        let shape = Shape::rounded(Rect::new(-14.0, -11.0, 28.0, 22.0), radius);
        let color = Color::hex(i.wrapping_mul(2_654_435_761) >> 8);
        let mut transform = Affine::translate(x + 20.3, y + 20.6);
        if turn == "turned" {
            transform = transform * Affine::rotate(0.1 + i as f32 * 0.01);
        }
        if kind == "border" {
            let mut op = BorderOp::new(shape, 2.0, color);
            op.transform = transform;
            scene.push(Op::Border(op));
        } else {
            let mut op = RectOp::new(shape, color);
            op.transform = transform;
            scene.push(Op::Rect(op));
        }
    }
    let mut gpu = Gpu::headless(Adapter::Software)?;
    let mut canvas = Canvas::default();
    for _ in 0..frames.parse()? {
        gpu.render(&mut canvas, &scene, &Damage::Full, &mut NoGlyphs)?;
    }
    gpu.finish()?;
    Ok(())
}

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _key: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}
