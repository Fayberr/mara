//! Scenes in a window without a screen, drawn by the software graphics driver, or by the graphics
//! card with `MARA_GPU_ADAPTER=hardware`.
//!
//! On another machine than the one that built them, the tests find their pictures in the folder
//! `MARA_3D_PICTURES` names.
//!
//! What differs is written to `mara-3d-failures` in the temporary folder. With `MARA_3D_GO_ON=1`
//! a difference between pictures is only printed and does not fail the test, and every picture
//! drawn is saved to `mara-3d-drawn` beside it. Run with `--nocapture` then.
#![allow(dead_code)]

use mara_gpu::{Adapter, Canvas, FrameStats, Gpu};
use mara_reactive::Scope;
use mara_scene::host::WindowContent;
use mara_scene::{Damage, DamageTracker};
use mara_testing::{Pixels, TestApp};
use mara_types::{Color, WindowEvent};
use mara_ui::Element;
use std::cell::Cell;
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

fn goes_on() -> bool {
    std::env::var_os("MARA_3D_GO_ON").is_some()
}

/// Fails the test, or only says so if it is to go on.
fn differs(what: &str) {
    assert!(goes_on(), "{what}");
    println!("DIFFERS {what}");
}

/// Saves to a folder in the temporary one and says where.
fn save(folder: &str, name: &str, pixels: &Pixels) -> PathBuf {
    let folder = std::env::temp_dir().join(folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(format!("{name}.png"));
    pixels.save(&path).expect("writes");
    path
}

/// The name of the test and a number that counts its pictures.
fn label() -> String {
    thread_local!(static COUNT: Cell<u32> = const { Cell::new(0) });
    COUNT.set(COUNT.get() + 1);
    let thread = std::thread::current();
    let test = thread.name().unwrap_or("test").replace("::", "-");
    format!("{test}-{}", COUNT.get())
}

/// How far two pictures of one size are apart, or nothing if they are equal, and whether that is
/// more than equal draws may differ.
///
/// The software driver has to repeat itself exactly. On an RTX 3080 Ti, later draws with one
/// device differed from its first by at most 1 level, once 2, in 6 to 71 pixels in small groups,
/// while new devices always gave the same picture. Why is not known. So a graphics card may be
/// off by 2 levels in 0.3 percent of the pixels.
fn difference(a: &Pixels, b: &Pixels) -> Option<(bool, String)> {
    let (mut most, mut count) = (0, 0_u64);
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..a.height {
        for x in 0..a.width {
            let off = apart(a.rgba_at(x, y), b.rgba_at(x, y));
            if off > 0 {
                most = most.max(off);
                count += 1;
                (left, top) = (left.min(x), top.min(y));
                (right, bottom) = (right.max(x), bottom.max(y));
            }
        }
    }
    let allowed = adapter() == Adapter::Hardware
        && most <= 2
        && count * 1000 <= u64::from(a.width) * u64::from(a.height) * 3;
    (count > 0).then(|| {
        let how = format!(
            "by up to {most} in {count} pixels from ({left}, {top}) to ({right}, {bottom})"
        );
        (!allowed, how)
    })
}

/// Saves two pictures and eight times their difference.
fn save_difference(name: &str, [(a_name, a), (b_name, b)]: [(&str, &Pixels); 2]) -> PathBuf {
    let amplified = a.raw().iter().zip(b.raw()).map(|(a, b)| {
        let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
        let [blue, green, red] = std::array::from_fn(|i| a[i].abs_diff(b[i]).saturating_mul(8));
        u32::from_le_bytes([blue, green, red, 255])
    });
    let amplified = Pixels::from_raw(a.width, a.height, amplified.collect());
    save("mara-3d-failures", &format!("{name}-{a_name}"), a);
    save("mara-3d-failures", &format!("{name}-{b_name}"), b);
    save(
        "mara-3d-failures",
        &format!("{name}-difference"),
        &amplified,
    )
}

/// Draws one frame six times into new canvases, three times with one device and three times with
/// a new one each, and compares every pair.
pub fn repeat(name: &str, (width, height): (f32, f32), view: fn(Scope) -> Element) {
    let mut app = TestApp::builder()
        .size(width, height)
        .clear(Color::WHITE)
        .build(view);
    app.window_event(WindowEvent::GraphicsCard(true));
    let now = app.now();
    let frame = app.ui_mut().frame(now);
    let (width, height) = frame.scene.size;
    let mut drawn: Vec<(String, Pixels)> = Vec::new();
    for (device, times) in [("same", 3), ("new-1", 1), ("new-2", 1), ("new-3", 1)] {
        let mut gpu = Gpu::headless(adapter()).expect("a graphics driver");
        for time in 1..=times {
            let mut canvas = Canvas::default();
            gpu.render(&mut canvas, frame.scene, Damage::Full, frame.glyphs)
                .expect("renders");
            assert_eq!(gpu.space_error(), None);
            let pixels = Pixels::from_raw(width, height, gpu.read(&canvas).expect("reads"));
            gpu.release(canvas);
            let number = if times > 1 {
                format!("-{time}")
            } else {
                String::new()
            };
            drawn.push((format!("{device}{number}"), pixels));
        }
    }
    let mut different = Vec::new();
    for (i, (a_name, a)) in drawn.iter().enumerate() {
        for (b_name, b) in &drawn[i + 1..] {
            let said = match difference(a, b) {
                None => "equal".to_owned(),
                Some((false, how)) => how,
                Some((true, how)) => {
                    if different.is_empty() {
                        save_difference(&format!("repeat-{name}"), [(a_name, a), (b_name, b)]);
                    }
                    different.push(format!("{a_name} and {b_name}"));
                    how
                }
            };
            println!("repeat {name}: {a_name} and {b_name}: {said}");
        }
    }
    if !different.is_empty() {
        differs(&format!("repeat {name}: {}", different.join(", ")));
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
        let full = self.gpu.read(&whole).expect("reads");
        self.gpu.release(whole);
        let [partial, full] = [partial, full].map(|p| Pixels::from_raw(width, height, p));
        let label = label();
        if goes_on() {
            save("mara-3d-drawn", &label, &partial);
        }
        if let Some((true, how)) = difference(&partial, &full) {
            let seen = save_difference(&label, [("partial", &partial), ("full", &full)]);
            differs(&format!(
                "{label}: a partial repaint differs from a full one {how}, see {}",
                seen.display()
            ));
        }
        partial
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
        let seen = save("mara-3d-failures", name, got);
        differs(&format!(
            "{name}: {off} pixels differ from the picture kept, see {}",
            seen.display()
        ));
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
