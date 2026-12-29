//! Headless Xvfb end-to-end test for `mara-dev run`.
//!
//! Marked `#[ignore]` because it runs cargo builds under Xvfb and takes a few
//! seconds. Run it with:
//! `scripts/cargo test -p mara-dev --test e2e_xvfb -- --ignored --nocapture`

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat, MapState};
use x11rb::rust_connection::RustConnection;

struct TempCrate(PathBuf);

impl TempCrate {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mara-dev-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        TempCrate(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempCrate {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Xvfb {
    child: Child,
    display: String,
}

impl Xvfb {
    fn start(screen: &str) -> Self {
        let mut child = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                screen,
                "-nolisten",
                "tcp",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvfb must be installed");
        let stdout = child.stdout.take().expect("xvfb stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("read xvfb display number");
        let num = line.trim();
        assert!(!num.is_empty(), "Xvfb did not report a display number");
        Xvfb {
            child,
            display: format!(":{num}"),
        }
    }
}

impl Drop for Xvfb {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Frame {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    /// Row-major RGBA bytes.
    rgba: Vec<u8>,
}

impl Frame {
    fn pixel(&self, x: u16, y: u16) -> [u8; 3] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }

    fn save_ppm(&self, path: &Path) {
        let mut data = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        data.reserve(self.width as usize * self.height as usize * 3);
        for chunk in self.rgba.as_chunks::<4>().0 {
            data.extend_from_slice(&chunk[..3]);
        }
        std::fs::write(path, data).expect("write ppm");
    }

    fn diff_fraction(&self, other: &Frame) -> f64 {
        if self.width != other.width || self.height != other.height {
            return 1.0;
        }
        let total = (self.width as usize * self.height as usize).max(1);
        let changed = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(other.rgba.as_chunks::<4>().0)
            .filter(|(a, b)| {
                a[0].abs_diff(b[0]) > 4 || a[1].abs_diff(b[1]) > 4 || a[2].abs_diff(b[2]) > 4
            })
            .count();
        changed as f64 / total as f64
    }
}

fn grab_window(display: &str) -> Option<(u32, Frame)> {
    let (conn, screen_num) = RustConnection::connect(Some(display)).ok()?;
    let root = conn.setup().roots.get(screen_num)?.root;
    let tree = conn.query_tree(root).ok()?.reply().ok()?;
    let mut best: Option<(u32, i16, i16, u16, u16)> = None;
    for win in tree.children {
        let Ok(attr) = conn.get_window_attributes(win).ok()?.reply() else {
            continue;
        };
        if attr.map_state != MapState::VIEWABLE {
            continue;
        }
        let Ok(geom) = conn.get_geometry(win).ok()?.reply() else {
            continue;
        };
        if geom.width < 100 || geom.height < 100 {
            continue;
        }
        let Ok(pos) = conn.translate_coordinates(win, root, 0, 0).ok()?.reply() else {
            continue;
        };
        let area = geom.width as u64 * geom.height as u64;
        if best.is_none_or(|(_, _, _, w, h)| area > w as u64 * h as u64) {
            best = Some((win, pos.dst_x, pos.dst_y, geom.width, geom.height));
        }
    }
    let (win, x, y, w, h) = best?;
    let img = conn
        .get_image(ImageFormat::Z_PIXMAP, win, 0, 0, w, h, u32::MAX)
        .ok()?
        .reply()
        .ok()?;
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for px in img.data.as_chunks::<4>().0 {
        // X11 Z_PIXMAP 32-bit is little-endian BGRX.
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    Some((
        win,
        Frame {
            x,
            y,
            width: w,
            height: h,
            rgba,
        },
    ))
}

fn send_click_and_type(display: &str, win: u32, click_x: i32, click_y: i32, text: Option<&str>) {
    let script = r#"
import ctypes, sys, time
display, win, x, y = sys.argv[1].encode(), int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
text = sys.argv[5] if len(sys.argv) > 5 else ""
x11 = ctypes.CDLL("libX11.so.6")
xtst = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
x11.XFlush.argtypes = [ctypes.c_void_p]
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
d = x11.XOpenDisplay(display)
assert d
x11.XSetInputFocus(d, win, 1, 0)
x11.XSync(d, 0)
xtst.XTestFakeMotionEvent(d, -1, x, y, 0)
x11.XSync(d, 0)
time.sleep(0.05)
xtst.XTestFakeButtonEvent(d, 1, 1, 0)
x11.XFlush(d)
time.sleep(0.05)
xtst.XTestFakeButtonEvent(d, 1, 0, 0)
x11.XSync(d, 0)
time.sleep(0.15)
for ch in text:
    ks = x11.XStringToKeysym(ch.encode())
    kc = x11.XKeysymToKeycode(d, ks)
    if kc:
        xtst.XTestFakeKeyEvent(d, kc, 1, 0)
        xtst.XTestFakeKeyEvent(d, kc, 0, 0)
        x11.XFlush(d)
        time.sleep(0.03)
x11.XSync(d, 0)
x11.XCloseDisplay(d)
"#;
    let mut cmd = Command::new("python3");
    cmd.arg("-c")
        .arg(script)
        .arg(display)
        .arg(win.to_string())
        .arg(click_x.to_string())
        .arg(click_y.to_string());
    if let Some(text) = text {
        cmd.arg(text);
    }
    let status = cmd.status().expect("run xtest helper");
    assert!(status.success(), "xtest helper failed");
}

fn wait_for_log(logs: &Arc<Mutex<String>>, needle: &str, timeout: Duration) -> usize {
    let deadline = Instant::now() + timeout;
    loop {
        let count = logs.lock().unwrap().matches(needle).count();
        if count > 0 {
            return count;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {needle:?} in logs:\n{}",
            *logs.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_log_count(logs: &Arc<Mutex<String>>, needle: &str, expected: usize, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let count = logs.lock().unwrap().matches(needle).count();
        if count >= expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {expected}x {needle:?} (got {count}) in logs:\n{}",
            *logs.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_frame(display: &str, timeout: Duration) -> (u32, Frame) {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(found) = grab_window(display) {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for X11 window"
        );
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn app_source(label: &str, color_hex: &str, extra_body: &str, panic_on_boot: bool) -> String {
    let boot = if panic_on_boot {
        "    panic!(\"boom on boot\");\n"
    } else {
        ""
    };
    format!(
        r##"use mara::prelude::*;

fn fonts() -> Vec<Vec<u8>> {{
    vec![
        include_bytes!("{font}").to_vec(),
        include_bytes!("{mono}").to_vec(),
    ]
}}

fn app(cx: Scope) -> Element {{
    let count = cx.keep("count", 0i32);
    let draft = cx.keep("draft", String::new());
    column()
        .full()
        .padding(24.0)
        .gap(16.0)
        .bg_rx(move || mara::tweak!(Color::hex({color_hex})))
        .child(text("{label}").font_size(24.0).bold().color(Color::WHITE))
        .child(text_rx(move || format!("Count: {{}}", count.get())).font_size(18.0).color(Color::WHITE))
        .child(
            button("Add")
                .test_id("add")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        )
        .child(
            text_input(draft)
                .test_id("draft")
                .placeholder("Type here...")
                .width(260.0),
        ){extra_body}
}}

fn main() -> mara::Result<()> {{
{boot}    let mut window = Window::new("E2E")
        .size(640.0, 420.0)
        .system_fonts(false);
    for font in fonts() {{
        window = window.font(font);
    }}
    App::new().window(window, app).run()
}}
"##,
        font = workspace_root()
            .join("assets/test-fonts/InterVariable.ttf")
            .display(),
        mono = workspace_root()
            .join("assets/test-fonts/JetBrainsMono-Regular.ttf")
            .display(),
    )
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
#[ignore]
fn live_reload_end_to_end_under_xvfb() {
    let root = workspace_root();
    let target_dir = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| {
        let name = root.file_name().unwrap().to_str().unwrap();
        format!(
            "{}/.cache/mara-targets/{name}",
            std::env::var("HOME").unwrap()
        )
    });
    let mara_dev_bin = Path::new(&target_dir).join("debug/mara-dev");
    assert!(
        mara_dev_bin.is_file(),
        "build mara-dev first: scripts/cargo build -p mara-dev --bin mara-dev"
    );

    let tmp = TempCrate::new();
    let cargo_toml = format!(
        r#"[workspace]

[package]
name = "e2e-app"
version = "0.1.0"
edition = "2024"

[dependencies]
mara = {{ path = "{}", features = ["dev"] }}

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.dev.package.mara-cpu]
opt-level = 2

[profile.dev.package.mara-text]
opt-level = 1
"#,
        root.join("crates/mara").display()
    );
    std::fs::write(tmp.path().join("Cargo.toml"), cargo_toml).unwrap();
    // Reuse exact dependency versions so the existing target dir stays hot.
    let _ = std::fs::copy(root.join("Cargo.lock"), tmp.path().join("Cargo.lock"));
    let main_rs = tmp.path().join("src/main.rs");
    std::fs::write(&main_rs, app_source("ALPHA", "0x1d4ed8", "", false)).unwrap();

    let shot_dir = std::env::var_os("MARA_DEV_SHOT_DIR").map(PathBuf::from);
    if let Some(dir) = &shot_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    let save = |name: &str, frame: &Frame| {
        if let Some(dir) = &shot_dir {
            frame.save_ppm(&dir.join(format!("{name}.ppm")));
        }
    };

    let xvfb = Xvfb::start("1280x960x24");
    let mut child = Command::new(&mara_dev_bin)
        .args(["run", "--manifest-path"])
        .arg(tmp.path().join("Cargo.toml"))
        .env("DISPLAY", &xvfb.display)
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("MARA_DEV_CARGO", root.join("scripts/cargo"))
        .stderr(Stdio::piped())
        .spawn()
        .expect("start mara-dev");

    let logs = Arc::new(Mutex::new(String::new()));
    let stderr = child.stderr.take().unwrap();
    let logs_clone = logs.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let s = String::from_utf8_lossy(&buf[..n]);
                    eprint!("{s}");
                    logs_clone.lock().unwrap().push_str(&s);
                }
            }
        }
    });
    let _guard = KillOnDrop(child);

    // 1. Initial launch.
    wait_for_log(&logs, "mara-dev: ready", Duration::from_secs(300));
    std::thread::sleep(Duration::from_millis(250));
    let (win1, f1) = wait_for_frame(&xvfb.display, Duration::from_secs(10));
    save("1_initial", &f1);
    let bg1 = f1.pixel(580, 380);
    assert!(bg1[2] > bg1[0] + 80, "expected blue bg, got {bg1:?}");

    // 2. Click "Add" button (x~55, y~120) and type into draft input (x~120, y~175).
    send_click_and_type(
        &xvfb.display,
        win1,
        f1.x as i32 + 56,
        f1.y as i32 + 122,
        None,
    );
    std::thread::sleep(Duration::from_millis(200));
    send_click_and_type(
        &xvfb.display,
        win1,
        f1.x as i32 + 120,
        f1.y as i32 + 178,
        Some("hi"),
    );
    std::thread::sleep(Duration::from_millis(250));
    let (_, f2) = grab_window(&xvfb.display).unwrap();
    save("2_interacted", &f2);
    assert!(
        f2.diff_fraction(&f1) > 0.001,
        "expected pixels to change after click+type"
    );

    // 3. Tweak color without rebuild: blue -> red.
    std::fs::write(&main_rs, app_source("ALPHA", "0xdc2626", "", false)).unwrap();
    wait_for_log(&logs, "mara-dev: tweaked in", Duration::from_secs(15));
    std::thread::sleep(Duration::from_millis(200));
    let (win3, f3) = grab_window(&xvfb.display).unwrap();
    save("3_tweaked", &f3);
    assert_eq!(win3, win1, "tweak must not restart window");
    let bg3 = f3.pixel(580, 380);
    assert!(
        bg3[0] > bg3[2] + 80,
        "expected red bg after tweak, got {bg3:?}"
    );

    // 4. Full rebuild + hot restart: ALPHA -> BETA while keeping state & window geometry.
    std::fs::write(&main_rs, app_source("BETA", "0xdc2626", "", false)).unwrap();
    wait_for_log_count(&logs, "mara-dev: reloaded in", 1, Duration::from_secs(300));
    std::thread::sleep(Duration::from_millis(300));
    let (_, f4) = grab_window(&xvfb.display).unwrap();
    save("4_reloaded", &f4);
    assert_eq!((f4.width, f4.height), (f1.width, f1.height));
    assert_eq!(f4.pixel(580, 380), bg3, "red tweak color kept in source");
    assert!(
        f4.diff_fraction(&f3) > 0.0005,
        "expected ALPHA -> BETA text change to change pixels"
    );

    // 5. Compile error overlay: old window stays alive and panel fits inside window.
    std::fs::write(
        &main_rs,
        app_source("BETA", "0xdc2626", "\n        .child(123_u32)", false),
    )
    .unwrap();
    wait_for_log(&logs, "E0277", Duration::from_secs(300));
    std::thread::sleep(Duration::from_millis(400));
    let (_, f5) = grab_window(&xvfb.display).unwrap();
    save("5_build_error", &f5);
    assert!(
        f5.diff_fraction(&f4) > 0.1,
        "expected error overlay to cover significant area"
    );
    let right_margin = f5.pixel(634, 40);
    assert!(
        right_margin[0] > right_margin[2] + 80,
        "expected overlay right margin to fit inside window, got {right_margin:?}"
    );

    // 6. Crash overlay: candidate panics on boot, old window stays alive.
    std::fs::write(&main_rs, app_source("GAMMA", "0x059669", "", true)).unwrap();
    wait_for_log(&logs, "New build crashed", Duration::from_secs(300));
    std::thread::sleep(Duration::from_millis(400));
    let (_, f6) = grab_window(&xvfb.display).unwrap();
    save("6_crash_overlay", &f6);
    assert!(
        f6.diff_fraction(&f4) > 0.1,
        "expected crash overlay to cover significant area"
    );

    // 7. Recover with green build: overlay clears and state stays.
    std::fs::write(&main_rs, app_source("GAMMA", "0x059669", "", false)).unwrap();
    wait_for_log_count(&logs, "mara-dev: reloaded in", 2, Duration::from_secs(300));
    std::thread::sleep(Duration::from_millis(300));
    let (_, f7) = grab_window(&xvfb.display).unwrap();
    save("7_recovered", &f7);
    let bg7 = f7.pixel(580, 380);
    assert!(
        bg7[1] > bg7[0] + 40,
        "expected green bg after recovery, got {bg7:?}"
    );
}
