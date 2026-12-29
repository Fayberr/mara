//! A window whose scale changes, on a private X server: the test is the
//! XSETTINGS daemon and announces a new `Xft/DPI`, which winit passes on to
//! the window the way it does a move to another monitor. Skips when there is
//! no `Xvfb`. `MARA_MONITOR_DISPLAY=:7` uses a running server instead, and
//! `MARA_MONITOR_SHOTS=dir` writes screenshots.
//!
//! Xvfb has one monitor, so crossing a border between two is not covered here.

#[cfg(all(unix, not(target_os = "macos")))]
fn main() {
    x11::run();
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {}

#[cfg(all(unix, not(target_os = "macos")))]
#[allow(dead_code, reason = "the popup tests use the rest")]
mod popups_view;

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use mara::prelude::*;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::shape::ConnectionExt as _;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt as _, CreateWindowAux, ImageFormat, InputFocus, MapState, PropMode,
        WindowClass,
    };
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    const TITLE: &str = "mara monitors";
    const TWIN: &str = "mara monitors, opened afterwards";

    /// The popup test's window, telling its logical size and scale.
    fn reporting(cx: Scope, title: &'static str) -> Element {
        let window = use_window();
        cx.effect(move || {
            let size = window.size().get();
            let scale = window.scale_factor().get();
            window.set_title(format!(
                "{title}: {:.0}x{:.0}@{scale}",
                size.width, size.height
            ));
        });
        super::popups_view::view(cx)
    }

    /// The main window, which opens its twin once it is at scale 1.5.
    fn main_view(cx: Scope) -> Element {
        let scale = use_window().scale_factor();
        let opened = std::cell::Cell::new(false);
        cx.effect(move || {
            if scale.get() == 1.5 && !opened.replace(true) {
                let twin = Window::new(TWIN)
                    .size(260.0, 150.0)
                    .position(20.0, 280.0)
                    .reduced_motion(true);
                mara::open_window(twin, |cx| reporting(cx, TWIN)).expect("a second window");
            }
        });
        reporting(cx, TITLE)
    }

    pub fn run() {
        let display = match std::env::var("MARA_MONITOR_DISPLAY") {
            Ok(display) => display,
            Err(_) => match start_server() {
                // It ends itself when this process lets go of it.
                Some((_, display)) => display,
                None => {
                    println!("monitors_x11: no Xvfb here, skipped");
                    return;
                }
            },
        };
        // SAFETY: nothing else runs in this process yet.
        unsafe {
            std::env::set_var("DISPLAY", &display);
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WINIT_X11_SCALE_FACTOR");
        }
        let (conn, number) = x11rb::connect(None).expect("the server");
        let root = conn.setup().roots[number].root;
        // Before the app connects: winit watches whoever owns this then.
        let daemon = become_settings_daemon(&conn, root, number);
        let driver = std::thread::spawn(move || {
            let screen = Screen { conn, root, daemon };
            let outcome = std::panic::catch_unwind(|| drive(&screen));
            // The event loop has no handle to stop it from here.
            std::process::exit(if outcome.is_ok() { 0 } else { 1 });
        });
        let window = Window::new(TITLE)
            .size(260.0, 150.0)
            .position(300.0, 20.0)
            .reduced_motion(true);
        if let Err(error) = App::new().window(window, main_view).run() {
            println!("monitors_x11: {error}");
            std::process::exit(1);
        }
        let _ = driver.join();
    }

    fn drive(screen: &Screen) {
        let main = screen.wait_for(&format!("{TITLE}: 260x150@1"));
        screen.wait_size(main, (260, 150));

        screen.set_scale(144);
        screen.wait_for(&format!("{TITLE}: 260x150@1.5"));
        screen.wait_size(main, (390, 225));
        println!("monitors_x11: passed: 150% keeps the logical size");

        // The window that lived through the change paints exactly what one
        // opened at this scale paints.
        let twin = screen.wait_for(&format!("{TWIN}: 260x150@1.5"));
        screen.wait_size(twin, (390, 225));
        let start = Instant::now();
        while screen.picture(main) != screen.picture(twin) {
            if start.elapsed() > Duration::from_secs(5) {
                screen.shot("scaled");
                panic!("the rescaled window paints differently from a new one");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        screen.shot("scaled");
        println!("monitors_x11: passed: same pixels as a window opened at 150%");

        // Its menu opens at the new scale, under the button.
        let large = screen.open_menu(main);
        screen.shot("menu");
        screen.escape();

        // Back and forth, through scales that do not divide evenly: the size
        // must not creep.
        for (dpi, scale, size) in [
            (96, "1", (260, 150)),
            (120, "1.25", (325, 188)),
            (96, "1", (260, 150)),
            (168, "1.75", (455, 263)),
            (120, "1.25", (325, 188)),
            (192, "2", (520, 300)),
            (96, "1", (260, 150)),
        ] {
            screen.set_scale(dpi);
            screen.wait_for(&format!("{TITLE}: 260x150@{scale}"));
            screen.wait_size(main, size);
        }
        println!("monitors_x11: passed: seven changes, no drift");

        // The same menu at 100% is two thirds of it in size and place.
        let small = screen.open_menu(main);
        screen.escape();
        let pairs = [
            (large.0, small.0),
            (large.1, small.1),
            (large.2, small.2),
            (large.3, small.3),
        ];
        for (at_150, at_100) in pairs {
            assert!(
                (at_150 * 2 - at_100 * 3).abs() <= 6,
                "{large:?} at 150%, {small:?} at 100%"
            );
        }
        assert!(large.1 > 60, "below the button: {large:?}");
        println!("monitors_x11: passed: the menu scales, {large:?} and {small:?}");
        println!("monitors_x11: ok");
    }

    fn atom(conn: &RustConnection, name: &str) -> u32 {
        let cookie = conn.intern_atom(false, name.as_bytes()).expect("intern");
        cookie.reply().expect("atom").atom
    }

    /// Takes over `_XSETTINGS_S<screen>`, saying the DPI is 96.
    fn become_settings_daemon(conn: &RustConnection, root: u32, screen: usize) -> u32 {
        let window = conn.generate_id().expect("id");
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .expect("the daemon's window");
        set_dpi(conn, window, 96);
        let selection = atom(conn, &format!("_XSETTINGS_S{screen}"));
        conn.set_selection_owner(window, selection, x11rb::CURRENT_TIME)
            .expect("own the settings");
        conn.flush().expect("flush");
        window
    }

    /// One integer setting, `Xft/DPI`, in the XSETTINGS wire format.
    fn set_dpi(conn: &RustConnection, daemon: u32, dpi: i32) {
        const NAME: &[u8] = b"Xft/DPI";
        // Least significant byte first, then the serial and how many follow.
        let mut data = vec![0_u8, 0, 0, 0];
        data.extend(u32::try_from(dpi).unwrap_or(0).to_le_bytes());
        data.extend(1_u32.to_le_bytes());
        // An integer: type, padding, name, its last change and the value.
        data.extend([0, 0]);
        data.extend((NAME.len() as u16).to_le_bytes());
        data.extend(NAME);
        data.resize(data.len().next_multiple_of(4), 0);
        data.extend(u32::try_from(dpi).unwrap_or(0).to_le_bytes());
        data.extend((dpi * 1024).to_le_bytes());
        let settings = atom(conn, "_XSETTINGS_SETTINGS");
        conn.change_property8(PropMode::REPLACE, daemon, settings, settings, &data)
            .expect("set the settings");
        conn.flush().expect("flush");
    }

    fn start_server() -> Option<(Child, String)> {
        let mut child = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1024x768x24"])
            .arg("-terminate")
            .args(["-nolisten", "tcp"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut number = Vec::new();
        let out = child.stdout.as_mut()?;
        let mut byte = [0];
        while out.read(&mut byte).ok()? == 1 && byte[0] != b'\n' {
            number.push(byte[0]);
        }
        let number = String::from_utf8(number).ok()?;
        Some((child, format!(":{number}")))
    }

    struct Screen {
        conn: RustConnection,
        root: u32,
        daemon: u32,
    }

    impl Screen {
        fn set_scale(&self, dpi: i32) {
            set_dpi(&self.conn, self.daemon, dpi);
        }

        /// The mapped top level windows.
        fn windows(&self) -> Vec<u32> {
            let tree = self.conn.query_tree(self.root).unwrap().reply().unwrap();
            tree.children
                .into_iter()
                .filter(|&w| {
                    self.conn
                        .get_window_attributes(w)
                        .unwrap()
                        .reply()
                        .is_ok_and(|a| a.map_state == MapState::VIEWABLE)
                })
                .collect()
        }

        fn title(&self, window: u32) -> String {
            self.conn
                .get_property(false, window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 64)
                .unwrap()
                .reply()
                .map(|r| String::from_utf8_lossy(&r.value).into_owned())
                .unwrap_or_default()
        }

        fn wait_for(&self, title: &str) -> u32 {
            let start = Instant::now();
            loop {
                if let Some(id) = self.windows().into_iter().find(|&w| self.title(w) == title) {
                    return id;
                }
                let seen: Vec<String> = self.windows().iter().map(|&w| self.title(w)).collect();
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "no {title} among {seen:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn wait_new(&self, before: &[u32]) -> u32 {
            let start = Instant::now();
            loop {
                if let Some(id) = self.windows().into_iter().find(|w| !before.contains(w)) {
                    // Mapped, then painted.
                    std::thread::sleep(Duration::from_millis(200));
                    return id;
                }
                assert!(start.elapsed() < Duration::from_secs(5), "no popup");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        /// Clicks the File button and returns what shows of its menu,
        /// relative to the window: the popup window itself is wider by the
        /// room for a shadow, which is clipped off without a compositor.
        fn open_menu(&self, main: u32) -> (i32, i32, i32, i32) {
            // A window without the focus keeps its overlays inside.
            self.focus(main);
            let before = self.windows();
            let (x, y, width, _) = self.geometry(main);
            // The button is 20 logical pixels in from the corner.
            let in_button = |edge: i32| edge + 30 * width / 260;
            self.click(in_button(x), in_button(y));
            let menu = self.wait_new(&before);
            let (menu_x, menu_y, _, _) = self.geometry(menu);
            let shape = self
                .conn
                .shape_query_extents(menu)
                .unwrap()
                .reply()
                .unwrap();
            (
                menu_x + i32::from(shape.bounding_shape_extents_x) - x,
                menu_y + i32::from(shape.bounding_shape_extents_y) - y,
                shape.bounding_shape_extents_width.into(),
                shape.bounding_shape_extents_height.into(),
            )
        }

        fn geometry(&self, window: u32) -> (i32, i32, i32, i32) {
            let g = self.conn.get_geometry(window).unwrap().reply().unwrap();
            (g.x.into(), g.y.into(), g.width.into(), g.height.into())
        }

        fn wait_size(&self, window: u32, wanted: (i32, i32)) {
            let start = Instant::now();
            loop {
                let (_, _, width, height) = self.geometry(window);
                if (width, height) == wanted {
                    // And it stays: a loop of resizes would show here.
                    std::thread::sleep(Duration::from_millis(150));
                    let (_, _, width, height) = self.geometry(window);
                    assert_eq!((width, height), wanted, "changed again");
                    return;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "{width}x{height}, not {wanted:?}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn image(&self, x: i32, y: i32, width: i32, height: i32) -> Vec<u8> {
            self.conn
                .get_image(
                    ImageFormat::Z_PIXMAP,
                    self.root,
                    x as i16,
                    y as i16,
                    width as u16,
                    height as u16,
                    !0,
                )
                .unwrap()
                .reply()
                .unwrap()
                .data
        }

        fn picture(&self, window: u32) -> Vec<u8> {
            let (x, y, width, height) = self.geometry(window);
            self.image(x, y, width, height)
        }

        fn shot(&self, name: &str) {
            let Ok(dir) = std::env::var("MARA_MONITOR_SHOTS") else {
                return;
            };
            let rgb: Vec<u8> = self
                .image(0, 0, 1024, 768)
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            let file = std::fs::File::create(format!("{dir}/x11-{name}.png")).unwrap();
            let mut encoder = png::Encoder::new(file, 1024, 768);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&rgb)
                .unwrap();
        }

        fn focus(&self, window: u32) {
            self.conn
                .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)
                .unwrap();
            self.conn.flush().unwrap();
            std::thread::sleep(Duration::from_millis(150));
        }

        fn fake(&self, kind: u8, detail: u8, x: i32, y: i32) {
            self.conn
                .xtest_fake_input(kind, detail, 0, self.root, x as i16, y as i16, 0)
                .unwrap()
                .check()
                .unwrap();
        }

        fn click(&self, x: i32, y: i32) {
            self.fake(6, 0, x, y);
            std::thread::sleep(Duration::from_millis(60));
            self.fake(4, 1, 0, 0);
            std::thread::sleep(Duration::from_millis(30));
            self.fake(5, 1, 0, 0);
        }

        fn escape(&self) {
            self.fake(2, 9, 0, 0);
            self.fake(3, 9, 0, 0);
        }
    }
}
