//! Verifies that closing the last window and queuing a replacement window in the
//! same callback waits for the queued open instead of exiting immediately.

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
            println!("close_then_open_x11: Xvfb unavailable, skipped");
        }
        Err(err) => panic!("could not start Xvfb: {err}"),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn run() {
    use mara_platform::{
        AfterPresentCallback, FramePresented, RunnerHandle, WindowId, WindowOptions,
        run_many_with_after_present,
    };
    use mara_scene::host::{EventResult, Frame, Wakeup, WindowContent};
    use mara_scene::{GlyphKey, GlyphSource, Scene};
    use mara_types::{Color, Size, WindowEvent};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::Instant;

    struct NoGlyphs;
    impl GlyphSource for NoGlyphs {
        fn rasterize(&mut self, _: &GlyphKey) -> Option<mara_scene::GlyphBitmap> {
            None
        }
    }

    struct SolidContent {
        scene: Scene,
        glyphs: NoGlyphs,
        size: (u32, u32),
        frame_no: u32,
        requests: Rc<RefCell<Vec<mara_scene::host::HostRequest>>>,
    }

    impl WindowContent for SolidContent {
        fn handle(&mut self, event: WindowEvent) -> EventResult {
            if let WindowEvent::Resized(size) = event {
                self.size = (size.width.round() as u32, size.height.round() as u32);
            }
            EventResult::default()
        }

        fn frame(&mut self, _: Instant) -> Frame<'_> {
            self.frame_no += 1;
            let color = if self.frame_no == 1 {
                Color::hex(0x224466)
            } else {
                Color::hex(0x446622)
            };
            if self.frame_no == 2 && self.requests.borrow().is_empty() {
                // Close synchronously inside `finish_draw`'s `apply_requests`.
                // `on_after_present` for frame 2 queues the replacement window.
                self.requests
                    .borrow_mut()
                    .push(mara_scene::host::HostRequest::Close);
            }
            self.scene = Scene::new(self.size, color);
            Frame {
                scene: &self.scene,
                glyphs: &mut self.glyphs,
            }
        }

        fn take_requests(&mut self) -> Vec<mara_scene::host::HostRequest> {
            std::mem::take(&mut *self.requests.borrow_mut())
        }

        fn set_waker(&mut self, _: Arc<dyn Fn() + Send + Sync>) {}

        fn next_wakeup(&self) -> Wakeup {
            Wakeup::Idle
        }
    }

    let handle_slot = Rc::new(RefCell::new(None::<RunnerHandle>));
    let first_id = Rc::new(Cell::new(None::<WindowId>));
    let _first_requests = Rc::new(RefCell::new(Vec::<mara_scene::host::HostRequest>::new()));
    let second_presented = Rc::new(Cell::new(false));
    let swapped = Rc::new(Cell::new(false));

    let first_after = AfterPresentCallback::new({
        let handle_slot = handle_slot.clone();
        let first_id = first_id.clone();
        let second_presented = second_presented.clone();
        let swapped = swapped.clone();
        move |frame: FramePresented| {
            let handle = handle_slot
                .borrow()
                .clone()
                .expect("runner handle");
            // Frame 1 runs inside `resumed`, which flushes opens right after creating the window.
            // Trigger a second frame so close-then-open runs during `about_to_wait`.
            if frame.frame_number == 1 {
                let _ = handle.thread_handle().request_redraw(frame.window_id);
                return;
            }
            if swapped.replace(true) {
                return;
            }
            let _ = first_id.get().expect("first window id");
            // Frame 2 already set `close_requested = true` via HostRequest::Close.
            // Queue the replacement window from this callback; `about_to_wait` must not exit.

            let second_after = AfterPresentCallback::new({
                let handle = handle.clone();
                let second_presented = second_presented.clone();
                move |frame: FramePresented| {
                    second_presented.set(true);
                    let _ = handle.close_window(frame.window_id);
                }
            });
            handle
                .open_window_with_after_present(
                    WindowOptions::new("second", Size::new(120.0, 80.0)),
                    Some(second_after),
                    |_| {
                        Box::new(SolidContent {
                            scene: Scene::new((120, 80), Color::BLACK),
                            glyphs: NoGlyphs,
                            size: (120, 80),
                            frame_no: 0,
                            requests: Rc::new(RefCell::new(Vec::new())),
                        })
                    },
                )
                .expect("queue second window");
        }
    });

    run_many_with_after_present([(
        (
            WindowOptions::new("first", Size::new(120.0, 80.0)),
            Box::new({
                let handle_slot = handle_slot.clone();
                let first_id = first_id.clone();
                let first_requests = _first_requests.clone();
                move |id, handle| {
                    first_id.set(Some(id));
                    handle_slot.borrow_mut().replace(handle);
                    Box::new(SolidContent {
                        scene: Scene::new((120, 80), Color::BLACK),
                        glyphs: NoGlyphs,
                        size: (120, 80),
                        frame_no: 0,
                        requests: first_requests,
                    }) as Box<dyn WindowContent>
                }
            })
                as Box<dyn FnOnce(WindowId, RunnerHandle) -> Box<dyn WindowContent>>,
        ),
        Some(first_after),
    )])
    .expect("run event loop");

    assert!(
        second_presented.get(),
        "event loop exited before queued replacement window presented"
    );
    println!("close_then_open_x11: replacement window opened and presented before exit");
}
