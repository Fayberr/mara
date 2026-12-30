//! A real UI-thread callback driving a signal on a private X server.

#[cfg(target_os = "linux")]
fn main() {
    if std::env::args_os().any(|arg| arg == "--under-xvfb") {
        run();
        return;
    }

    let result = std::process::Command::new("xvfb-run")
        .arg("-a")
        .arg(std::env::current_exe().expect("test executable"))
        .arg("--under-xvfb")
        .env_remove("MARA_RENDER_MODE")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .status();
    match result {
        Ok(status) => assert!(status.success(), "Xvfb child failed: {status}"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            println!("after_present_x11: Xvfb unavailable, skipped");
        }
        Err(err) => panic!("could not start Xvfb: {err}"),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn run() {
    use mara::prelude::*;
    use mara::{FramePresented, PresentBackend};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    let startup = Instant::now();
    let ui_thread = std::thread::current().id();
    let signal = Rc::new(Cell::new(None::<Signal<bool>>));
    let window_id = Rc::new(Cell::new(None));
    let presents = Rc::new(RefCell::new(Vec::new()));
    let callback = {
        let signal = signal.clone();
        let window_id = window_id.clone();
        let presents = presents.clone();
        move |frame: FramePresented| {
            assert_eq!(std::thread::current().id(), ui_thread);
            assert_eq!(Some(frame.window_id), window_id.get());
            assert_eq!(frame.backend, PresentBackend::Cpu);
            assert!(startup <= frame.started_at && frame.started_at <= frame.submitted_at);
            let mut presents = presents.borrow_mut();
            presents.push(frame.frame_number);
            assert!(presents.len() <= 2, "extra callbacks: {presents:?}");
            // The first write changes visible pixels. The second wakes the UI
            // with the same value and has no damage to submit.
            signal.get().expect("mounted signal").set(true);
        }
    };

    let window = Window::new("After present test")
        .size(160.0, 100.0)
        .on_after_present(callback)
        .system_fonts(false);
    App::new()
        .window(window, move |cx| {
            let win = use_window();
            window_id.set(win.id());
            let changed = cx.signal(false);
            signal.set(Some(changed));
            cx.spawn(async move {
                sleep(Duration::from_millis(250)).await;
                win.close();
            });
            column().full().bg_rx(move || {
                if changed.get() {
                    Color::WHITE
                } else {
                    Color::BLACK
                }
            })
        })
        .run()
        .expect("run window under Xvfb");
    assert_eq!(&*presents.borrow(), &[1, 2]);
    println!("after_present_x11: first present, signal redraw and empty damage passed");
}
