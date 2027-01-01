//! Windows with an effect that only the graphics card can run, on a private X server: one
//! with a software graphics driver, and one without any card.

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
                println!("effects_x11: Xvfb unavailable, skipped");
            }
            Err(err) => panic!("could not start Xvfb: {err}"),
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

/// Opens a window that starts on the processor and shows the effect a moment later.
#[cfg(target_os = "linux")]
fn run(software: bool) {
    use mara::prelude::*;
    use mara::ui::Effect;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let window = Window::new("Effects test")
        .size(160.0, 100.0)
        .render_mode(RenderMode::Auto)
        .system_fonts(false);
    App::new()
        .window(window, move |cx| {
            let win = use_window();
            let card = win.graphics_card();
            cx.effect(move || log.borrow_mut().push(card.get()));
            let shown = cx.signal(false);
            cx.spawn(async move {
                sleep(Duration::from_millis(200)).await;
                shown.set(true);
                // A software driver takes a while to start.
                let tries = if software { 200 } else { 20 };
                for _ in 0..tries {
                    sleep(Duration::from_millis(50)).await;
                    if card.get_untracked() {
                        break;
                    }
                }
                win.close();
            });
            let light = Effect::new(
                "fn paint(at: Place) -> vec4<f32> { return vec4<f32>(at.uv, 0.0, 1.0); }",
            );
            row()
                .full()
                .bg_effect_rx(move || shown.get().then(|| light.clone()))
        })
        .run()
        .expect("run window under Xvfb");
    let expected: &[bool] = if software { &[false, true] } else { &[false] };
    assert_eq!(&*seen.borrow(), expected, "software card: {software}");
}
