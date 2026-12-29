//! What one video picture costs on the CPU tier, by size on screen, and the
//! share of one core it takes at 30 pictures a second.
//!
//! ```text
//! scripts/cargo run --release -p mara-cpu --example video_cost [runs]
//! ```

use std::sync::Arc;
use std::time::Instant;

use mara_cpu::{CpuRenderer, Target};
use mara_scene::*;
use mara_types::{Color, Rect};

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

/// An NV12 ramp, so that no two neighbors are alike.
fn picture(width: u32, height: u32) -> Result<VideoFrame, VideoError> {
    let (w, h) = (width as usize, height as usize);
    let y: Vec<u8> = (0..w * h).map(|i| (i % 220) as u8 + 16).collect();
    let chroma = w.div_ceil(2) * 2;
    let uv: Vec<u8> = (0..chroma * h.div_ceil(2))
        .map(|i| (i % 200) as u8 + 28)
        .collect();
    VideoFrame::nv12(
        width,
        height,
        VideoPlane::new(y, w),
        VideoPlane::new(uv, chroma),
    )
}

/// The median time to draw `source` into a `shown` sized box, in milliseconds.
fn cost(source: (u32, u32), shown: (u32, u32), runs: usize) -> Result<f64, VideoError> {
    let frame = Arc::new(picture(source.0, source.1)?);
    let mut renderer = CpuRenderer::new();
    let mut tracker = DamageTracker::new();
    let mut buffer = vec![0; shown.0 as usize * shown.1 as usize];
    let mut times = Vec::with_capacity(runs);
    for revision in 0..=runs as u64 {
        let mut scene = Scene::new(shown, Color::BLACK);
        let dest = Rect::new(0.0, 0.0, shown.0 as f32, shown.1 as f32);
        let op = VideoOp::new(VideoId(1), revision, frame.clone(), dest);
        scene.push(Op::Video(op));
        let damage = tracker.update(&scene);
        let begun = Instant::now();
        let mut target = Target::new(&mut buffer, shown.0, shown.1);
        renderer.render(&scene, &damage, &mut NoGlyphs, &mut target);
        // The first run fills the buffers.
        if revision > 0 {
            times.push(begun.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    Ok(times.get(times.len() / 2).copied().unwrap_or(0.0))
}

fn main() -> Result<(), VideoError> {
    let runs = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(60);
    let sizes = [
        (160, 90),
        (320, 180),
        (480, 270),
        (640, 360),
        (960, 540),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
    ];
    println!("shown      source     ms     core at 30 FPS");
    for shown in sizes {
        // As sent (the server scaled it), and a 640x360 stream scaled here.
        for source in [shown, (640, 360)] {
            let ms = cost(source, shown, runs)?;
            println!(
                "{:4}x{:<5} {:4}x{:<5} {ms:6.2} {:6.1} %",
                shown.0,
                shown.1,
                source.0,
                source.1,
                ms * 30.0 / 10.0
            );
            if shown == (640, 360) {
                break;
            }
        }
    }
    Ok(())
}
