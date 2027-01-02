//! What ordinary programs cost in a real window: time to the first picture, private memory by
//! kind, and processor time at rest.
//!
//! `cost <scene> [cpu|gpu] [seconds]` opens the scene, waits, prints `COST` lines and exits. The
//! scenes are in `scenes.rs`. Their instructions and allocations come from the `budget` test.

mod memory;
mod scenes;

#[cfg(test)]
mod budget;

use mara::prelude::*;
use std::time::Duration;

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: memory::Counting = memory::Counting;

fn stage(name: &str) {
    println!(
        "COST stage {name} {:.1} ms, {} KiB committed, {} KiB live",
        memory::since_start().as_secs_f64() * 1000.0,
        memory::committed() / 1024,
        memory::live() / 1024,
    );
}

fn main() -> mara::Result<()> {
    stage("main");
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "small".into());
    assert!(
        scenes::NAMES.contains(&name.as_str()),
        "scenes: {:?}",
        scenes::NAMES
    );
    let mode = match args.next().as_deref() {
        Some("gpu") => RenderMode::LowCpu,
        _ => RenderMode::LowRam,
    };
    let seconds: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(4.0);
    let size = if name == "small" {
        (480.0, 320.0)
    } else {
        (960.0, 640.0)
    };
    let window = Window::new("Cost")
        .size(size.0, size.1)
        .render_mode(mode)
        .on_after_present(move |frame| {
            if frame.frame_number != 1 {
                return;
            }
            stage("first-picture");
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs_f64(seconds));
                stage("rest");
                memory::report();
                let before = memory::processor_time();
                std::thread::sleep(Duration::from_secs(3));
                let used = memory::processor_time() - before;
                println!("COST idle {:.3} ms in 3 s", used.as_secs_f64() * 1000.0);
                std::process::exit(0);
            });
        });
    App::new()
        .window(window, move |cx| {
            stage("view");
            let (_, element) = scenes::view(cx, &name);
            stage("view-built");
            element
        })
        .run()
}
