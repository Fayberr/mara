//! Popup windows on a private X server: real windows, real input (XTEST), real
//! screen pixels. Skips when there is no `Xvfb`.
//!
//! `MARA_POPUP_DISPLAY=:7` uses a running server instead, for example one with
//! a compositor. `MARA_POPUP_SHOTS=dir` writes screenshots.

#[cfg(all(unix, not(target_os = "macos")))]
fn main() {
    x11::run();
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {}

#[cfg(all(unix, not(target_os = "macos")))]
mod popups_view;

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use mara::prelude::*;
    use std::io::Read;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::shape::{ConnectionExt as _, SK};
    use x11rb::protocol::xproto::{
        AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConfigureWindowAux,
        ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, GrabMode, ImageFormat,
        InputFocus, MapState, PropMode, Rectangle, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
        WindowClass,
    };
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    use super::popups_view::{TITLE, view, with_drags};
    const DESKTOP: [u8; 3] = [40, 110, 140];
    const SECOND: &str = "mara popups test, second window";

    pub fn run() {
        let display = match std::env::var("MARA_POPUP_DISPLAY") {
            Ok(display) => display,
            Err(_) => match start_server() {
                // It ends itself when this process lets go of it: killing it
                // would take the running event loop down with a failure.
                Some((_, display)) => display,
                None => {
                    println!("popups_x11: no Xvfb here, skipped");
                    return;
                }
            },
        };
        // SAFETY: nothing else runs in this process yet.
        unsafe {
            std::env::set_var("DISPLAY", &display);
            std::env::remove_var("WAYLAND_DISPLAY");
        }
        let driver = std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(drive);
            // The event loop has no handle to stop it from here.
            std::process::exit(if outcome.is_ok() { 0 } else { 1 });
        });
        let window = Window::new(TITLE)
            .size(260.0, 150.0)
            .position(300.0, 120.0)
            .reduced_motion(true);
        // Far from where the main window is used, to be closed with its menu
        // open.
        let second = Window::new(SECOND)
            .size(260.0, 150.0)
            .position(700.0, 500.0)
            .reduced_motion(true);
        let app = App::new().window(window, with_drags).window(second, view);
        if let Err(error) = app.run() {
            println!("popups_x11: {error}");
            std::process::exit(1);
        }
        let _ = driver.join();
    }

    /// Presses at `from`, moves to `to` and lets go, both given relative to
    /// the main window, and waits for the drop to reach its handler.
    fn drag(screen: &Screen, from: (i32, i32), to: (i32, i32), title: &str) {
        screen.point(from.0, from.1);
        screen.press_down();
        // The request reaches the loop, which then takes the pointer.
        std::thread::sleep(Duration::from_millis(250));
        screen.point((from.0 + to.0) / 2, (from.1 + to.1) / 2);
        screen.point(to.0, to.1);
        screen.release();
        let wanted = format!("{TITLE}: {title}");
        let start = Instant::now();
        while screen.title(screen.main.id) != wanted {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{wanted}: {:?}",
                screen.title(screen.main.id)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Drags a file from a program of its own onto `target`, at `at` of the
    /// main window, the way XDND does, and waits for its handler.
    fn external_drop(screen: &Screen, target: u32, at: (i32, i32), file: &Path, title: &str) {
        let uri = format!("file://{}\r\n", file.display());
        let conn = &screen.conn;
        let at = (screen.main.x + at.0, screen.main.y + at.1);
        screen.point(230, 130);
        let source = conn.generate_id().unwrap();
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            source,
            screen.root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .unwrap();
        let selection = atom(conn, "XdndSelection");
        let uri_list = atom(conn, "text/uri-list");
        conn.set_selection_owner(source, selection, x11rb::CURRENT_TIME)
            .unwrap();
        conn.grab_pointer(
            false,
            screen.root,
            EventMask::BUTTON_RELEASE,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        )
        .unwrap()
        .reply()
        .unwrap();
        conn.warp_pointer(
            x11rb::NONE,
            screen.root,
            0,
            0,
            0,
            0,
            at.0 as i16,
            at.1 as i16,
        )
        .unwrap();
        let send = |kind: &str, data: [u32; 5]| {
            let message = ClientMessageEvent::new(32, target, atom(conn, kind), data);
            conn.send_event(false, target, EventMask::NO_EVENT, message)
                .unwrap();
            conn.flush().unwrap();
        };
        // Answers the target's request for the files until `done` arrives.
        let serve = |done: &str| {
            let done = atom(conn, done);
            let start = Instant::now();
            loop {
                assert!(start.elapsed() < Duration::from_secs(5), "no answer");
                match conn.poll_for_event().unwrap() {
                    Some(Event::SelectionRequest(ask)) => {
                        conn.change_property8(
                            PropMode::REPLACE,
                            ask.requestor,
                            ask.property,
                            ask.target,
                            uri.as_bytes(),
                        )
                        .unwrap();
                        let notify = SelectionNotifyEvent {
                            response_type: SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: ask.time,
                            requestor: ask.requestor,
                            selection: ask.selection,
                            target: ask.target,
                            property: ask.property,
                        };
                        conn.send_event(false, ask.requestor, EventMask::NO_EVENT, notify)
                            .unwrap();
                        conn.flush().unwrap();
                    }
                    Some(Event::ClientMessage(m)) if m.type_ == done => return,
                    Some(_) => {}
                    None => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        };
        let position = (at.0 as u32) << 16 | at.1 as u32;
        let copy = atom(conn, "XdndActionCopy");
        send("XdndEnter", [source, 5 << 24, uri_list, 0, 0]);
        send("XdndPosition", [source, 0, position, 0, copy]);
        serve("XdndStatus");
        // The files have to reach the target before the drop.
        std::thread::sleep(Duration::from_millis(100));
        send("XdndPosition", [source, 0, position, 0, copy]);
        serve("XdndStatus");
        std::thread::sleep(Duration::from_millis(100));
        send("XdndDrop", [source, 0, 0, 0, 0]);
        serve("XdndFinished");
        conn.ungrab_pointer(x11rb::CURRENT_TIME).unwrap();
        conn.destroy_window(source).unwrap();
        conn.flush().unwrap();
        let wanted = format!("{TITLE}: {title}");
        let start = Instant::now();
        while screen.title(screen.main.id) != wanted {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{wanted}: {:?}",
                screen.title(screen.main.id)
            );
            std::thread::sleep(Duration::from_millis(5));
        }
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

    #[derive(Clone, Copy, Debug)]
    struct Area {
        id: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    struct Screen {
        conn: RustConnection,
        root: u32,
        main: Area,
    }

    impl Screen {
        fn children(&self) -> Vec<u32> {
            self.conn
                .query_tree(self.root)
                .unwrap()
                .reply()
                .unwrap()
                .children
        }

        fn title(&self, window: u32) -> String {
            let reply = self
                .conn
                .get_property(false, window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 64)
                .unwrap()
                .reply();
            reply.map_or_else(
                |_| String::new(),
                |r| String::from_utf8_lossy(&r.value).into_owned(),
            )
        }

        fn area(&self, id: u32) -> Option<Area> {
            let g = self.conn.get_geometry(id).ok()?.reply().ok()?;
            Some(Area {
                id,
                x: g.x.into(),
                y: g.y.into(),
                width: g.width.into(),
                height: g.height.into(),
            })
        }

        /// The popup windows of the main window on screen, bottom first.
        fn popups(&self) -> Vec<Area> {
            self.popups_of(self.main.id)
        }

        fn popups_of(&self, window: u32) -> Vec<Area> {
            self.children()
                .into_iter()
                .filter(|&w| {
                    let Ok(Ok(a)) = self.conn.get_window_attributes(w).map(|c| c.reply()) else {
                        return false;
                    };
                    a.override_redirect && a.map_state == MapState::VIEWABLE
                })
                .filter(|&w| {
                    let owner = self
                        .conn
                        .get_property(false, w, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, 0, 1)
                        .ok()
                        .and_then(|c| c.reply().ok());
                    owner.is_some_and(|r| r.value32().and_then(|mut v| v.next()) == Some(window))
                })
                .filter_map(|w| self.area(w))
                .collect()
        }

        fn pixel(&self, x: i32, y: i32) -> [u8; 3] {
            let image = self
                .conn
                .get_image(
                    ImageFormat::Z_PIXMAP,
                    self.root,
                    x as i16,
                    y as i16,
                    1,
                    1,
                    !0,
                )
                .unwrap()
                .reply()
                .unwrap();
            [image.data[2], image.data[1], image.data[0]]
        }

        /// Whether a compositor blends what windows leave transparent.
        fn composited(&self) -> bool {
            let selection = atom(&self.conn, "_NET_WM_CM_S0");
            let owner = self.conn.get_selection_owner(selection).unwrap();
            owner.reply().unwrap().owner != x11rb::NONE
        }

        /// The desktop shows at a place beside a popup, darkened at most by
        /// the popup's shadow where a compositor draws one.
        fn assert_desktop(&self, x: i32, y: i32, what: &str) {
            let seen = self.pixel(x, y);
            let shade = if self.composited() { 30 } else { 0 };
            assert!(
                (0..3).all(|c| seen[c] <= DESKTOP[c] && DESKTOP[c] - seen[c] <= shade),
                "{what}: {seen:?}"
            );
        }

        /// The raw pixels of a rectangle of the screen.
        fn region(&self, x: i32, y: i32, width: u16, height: u16) -> Vec<u8> {
            self.conn
                .get_image(
                    ImageFormat::Z_PIXMAP,
                    self.root,
                    x as i16,
                    y as i16,
                    width,
                    height,
                    !0,
                )
                .unwrap()
                .reply()
                .unwrap()
                .data
        }

        /// The mapped window with this title, once there is one.
        fn window_titled(&self, title: &str) -> u32 {
            let start = Instant::now();
            loop {
                let found = self.children().into_iter().find(|&w| {
                    self.title(w) == title
                        && self
                            .conn
                            .get_window_attributes(w)
                            .unwrap()
                            .reply()
                            .is_ok_and(|a| a.map_state == MapState::VIEWABLE)
                });
                if let Some(id) = found {
                    return id;
                }
                assert!(start.elapsed() < Duration::from_secs(20), "no {title}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        /// Asks a window to close, as a window manager's close button does.
        fn close(&self, window: u32) {
            let protocols = atom(&self.conn, "WM_PROTOCOLS");
            let delete = atom(&self.conn, "WM_DELETE_WINDOW");
            let data = [delete, x11rb::CURRENT_TIME, 0, 0, 0];
            let message = ClientMessageEvent::new(32, window, protocols, data);
            self.conn
                .send_event(false, window, EventMask::NO_EVENT, message)
                .unwrap()
                .check()
                .unwrap();
        }

        fn shot(&self, name: &str) {
            let Ok(dir) = std::env::var("MARA_POPUP_SHOTS") else {
                return;
            };
            let (width, height) = (700u16, 520u16);
            let image = self
                .conn
                .get_image(ImageFormat::Z_PIXMAP, self.root, 150, 60, width, height, !0)
                .unwrap()
                .reply()
                .unwrap();
            let rgb: Vec<u8> = image
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            let file = std::fs::File::create(format!("{dir}/x11-{name}.png")).unwrap();
            let mut encoder = png::Encoder::new(file, width.into(), height.into());
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&rgb)
                .unwrap();
        }

        fn fake(&self, kind: u8, detail: u8, x: i32, y: i32) {
            self.conn
                .xtest_fake_input(kind, detail, 0, self.root, x as i16, y as i16, 0)
                .unwrap()
                .check()
                .unwrap();
        }

        /// Moves the pointer to a place given relative to the main window.
        fn point(&self, x: i32, y: i32) {
            self.fake(6, 0, self.main.x + x, self.main.y + y);
            std::thread::sleep(Duration::from_millis(60));
        }

        /// The first half of a press, held long enough to be seen.
        fn press_down(&self) {
            self.fake(4, 1, 0, 0);
            std::thread::sleep(Duration::from_millis(30));
        }

        /// The release, which is what opens a menu: timings start here.
        fn release(&self) -> Instant {
            let at = Instant::now();
            self.fake(5, 1, 0, 0);
            at
        }

        fn press(&self) {
            self.press_down();
            self.fake(5, 1, 0, 0);
        }

        fn click(&self, x: i32, y: i32) {
            self.point(x, y);
            self.press();
        }

        fn focus(&self, window: u32) {
            self.conn
                .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)
                .unwrap();
            self.conn.flush().unwrap();
            std::thread::sleep(Duration::from_millis(150));
        }

        fn escape(&self) {
            self.fake(2, 9, 0, 0);
            self.fake(3, 9, 0, 0);
        }

        fn wait_popups(&self, count: usize, what: &str) -> Vec<Area> {
            let start = Instant::now();
            loop {
                let found = self.popups();
                if found.len() == count {
                    // Long enough to be painted.
                    std::thread::sleep(Duration::from_millis(150));
                    return self.popups();
                }
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "{what}: {} popups instead of {count}: {found:?}",
                    found.len()
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn connect() -> Screen {
        let (conn, screen) = x11rb::connect(None).expect("X server");
        let root = conn.setup().roots[screen].root;
        let color = u32::from_be_bytes([0, DESKTOP[0], DESKTOP[1], DESKTOP[2]]);
        let background = ChangeWindowAttributesAux::new().background_pixel(color);
        conn.change_window_attributes(root, &background).unwrap();
        conn.clear_area(false, root, 0, 0, 0, 0).unwrap();
        wallpaper(&conn, screen, color);
        conn.flush().unwrap();
        let none = Area {
            id: 0,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
        Screen {
            conn,
            root,
            main: none,
        }
    }

    /// Names the desktop's color the way a wallpaper setter does, which is
    /// where a compositor looks for it.
    fn wallpaper(conn: &RustConnection, screen: usize, color: u32) {
        let screen = &conn.setup().roots[screen];
        let (root, depth) = (screen.root, screen.root_depth);
        let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);
        let pixmap = conn.generate_id().unwrap();
        conn.create_pixmap(depth, pixmap, root, width, height)
            .unwrap();
        let gc = conn.generate_id().unwrap();
        conn.create_gc(gc, pixmap, &CreateGCAux::new().foreground(color))
            .unwrap();
        let all = Rectangle {
            x: 0,
            y: 0,
            width,
            height,
        };
        conn.poly_fill_rectangle(pixmap, gc, &[all]).unwrap();
        let name = atom(conn, "_XROOTPMAP_ID");
        let kind = u32::from(AtomEnum::PIXMAP);
        let value = pixmap.to_ne_bytes();
        conn.change_property(PropMode::REPLACE, root, name, kind, 32, 1, &value)
            .unwrap();
    }

    fn atom(conn: &RustConnection, name: &str) -> u32 {
        conn.intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    }

    fn drive() {
        let mut screen = connect();
        let main = screen.window_titled(TITLE);
        let second = screen.window_titled(SECOND);
        std::thread::sleep(Duration::from_millis(400));
        screen.main = screen.area(main).expect("geometry");
        let main = screen.main;
        assert_eq!((main.width, main.height), (260, 150));
        assert!(screen.popups().is_empty());
        // What a window manager does; there is none here.
        screen.focus(main.id);
        // Before any popup: asleep, and with the windows and threads that the
        // same moment must show again once every popup is gone.
        let before = (screen.children().len(), threads());
        // No popup yet, so no connection for popups either.
        let connections = sockets();
        assert_asleep("before any popup");

        // The File button is at (20, 20), its menu 5 below it.
        const NEW: i32 = 76;
        const SHARE: i32 = NEW + 4 * 28;
        const DELETE: i32 = SHARE + 37;
        screen.click(40, 36);
        let popups = screen.wait_popups(1, "the menu");
        let menu = popups[0];
        assert_eq!(sockets(), connections + 1, "made on first use");
        screen.shot("menu");
        let focus = screen.conn.get_input_focus().unwrap().reply().unwrap();
        assert_eq!(focus.focus, main.id, "the menu took the focus");
        assert!(menu.y + menu.height > main.y + main.height, "{menu:?}");
        // The menu below the window, and the desktop around it.
        assert_eq!(
            screen.pixel(main.x + 160, main.y + DELETE),
            [255, 255, 255],
            "panel below the window"
        );
        screen.assert_desktop(main.x + 230, main.y + DELETE, "beside the panel");
        screen.assert_desktop(menu.x, menu.y + menu.height - 1, "corner of the surface");

        // A submenu, then an item in it.
        screen.point(60, SHARE);
        let popups = screen.wait_popups(2, "the submenu");
        let sub = popups[1];
        screen.shot("submenu");
        assert!(sub.x > menu.x + 100, "{sub:?} beside {menu:?}");
        screen.point(150, SHARE);
        screen.click(230, SHARE + 28);
        screen.wait_popups(0, "after picking");
        assert_eq!(screen.title(main.id), format!("{TITLE}: email"));

        // An item past the window edge.
        screen.click(40, 36);
        screen.wait_popups(1, "again");
        screen.click(60, DELETE);
        screen.wait_popups(0, "after Delete");
        assert_eq!(screen.title(main.id), format!("{TITLE}: delete"));

        screen.click(40, 36);
        screen.wait_popups(1, "before Escape");
        screen.escape();
        screen.wait_popups(0, "after Escape");

        screen.click(40, 36);
        screen.wait_popups(1, "before a press outside");
        screen.click(240, 20);
        screen.wait_popups(0, "after a press in the window");

        screen.click(40, 36);
        screen.wait_popups(1, "before moving the window");
        let moved = ConfigureWindowAux::new().x(main.x + 90).y(main.y + 30);
        screen.conn.configure_window(main.id, &moved).unwrap();
        screen.conn.flush().unwrap();
        screen.wait_popups(0, "after moving the window");
        screen.main = screen.area(main.id).expect("geometry");
        screen.click(40, 36);
        let after = screen.wait_popups(1, "after moving")[0];
        assert_eq!((after.x - menu.x, after.y - menu.y), (90, 30));

        // Focus goes to another window.
        let other = screen.conn.generate_id().unwrap();
        screen
            .conn
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                other,
                screen.root,
                0,
                0,
                10,
                10,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )
            .unwrap();
        screen.conn.map_window(other).unwrap();
        screen.focus(other);
        screen.wait_popups(0, "after focus left");
        screen.focus(main.id);
        screen.conn.destroy_window(other).unwrap();
        screen.conn.flush().unwrap();

        // A tooltip leaves too, and the pointer passes through it.
        screen.point(40, 84);
        let tip = screen.wait_popups(1, "the tooltip")[0];
        screen.shot("tooltip");
        // The window carries a margin for the shadow. Without a compositor
        // its bounding shape is the box itself: four lines, not folded more.
        if !screen.composited() {
            let seen = screen
                .conn
                .shape_get_rectangles(tip.id, SK::BOUNDING)
                .unwrap()
                .reply()
                .unwrap()
                .rectangles;
            let top = seen.iter().map(|r| i32::from(r.y)).min().unwrap();
            let bottom = seen
                .iter()
                .map(|r| i32::from(r.y) + i32::from(r.height))
                .max()
                .unwrap();
            assert!((55..100).contains(&(bottom - top)), "{}", bottom - top);
        }
        let input = screen
            .conn
            .shape_get_rectangles(tip.id, SK::INPUT)
            .unwrap()
            .reply()
            .unwrap();
        assert!(input.rectangles.is_empty(), "{:?}", input.rectangles);
        screen.point(230, 130);
        screen.wait_popups(0, "after leaving the button");

        // Drags that start or end over a popup, past the window edge.
        screen.click(170, 36);
        let popover = screen.wait_popups(1, "the popover")[0];
        screen.shot("drag");
        assert!(popover.y + popover.height > main.y + main.height);
        let text = || screen.region(screen.main.x + 50, screen.main.y + 130, 140, 30);
        let first_text = text();
        let ink = first_text.as_chunks::<4>().0.iter();
        let ink = ink.filter(|p| p[..3].iter().all(|&c| c < 128)).count();
        assert!(ink > 100, "no text in the popup: {ink}");
        // The popover is at (40, 120): its source and target below the window.
        const SOURCE: (i32, i32) = (80, 196);
        const TARGET: (i32, i32) = (80, 242);
        drag(&screen, SOURCE, TARGET, "popup got popup");
        drag(&screen, (170, 76), TARGET, "popup got window");
        // Not the exact pixel of the first drag: winit reports no motion back
        // to where it last saw the pointer before a grab.
        drag(
            &screen,
            (SOURCE.0 + 6, SOURCE.1),
            (190, 116),
            "window got popup",
        );
        // Files from another program, onto the popup and onto the window. The
        // program holds the pointer, so the window hears of no motion.
        // The file has to exist: winit resolves its path.
        let files = std::env::temp_dir().join(format!("mara-popups-{}", std::process::id()));
        std::fs::create_dir_all(&files).unwrap();
        let file = files.join("dropped.txt");
        std::fs::write(&file, "").unwrap();
        external_drop(&screen, popover.id, TARGET, &file, "popup got dropped.txt");
        external_drop(
            &screen,
            main.id,
            (190, 112),
            &file,
            "window got dropped.txt",
        );
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&files);
        screen.escape();
        screen.wait_popups(0, "after the drags");
        screen.point(230, 130);
        assert_eq!((screen.children().len(), threads()), before, "left behind");
        assert_asleep("after all popups");
        // By now the window has let go of its font database and caches: a new
        // popup draws the same text.
        screen.click(170, 36);
        screen.wait_popups(1, "the popover again");
        let again = screen.region(screen.main.x + 50, screen.main.y + 130, 140, 30);
        assert_eq!(again, first_text, "text after the memory release");
        screen.escape();
        screen.wait_popups(0, "closing it");
        screen.point(230, 130);

        // A window that closes with its menu open takes the menu with it.
        let main_at = screen.main;
        screen.main = screen.area(second).expect("geometry");
        screen.focus(second);
        screen.click(40, 36);
        let start = Instant::now();
        while screen.popups_of(second).is_empty() {
            assert!(start.elapsed() < Duration::from_secs(5), "no menu");
            std::thread::sleep(Duration::from_millis(5));
        }
        let menu = screen.popups_of(second)[0].id;
        screen.close(second);
        let start = Instant::now();
        while screen.children().contains(&second) || screen.children().contains(&menu) {
            assert!(start.elapsed() < Duration::from_secs(5), "windows left");
            std::thread::sleep(Duration::from_millis(10));
        }
        screen.main = main_at;
        screen.focus(main.id);

        // How long opening takes, against a menu that fits its window.
        let popup = median((0..9).map(|_| {
            screen.point(40, 36);
            screen.press_down();
            let start = screen.release();
            while screen.popups().is_empty() {
                assert!(start.elapsed() < Duration::from_secs(5));
            }
            let taken = start.elapsed();
            screen.press();
            screen.wait_popups(0, "closing");
            taken
        }));
        let large = ConfigureWindowAux::new().width(600).height(420);
        screen.conn.configure_window(main.id, &large).unwrap();
        screen.conn.flush().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        screen.main = screen.area(main.id).expect("geometry");
        // Where the menu's first items land.
        let at = (screen.main.x, screen.main.y + NEW - 14);
        let inside = median((0..9).map(|_| {
            screen.point(40, 36);
            let before = screen.region(at.0, at.1, 200, 28);
            screen.press_down();
            let start = screen.release();
            while screen.region(at.0, at.1, 200, 28) == before {
                assert!(start.elapsed() < Duration::from_secs(5));
            }
            let taken = start.elapsed();
            assert!(screen.popups().is_empty(), "it fits now");
            screen.press();
            std::thread::sleep(Duration::from_millis(200));
            taken
        }));
        println!("popups_x11: ok; release to shown: popup {popup:?}, inside the window {inside:?}");
    }

    fn sockets() -> usize {
        std::fs::read_dir("/proc/self/fd").map_or(0, |all| {
            all.filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
                .filter(|to| to.to_string_lossy().starts_with("socket:"))
                .count()
        })
    }

    fn threads() -> usize {
        std::fs::read_dir("/proc/self/task").map_or(0, |all| all.count())
    }

    /// How often the thread that runs the event loop has gone to sleep.
    fn sleeps() -> u64 {
        let path = format!("/proc/self/task/{}/status", std::process::id());
        let status = std::fs::read_to_string(path).unwrap_or_default();
        status
            .lines()
            .find_map(|l| l.strip_prefix("voluntary_ctxt_switches:"))
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or_default()
    }

    /// The event loop does not wake up once while nothing happens. Waits out
    /// the delayed trim of caches first.
    fn assert_asleep(when: &str) {
        std::thread::sleep(Duration::from_millis(2600));
        let start = sleeps();
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(sleeps() - start, 0, "wakeups {when}");
    }

    fn median(times: impl Iterator<Item = Duration>) -> Duration {
        let mut times: Vec<_> = times.collect();
        times.sort();
        times[times.len() / 2]
    }
}
