//! Windows that show a 3D scene, on a private X server: one with a software graphics driver, and
//! one without any card.

#[cfg(target_os = "linux")]
fn main() {
    if let Some(card) = std::env::args().nth(1).filter(|a| a.starts_with("--card=")) {
        run(card == "--card=software");
        return;
    }
    for card in ["software", "none"] {
        let result = std::process::Command::new("xvfb-run")
            .arg("-a")
            .arg(std::env::current_exe().expect("test executable"))
            .arg(format!("--card={card}"))
            .env("MARA_GPU_ADAPTER", card)
            .env_remove("MARA_RENDER_MODE")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .status();
        match result {
            Ok(status) => assert!(status.success(), "{card}: {status}"),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                println!("space_x11: Xvfb unavailable, skipped");
            }
            Err(err) => panic!("could not start Xvfb: {err}"),
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

/// Opens a window that starts on the processor and shows the scene a moment later.
#[cfg(target_os = "linux")]
fn run(software: bool) {
    use mara::prelude::*;
    use mara::space::{Mesh, node, scene3d};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    let shown = Rc::new(Cell::new(false));
    let missing = Rc::clone(&shown);
    let window = Window::new("3D test")
        .size(160.0, 100.0)
        .render_mode(RenderMode::Auto)
        .system_fonts(false);
    App::new()
        .window(window, move |cx| {
            let win = use_window();
            let scene = cx.signal(false);
            cx.spawn(async move {
                sleep(Duration::from_millis(200)).await;
                scene.set(true);
                // A software driver takes a while to start.
                sleep(Duration::from_millis(if software { 4000 } else { 1000 })).await;
                win.close();
            });
            let missing = Rc::clone(&missing);
            show(scene, move |_| {
                let missing = Rc::clone(&missing);
                scene3d()
                    .node(node(Mesh::cube(1.0)))
                    .stand_in(move |_| {
                        missing.set(true);
                        text("no 3D")
                    })
                    .size(100.0)
            })
        })
        .run()
        .expect("run window under Xvfb");
    assert_eq!(shown.get(), !software, "software card: {software}");
}
