use mara::prelude::*;
use std::{cell::RefCell, time::Instant};

fn main() -> mara::Result<()> {
    let startup = Instant::now();
    let samples = RefCell::new(Vec::with_capacity(100));
    let window = Window::new("Home").on_after_present(move |frame| {
        if frame.frame_number == 1 {
            println!(
                "startup to first present: {:?}",
                frame.submitted_at - startup
            );
        }
        let mut samples = samples.borrow_mut();
        samples.push(frame.submitted_at - frame.started_at);
        if samples.len() == 100 {
            samples.sort_unstable();
            println!("p99 frame time: {:?}", samples[98]);
            samples.clear();
        }
    });
    App::new().window(window, |_| text("Home")).run()
}
