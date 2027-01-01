//! A program that enters and exits fullscreen hears reactive `WindowEvent::Fullscreen` updates,
//! even without a window manager to reply with `_NET_WM_STATE_FULLSCREEN`.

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
            println!("fullscreen_x11: Xvfb unavailable, skipped");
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
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    struct NoGlyphs;
    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
            None
        }
    }

    struct Content {
        scene: Scene,
        glyphs: NoGlyphs,
        heard: Rc<RefCell<Vec<bool>>>,
        requests: Vec<HostRequest>,
        step: u8,
        end: Instant,
    }

    impl WindowContent for Content {
        fn handle(&mut self, event: WindowEvent) -> EventResult {
            if let WindowEvent::Fullscreen(fullscreen) = event {
                self.heard.borrow_mut().push(fullscreen);
                if fullscreen {
                    self.requests.push(HostRequest::SetFullscreen(false));
                } else {
                    self.requests.push(HostRequest::Close);
                }
            }
            EventResult::default()
        }
        fn frame(&mut self, now: Instant) -> Frame<'_> {
            if self.step == 0 {
                self.step = 1;
                self.requests.push(HostRequest::SetFullscreen(true));
            } else if now >= self.end {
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
            Wakeup::At(self.end)
        }
    }

    let heard = Rc::new(RefCell::new(Vec::new()));
    let content = {
        let heard = heard.clone();
        move |_: WindowId, _: RunnerHandle| {
            Box::new(Content {
                scene: Scene::new((120, 80), Color::BLACK),
                glyphs: NoGlyphs,
                heard,
                requests: Vec::new(),
                step: 0,
                end: Instant::now() + Duration::from_secs(5),
            }) as Box<dyn WindowContent>
        }
    };
    run_many_with_after_present([(
        (
            WindowOptions::new("fullscreen", Size::new(120.0, 80.0)),
            Box::new(content) as Box<dyn FnOnce(WindowId, RunnerHandle) -> Box<dyn WindowContent>>,
        ),
        None,
    )])
    .expect("run event loop");
    assert_eq!(*heard.borrow(), [true, false]);
    println!("fullscreen_x11: the window heard fullscreen enter and exit");
}
