//! Pictures as the mouse pointer on a private X server: what the server shows, pixel by pixel,
//! at several scales. Skips when there is no `Xvfb`.

#[cfg(all(unix, not(target_os = "macos")))]
fn main() {
    use std::process::Command;
    if let Some(scale) = std::env::args().nth(1) {
        if let Some(scale) = scale.strip_prefix("--at=") {
            x11::run(scale.parse().expect("a scale"));
        }
        return;
    }
    let runs = ["1", "1.25", "2"].map(|scale| {
        let run = Command::new("xvfb-run")
            .args(["-a", "-s", "-screen 0 800x600x24"])
            .arg(std::env::current_exe().expect("test executable"))
            .arg(format!("--at={scale}"))
            .env("WINIT_X11_SCALE_FACTOR", scale)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .spawn();
        (scale, run)
    });
    for (scale, run) in runs {
        match run {
            Ok(mut child) => {
                let status = child.wait().expect("the test at this scale");
                assert!(status.success(), "at {scale}: {status}");
                println!("cursor_x11: scale {scale} passed");
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                println!("cursor_x11: no Xvfb here, skipped");
                return;
            }
            Err(error) => panic!("could not start Xvfb: {error}"),
        }
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {}

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use mara::prelude::*;
    use mara::ui::{CursorPicture, Overlay, overlay};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes::ConnectionExt as _;
    use x11rb::protocol::xproto::{
        BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt as _, InputFocus,
    };
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    const TITLE: &str = "mara pointer test";

    /// `side` pixels of one color, half see-through in the lower half.
    fn plain(side: u32, rgb: [u8; 3]) -> Image {
        let pixel = |i: u32| {
            let alpha = if i / side < side / 2 { 255 } else { 128 };
            [rgb[0], rgb[1], rgb[2], alpha]
        };
        let rgba: Vec<u8> = (0..side * side).flat_map(pixel).collect();
        Image::from_straight_rgba8(side, side, &rgba).expect("an image")
    }

    /// Red for scale 1, green for 1.25, blue for 2.
    fn brush() -> CursorPicture {
        CursorPicture::new(plain(20, [255, 0, 0]), (4.0, 8.0))
            .for_scale(1.25, plain(25, [0, 255, 0]))
            .for_scale(2.0, plain(40, [0, 0, 255]))
            .or(CursorIcon::Crosshair)
    }

    /// Four boxes of 40 by 40: the brush, one picture after another, one too large to show, and
    /// one that opens a popup below the window.
    fn view(cx: Scope) -> Element {
        let second = cx.signal(false);
        let open = cx.signal(false);
        let (one, two) = (plain(16, [255, 255, 0]), plain(16, [0, 255, 255]));
        let tile = || row().size(40.0);
        let below = Overlay::at(Point::new(120.0, 45.0)).dismiss_on_outside_press(false);
        let changing = move || {
            let image = if second.get() { &two } else { &one };
            CursorPicture::new(image.clone(), (0.0, 0.0))
        };
        row()
            .child(tile().cursor(brush()))
            .child(
                tile()
                    .cursor_rx(changing)
                    .on_click(move || second.set(true)),
            )
            .child(tile().cursor(
                CursorPicture::new(plain(600, [9; 3]), (0.0, 0.0)).or(CursorIcon::Crosshair),
            ))
            .child(
                tile()
                    .on_click(move || open.set(true))
                    .child(overlay(open, below, |_| {
                        column()
                            .size(70.0)
                            .bg(Color::WHITE)
                            .cursor(CursorPicture::new(plain(12, [255, 0, 255]), (6.0, 6.0)))
                    })),
            )
            .child(tile())
    }

    pub fn run(scale: f32) {
        let driver = std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(|| drive(scale));
            // The event loop has no handle to stop it from here.
            std::process::exit(if outcome.is_ok() { 0 } else { 1 });
        });
        let window = Window::new(TITLE)
            .size(200.0, 40.0)
            .position(40.0, 40.0)
            .decorations(Decorations::Custom)
            .reduced_motion(true);
        App::new().window(window, view).run().expect("the window");
        let _ = driver.join();
    }

    #[derive(Debug, PartialEq)]
    struct Shown {
        size: (u16, u16),
        hot: (u16, u16),
        /// In the middle of the upper and of the lower half.
        pixels: [u32; 2],
    }

    struct Screen {
        conn: RustConnection,
        root: u32,
        origin: (i16, i16),
        scale: f32,
    }

    impl Screen {
        fn open(scale: f32) -> Screen {
            let (conn, number) = x11rb::connect(None).expect("the server");
            let root = conn.setup().roots[number].root;
            conn.xfixes_query_version(5, 0)
                .expect("sent")
                .reply()
                .expect("XFixes");
            let start = Instant::now();
            loop {
                let tree = conn
                    .query_tree(root)
                    .expect("sent")
                    .reply()
                    .expect("windows");
                for id in tree.children {
                    let title = conn
                        .get_property(false, id, 39u32, 31u32, 0, 64)
                        .expect("sent")
                        .reply();
                    let Ok(at) = conn.get_geometry(id).expect("sent").reply() else {
                        continue;
                    };
                    let shown = conn.get_window_attributes(id).expect("sent").reply();
                    if title.is_ok_and(|t| t.value == TITLE.as_bytes())
                        && shown.is_ok_and(|a| u8::from(a.map_state) == 2)
                    {
                        // Without a window manager nothing is around it.
                        let origin = (at.x, at.y);
                        // Nor does anybody give it the keyboard, which popups close without.
                        conn.set_input_focus(InputFocus::PARENT, id, 0u32)
                            .expect("sent");
                        return Screen {
                            conn,
                            root,
                            origin,
                            scale,
                        };
                    }
                }
                assert!(start.elapsed() < Duration::from_secs(20), "no window");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn send(&self, kind: u8, detail: u8, at: (f32, f32)) {
            let x = self.origin.0 + (at.0 * self.scale) as i16;
            let y = self.origin.1 + (at.1 * self.scale) as i16;
            self.conn
                .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)
                .expect("sent");
            self.conn.flush().expect("flushed");
        }

        fn point(&self, x: f32, y: f32) {
            self.send(6, 0, (x - 2.0, y));
            self.send(6, 0, (x, y));
        }

        fn click(&self, x: f32, y: f32) {
            self.point(x, y);
            self.send(BUTTON_PRESS_EVENT, 1, (x, y));
            self.send(BUTTON_RELEASE_EVENT, 1, (x, y));
        }

        fn shown(&self) -> Shown {
            let image = self
                .conn
                .xfixes_get_cursor_image()
                .expect("sent")
                .reply()
                .expect("the pointer");
            let (width, height) = (usize::from(image.width), usize::from(image.height));
            let pixel = |y: usize| image.cursor_image[y * width + width / 2];
            Shown {
                size: (image.width, image.height),
                hot: (image.xhot, image.yhot),
                pixels: [pixel(height / 4), pixel(height * 3 / 4)],
            }
        }

        /// Waits until the pointer is as said.
        fn expect(&self, what: &str, want: impl Fn(&Shown) -> bool) -> Shown {
            let start = Instant::now();
            loop {
                let shown = self.shown();
                if want(&shown) {
                    return shown;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "{what}: the server shows {shown:x?}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    fn drive(scale: f32) {
        let screen = Screen::open(scale);
        let px = |logical: f32| (logical * scale).round() as u16;
        let (solid, faint) = match scale {
            1.0 => (0xffff_0000, 0x8080_0000),
            1.25 => (0xff00_ff00, 0x8000_8000),
            _ => (0xff00_00ff, 0x8000_0080),
        };
        let brush = Shown {
            size: (px(20.0), px(20.0)),
            hot: (px(4.0), px(8.0)),
            pixels: [solid, faint],
        };
        screen.point(20.0, 20.0);
        screen.expect("the brush", |s| *s == brush);
        screen.point(180.0, 20.0);
        // One of the system's shapes, which are not one plain color.
        let usual = screen.expect("the usual pointer", |s| s.pixels[0] != solid);
        screen.point(20.0, 20.0);
        screen.expect("the brush from the cache", |s| *s == brush);

        screen.point(60.0, 20.0);
        screen.expect("yellow", |s| s.pixels[0] == 0xffff_ff00);
        screen.click(60.0, 20.0);
        screen.expect("cyan while the pointer rests", |s| {
            s.pixels[0] == 0xff00_ffff
        });

        screen.point(100.0, 20.0);
        let named = screen.expect("a named pointer", |s| s.pixels[0] != 0xff00_ffff);
        assert!(named.size.0 < 300, "{named:?} is the picture");
        assert_ne!(named, usual, "the crosshair, not the arrow");

        screen.click(140.0, 20.0);
        std::thread::sleep(Duration::from_millis(300));
        screen.point(150.0, 70.0);
        let popup = screen.expect("the picture over a popup", |s| s.pixels[0] == 0xffff_00ff);
        assert_eq!(popup.hot, (px(6.0), px(6.0)));
    }
}
