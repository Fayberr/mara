//! CPU box workloads, including the cards and rounded boxes from frame_times.
//!
//! Build with scripts/cargo build --release -p mara-cpu --example box_bench.
//! Run box_bench SCENE FRAMES [OUTPUT] under perf stat -e instructions:u.
//! Subtract a FRAMES=0 run to exclude fixture creation and warmup. OUTPUT
//! saves packed BGRA pixels of the final frame for comparisons.
//!
//! The `rects` and `cards` scenes replay damage. `squircles`, `uniform`,
//! `uneven`, `dashed`, `clips`, `shadows`, `images`, `fractional` and
//! `rotated` repaint the whole target.

#[path = "showcase/art.rs"]
#[allow(dead_code)]
mod art;

use art::DemoFont;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Affine, Color, Insets, Point, Rect};
use std::io::Write;
use std::time::Instant;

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

fn boxes(name: &str, frame: u32) -> Scene {
    let mut scene = Scene::new((1280, 800), Color::hex(0x171b28));
    let image = Image::new(
        ImageId(1),
        (74, 54),
        0,
        (0..74 * 54)
            .map(|i| 0xff20_0000 | ((i * 523) & 0x00df_ffff))
            .collect::<Vec<_>>(),
    );
    for i in 0..120 {
        let x = 14.0 + (i % 12) as f32 * 105.0;
        let y = 16.0 + (i / 12) as f32 * 77.0;
        let rect = Rect::new(x, y, 89.0, 61.0);
        let shape = Shape::new(rect, 13.0.into(), 0.8);
        let color = Color::hex((0x326875 + i * 0x4321) & 0xffffff);
        match name {
            "squircles" => {
                scene.push(Op::Rect(RectOp::new(shape, color)));
            }
            "uniform" | "uneven" | "dashed" => {
                let mut border = BorderOp::new(shape, 2.0, color);
                if name == "uneven" {
                    border.widths = Insets::new(1.0, 3.0, 4.0, 2.0);
                    border.brushes[1] = Color::hex(0xe4c889).into();
                }
                if name == "dashed" {
                    border.style = BorderStyle::Dashed;
                }
                scene.push(Op::Border(border));
            }
            "clips" => {
                let mut layer = Layer::new(rect);
                layer.clip = Some(Clip::Shape(shape));
                scene.push_layer(layer);
                scene.push(Op::Rect(RectOp::new(rect, color)));
                scene.pop_layer();
            }
            "shadows" => {
                scene.push(Op::Shadow(ShadowOp::new(
                    shape,
                    Color::BLACK.with_alpha(0.65),
                    Point::new(0.0, 3.0),
                    12.0,
                )));
                scene.push(Op::Rect(RectOp::new(shape, color)));
            }
            "images" => {
                scene.push(Op::Image(ImageOp::new(image.clone(), shape)));
            }
            "fractional" | "rotated" => {
                let mut fill = RectOp::new(
                    Shape::new(Rect::new(0.0, 0.0, 89.0, 61.0), 13.0.into(), 0.8),
                    color,
                );
                fill.transform = Affine::translate(x + (frame % 8) as f32 / 8.0, y + 0.25);
                if name == "rotated" {
                    fill.transform = fill.transform * Affine::rotate(0.11);
                }
                scene.push(Op::Rect(fill));
            }
            _ => {}
        }
    }
    scene
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let name = args.next().ok_or("supply a scene")?;
    let frames: usize = args.next().as_deref().unwrap_or("120").parse()?;
    let scenes = (0..60)
        .map(|f| match name.as_str() {
            "cards" => cards(f),
            "rects" => rects(f),
            _ => boxes(&name, f),
        })
        .collect::<Vec<_>>();
    if scenes[0].ops().is_empty() {
        return Err("unknown scene".into());
    }
    let (width, height) = scenes[0].size;
    let mut pixels = vec![0; (width * height) as usize];
    let mut renderer = CpuRenderer::new();
    let mut tracker = DamageTracker::new();
    let damages: Vec<_> = if matches!(name.as_str(), "cards" | "rects") {
        tracker.update(&scenes[scenes.len() - 1]);
        scenes.iter().map(|scene| tracker.update(scene)).collect()
    } else {
        vec![Damage::Full; scenes.len()]
    };
    let mut draw = |index: usize| {
        let scene = &scenes[index % scenes.len()];
        let damage = if index == 0 {
            &Damage::Full
        } else {
            &damages[index % scenes.len()]
        };
        renderer.render(
            scene,
            damage,
            &mut DemoFont,
            &mut Target::new(&mut pixels, width, height),
        );
        std::hint::black_box(&pixels);
    };
    for index in 0..8 {
        draw(index);
    }
    let start = Instant::now();
    if let Some(output) = args.next() {
        for index in 0..frames {
            draw(index + 8);
        }
        let mut file = std::io::BufWriter::new(std::fs::File::create(output)?);
        file.write_all(&width.to_le_bytes())?;
        file.write_all(&height.to_le_bytes())?;
        for p in &pixels {
            file.write_all(&p.to_le_bytes())?;
        }
    } else {
        for index in 0..frames {
            draw(index + 8);
        }
    }
    println!(
        "{name}: {frames} frames in {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}
