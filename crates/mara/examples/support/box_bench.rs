//! CPU full-frame replay of a prepared app state. Use perf stat -e instructions:u
//! with MARA_BOX_FRAMES=120 and subtract a MARA_BOX_FRAMES=0 run.

use mara_cpu::{CpuRenderer, Target};
use mara_scene::{Damage, host::WindowContent};
use mara_testing::{TestApp, test_id};
use std::io::Write;

pub fn replay(mut app: TestApp, hover: &str, scroll: &str, dy: f32) {
    match std::env::var("MARA_BOX_STATE").as_deref().unwrap_or("idle") {
        "idle" => {}
        "hover" => app.hover(test_id(hover)),
        "scroll" => app.scroll(test_id(scroll), (0.0, dy)),
        state => panic!("unknown state {state}"),
    }
    app.advance(180);
    let now = app.now();
    let frame = app.ui_mut().frame(now);
    let (width, height) = frame.scene.size;
    let mut pixels = vec![0; (width * height) as usize];
    let mut cpu = CpuRenderer::new();
    let frames = std::env::var("MARA_BOX_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    for _ in 0..(8 + frames) {
        cpu.render(
            frame.scene,
            &Damage::Full,
            frame.glyphs,
            &mut Target::new(&mut pixels, width, height),
        );
        std::hint::black_box(&pixels);
    }
    if let Some(path) = std::env::var_os("MARA_BOX_PIXELS") {
        let mut file = std::io::BufWriter::new(std::fs::File::create(path).expect("pixel output"));
        file.write_all(&width.to_le_bytes()).expect("width");
        file.write_all(&height.to_le_bytes()).expect("height");
        for p in pixels {
            file.write_all(&p.to_le_bytes()).expect("pixel");
        }
    }
}
