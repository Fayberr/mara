//! Times path drawing. Every frame moves each path by a new subpixel offset so
//! that no coverage is reused between frames. Instances in the same frame
//! can share geometry or masks when their device-pixel grids match.
//!
//! `scripts/cargo run --release -p mara-cpu --example path_bench`

use mara_cpu::{CpuRenderer, Damage, Target};
use mara_scene::{
    FillRule, GlyphBitmap, GlyphKey, GlyphSource, LineCap, LineJoin, Op, Path, PathOp, PathPaint,
    Scene, Stroke,
};
use mara_types::{Affine, Color, Point};
use std::sync::Arc;
use std::time::Instant;

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

const SIZE: (u32, u32) = (1280, 800);

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn stroke(width: f32, dashes: &[f32]) -> PathPaint {
    let mut stroke = Stroke::new(width);
    stroke.cap = LineCap::Round;
    stroke.join = LineJoin::Round;
    stroke.dashes = dashes.into();
    PathPaint::Stroke(stroke)
}

fn icon() -> Path {
    Path::from_svg(
        "M12 2 C6.5 2 2 6.5 2 12 s4.5 10 10 10 10-4.5 10-10 S17.5 2 12 2 Z \
         M11 7 h2 v6 h-2 z M11 15 h2 v2 h-2 z",
    )
    .expect("valid path")
}

fn chart(points: usize, width: f32, height: f32) -> Path {
    let mut path = Path::new();
    for i in 0..points {
        let t = i as f32 / (points - 1) as f32;
        let y = 0.5 + 0.28 * (t * 17.0).sin() + 0.18 * (t * 71.0).sin() * (t * 5.0).cos();
        let q = p(t * width, y * height);
        if i == 0 {
            path.move_to(q);
        } else {
            path.line_to(q);
        }
    }
    path
}

fn push(scene: &mut Scene, path: &Arc<Path>, paint: PathPaint, x: f32, y: f32, scale: f32) {
    let mut op = PathOp::new(path.clone(), paint, Color::WHITE);
    op.transform = Affine::new(scale, 0.0, 0.0, scale, x, y);
    scene.push(Op::Path(op));
}

fn scene(name: &str, frame: usize) -> Scene {
    let mut scene = Scene::new(SIZE, Color::hex(0x101418));
    let shift = (frame % 97) as f32 / 97.0;
    match name {
        "icons" => {
            let icon = Arc::new(icon());
            for i in 0..600 {
                let (x, y) = (
                    (i % 30) as f32 * 40.0 + shift,
                    (i / 30) as f32 * 38.0 + shift,
                );
                let paint = if i % 2 == 0 {
                    PathPaint::Fill(FillRule::NonZero)
                } else {
                    stroke(1.5, &[])
                };
                push(&mut scene, &icon, paint, x, y, 1.0);
            }
        }
        "charts" => {
            let line = Arc::new(chart(600, 1200.0, 180.0));
            for i in 0..4 {
                let y = 10.0 + i as f32 * 195.0 + shift;
                push(&mut scene, &line, stroke(2.0, &[]), 40.0 + shift, y, 1.0);
            }
        }
        "area" => {
            let mut area = chart(300, 1200.0, 500.0);
            area.line_to(p(1200.0, 700.0))
                .line_to(p(0.0, 700.0))
                .close();
            let area = Arc::new(area);
            let paint = PathPaint::Fill(FillRule::NonZero);
            push(&mut scene, &area, paint, 40.0 + shift, 40.0 + shift, 1.0);
        }
        "dashes" => {
            for i in 0..40 {
                let mut line = Path::new();
                line.move_to(p(10.0, 10.0 + i as f32 * 18.0))
                    .line_to(p(1260.0, 40.0 + i as f32 * 18.0));
                let line = Arc::new(line);
                push(
                    &mut scene,
                    &line,
                    stroke(2.0, &[6.0, 4.0]),
                    shift,
                    shift,
                    1.0,
                );
            }
        }
        "rings" => {
            let ring = Arc::new(Path::circle(p(0.0, 0.0), 26.0));
            for i in 0..160 {
                let (x, y) = (
                    40.0 + (i % 20) as f32 * 62.0 + shift,
                    40.0 + (i / 20) as f32 * 90.0 + shift,
                );
                push(&mut scene, &ring, stroke(6.0, &[]), x, y, 1.0);
            }
        }
        _ => {}
    }
    scene
}

fn main() {
    let mut pixels = vec![0; SIZE.0 as usize * SIZE.1 as usize];
    for name in ["icons", "charts", "area", "dashes", "rings"] {
        let mut renderer = CpuRenderer::new();
        let mut times = Vec::new();
        for frame in 0..60 {
            let scene = scene(name, frame);
            renderer.trim();
            let start = Instant::now();
            renderer.render(
                &scene,
                &Damage::Full,
                &mut NoGlyphs,
                &mut Target::new(&mut pixels, SIZE.0, SIZE.1),
            );
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
        let load = load.split_whitespace().next().unwrap_or("unavailable");
        println!(
            "{name:8} median {:7.3} ms  p90 {:7.3} ms  load {load}",
            times[30], times[54]
        );
    }
}
