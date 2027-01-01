//! Verifies that `WM_DELETE_WINDOW` keeps an X11 window open when content sets `prevent_close`,
//! and closes cleanly when allowed.

#[cfg(target_os = "linux")]
fn main() {
    if std::env::var_os("MARA_UNDER_XVFB").is_some() {
        run();
        return;
    }
    let result = std::process::Command::new("xvfb-run")
        .arg("-a")
        .arg(std::env::current_exe().expect("test executable"))
        .env("MARA_UNDER_XVFB", "1")
        .env_remove("MARA_RENDER_MODE")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .status();
    match result {
        Ok(status) => assert!(status.success(), "Xvfb child failed: {status}"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            println!("close_x11: Xvfb unavailable, skipped");
        }
        Err(err) => panic!("could not start Xvfb: {err}"),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn run() {
    use mara_platform::{RunnerHandle, WindowId, WindowOptions, run_many_with_after_present};
    use mara_scene::host::{EventResult, Frame, HostRequest, Wakeup, WindowContent};
    use mara_scene::{GlyphBitmap, GlyphKey, GlyphSource, Scene};
    use mara_types::{Color, Size, WindowEvent};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask};

    struct NoGlyphs;
    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
            None
        }
    }

    struct Content {
        scene: Scene,
        glyphs: NoGlyphs,
        frames: u32,
        ready: Arc<AtomicBool>,
        close_events: Arc<AtomicU32>,
        timed_out: Arc<AtomicBool>,
        requests: Vec<HostRequest>,
        second_frame: Instant,
        end: Instant,
    }

    impl WindowContent for Content {
        fn handle(&mut self, event: WindowEvent) -> EventResult {
            if matches!(event, WindowEvent::CloseRequested) {
                let count = self.close_events.fetch_add(1, Ordering::SeqCst) + 1;
                // First close request is prevented; second is allowed.
                return EventResult {
                    handled: true,
                    redraw: false,
                    prevent_close: count == 1,
                };
            }
            EventResult::default()
        }
        fn frame(&mut self, now: Instant) -> Frame<'_> {
            self.frames += 1;
            // The first frame runs inside `create_window` before the window is inserted
            // into `App::windows`. Signal ready on the second frame once the loop is live.
            if self.frames >= 2 {
                self.ready.store(true, Ordering::SeqCst);
            }
            if now >= self.end {
                self.timed_out.store(true, Ordering::SeqCst);
                self.requests.push(HostRequest::Close);
            }
            Frame {
                scene: &self.scene,
                glyphs: &mut self.glyphs,
            }
        }
        fn take_requests(&mut self) -> Vec<HostRequest> {
            std::mem::take(&mut self.requests)
        }
        fn set_waker(&mut self, _: Arc<dyn Fn() + Send + Sync>) {}
        fn next_wakeup(&self) -> Wakeup {
            if self.frames < 2 {
                Wakeup::At(self.second_frame)
            } else {
                Wakeup::At(self.end)
            }
        }
    }

    fn send_wm_delete_window(title: &str, ready: Arc<AtomicBool>, close_events: Arc<AtomicU32>) {
        while !ready.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let (conn, screen_num) = x11rb::connect(None).expect("connect X11");
        let root = conn.setup().roots[screen_num].root;
        let wm_protocols = conn
            .intern_atom(false, b"WM_PROTOCOLS")
            .expect("intern WM_PROTOCOLS")
            .reply()
            .expect("reply")
            .atom;
        let wm_delete = conn
            .intern_atom(false, b"WM_DELETE_WINDOW")
            .expect("intern WM_DELETE_WINDOW")
            .reply()
            .expect("reply")
            .atom;
        let wm_name = conn
            .intern_atom(false, b"WM_NAME")
            .expect("intern WM_NAME")
            .reply()
            .expect("reply")
            .atom;

        let target = loop {
            let tree = conn
                .query_tree(root)
                .expect("query tree")
                .reply()
                .expect("reply");
            let found = tree.children.into_iter().find(|&win| {
                let prop = conn
                    .get_property(false, win, wm_name, AtomEnum::STRING, 0, 64)
                    .ok()
                    .and_then(|c| c.reply().ok());
                prop.is_some_and(|p| p.value == title.as_bytes())
            });
            if let Some(win) = found {
                break win;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let send = || {
            let msg = ClientMessageEvent::new(32, target, wm_protocols, [wm_delete, 0, 0, 0, 0]);
            conn.send_event(false, target, EventMask::NO_EVENT, msg)
                .expect("send WM_DELETE_WINDOW")
                .check()
                .expect("X server rejected WM_DELETE_WINDOW");
            conn.flush().expect("flush");
        };

        // First request must be prevented and keep the window open.
        send();
        let deadline = Instant::now() + Duration::from_secs(3);
        while close_events.load(Ordering::SeqCst) < 1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            close_events.load(Ordering::SeqCst),
            1,
            "first WM_DELETE_WINDOW was not delivered"
        );
        std::thread::sleep(Duration::from_millis(120));
        // Second request is allowed and closes the window. Sync so the X server
        // processes the request before this connection closes.
        send();
        let _ = conn.get_input_focus().expect("sync").reply();
    }

    let ready = Arc::new(AtomicBool::new(false));
    let close_events = Arc::new(AtomicU32::new(0));
    let timed_out = Arc::new(AtomicBool::new(false));
    let title = "mara-close-guard-test";
    let sender = {
        let ready = Arc::clone(&ready);
        let close_events = Arc::clone(&close_events);
        std::thread::spawn(move || send_wm_delete_window(title, ready, close_events))
    };
    let content = {
        let ready = Arc::clone(&ready);
        let close_events = Arc::clone(&close_events);
        let timed_out = Arc::clone(&timed_out);
        move |_: WindowId, _: RunnerHandle| {
            Box::new(Content {
                scene: Scene::new((120, 80), Color::BLACK),
                glyphs: NoGlyphs,
                frames: 0,
                ready,
                close_events,
                timed_out,
                requests: Vec::new(),
                second_frame: Instant::now() + Duration::from_millis(20),
                end: Instant::now() + Duration::from_secs(5),
            }) as Box<dyn WindowContent>
        }
    };
    run_many_with_after_present([(
        (
            WindowOptions::new(title, Size::new(120.0, 80.0)),
            Box::new(content) as Box<dyn FnOnce(WindowId, RunnerHandle) -> Box<dyn WindowContent>>,
        ),
        None,
    )])
    .expect("run event loop");
    sender.join().expect("sender thread");
    assert!(!timed_out.load(Ordering::SeqCst), "close_x11 timed out");
    assert_eq!(close_events.load(Ordering::SeqCst), 2);
    println!("close_x11: first close prevented, second close exited");
}
