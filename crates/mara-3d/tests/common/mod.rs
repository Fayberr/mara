//! Scenes in a window without a screen, drawn by the software graphics driver, or by the graphics
//! card with `MARA_GPU_ADAPTER=hardware`.
//!
//! On another machine than the one that built them, the tests find their pictures in the folder
//! `MARA_3D_PICTURES` names.
#![allow(dead_code)]

use mara_gpu::{Adapter, Canvas, FrameStats, Gpu};
use mara_reactive::Scope;
use mara_scene::host::WindowContent;
use mara_scene::{Damage, DamageTracker};
use mara_testing::{Pixels, TestApp};
use mara_types::{Color, WindowEvent};
use mara_ui::Element;
use std::path::PathBuf;

fn adapter() -> Adapter {
    match std::env::var("MARA_GPU_ADAPTER").as_deref() {
        Ok("hardware") => Adapter::Hardware,
        _ => Adapter::Software,
    }
}

/// The folder of the pictures to compare with.
fn pictures() -> PathBuf {
    let built = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pictures");
    match std::env::var_os("MARA_3D_PICTURES") {
        Some(named) if !built.is_dir() => named.into(),
        _ => built,
    }
}

pub struct Stage {
    pub app: TestApp,
    pub gpu: Gpu,
    canvas: Canvas,
    tracker: DamageTracker,
    /// Of the last frame.
    pub damage: Damage,
    pub stats: FrameStats,
}

impl Stage {
    pub fn new(
        (width, height): (f32, f32),
        scale: f32,
        view: impl FnOnce(Scope) -> Element + 'static,
    ) -> Self {
        let mut app = TestApp::builder()
            .size(width, height)
            .scale(scale)
            .clear(Color::WHITE)
            .build(view);
        app.window_event(WindowEvent::GraphicsCard(true));
        Self {
            app,
            gpu: Gpu::headless(adapter()).expect("a graphics driver"),
            canvas: Canvas::default(),
            tracker: DamageTracker::new(),
            damage: Damage::None,
            stats: FrameStats::default(),
        }
    }

    /// Draws the next frame the way a window does, and checks it against a full repaint.
    pub fn draw(&mut self) -> Pixels {
        let now = self.app.now();
        let frame = self.app.ui_mut().frame(now);
        self.damage = self.tracker.update(frame.scene);
        let damage = self.damage;
        self.gpu
            .render(&mut self.canvas, frame.scene, damage, frame.glyphs)
            .expect("renders");
        self.stats = self.gpu.stats();
        assert_eq!(self.gpu.space_error(), None);
        let partial = self.gpu.read(&self.canvas).expect("reads");
        let mut whole = Canvas::default();
        self.gpu
            .render(&mut whole, frame.scene, Damage::Full, frame.glyphs)
            .expect("renders");
        let (width, height) = frame.scene.size;
        let same = partial == self.gpu.read(&whole).expect("reads");
        self.gpu.release(whole);
        assert!(same, "a partial repaint differs from a full one");
        Pixels::from_raw(width, height, partial)
    }
}

/// Compares with `tests/pictures/<name>.png`; `MARA_UPDATE_SNAPSHOTS=1` writes it.
pub fn reference(name: &str, got: &Pixels) {
    let path = pictures().join(format!("{name}.png"));
    if std::env::var_os("MARA_UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        return got.save(&path).expect("writes");
    }
    let file = std::fs::File::open(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e} (MARA_3D_PICTURES names another folder)",
            path.display()
        )
    });
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("a png");
    let mut want = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut want).expect("a picture");
    want.truncate(info.buffer_size());
    let have = got.to_rgba_bytes();
    assert_eq!(want.len(), have.len(), "{name} has another size");
    // Another version of the driver may round a little differently at edges.
    let off = want
        .chunks(4)
        .zip(have.chunks(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 3))
        .count();
    if off * 500 > want.len() / 4 {
        let folder = std::env::temp_dir().join("mara-3d-failures");
        std::fs::create_dir_all(&folder).expect("a folder");
        let seen = folder.join(format!("{name}.png"));
        got.save(&seen).expect("writes");
        panic!("{name}: {off} pixels differ, see {}", seen.display());
    }
}

/// The largest difference of two pixels in any channel.
pub fn apart(a: [u8; 4], b: [u8; 4]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap_or(0)
}
