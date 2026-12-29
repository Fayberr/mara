#![cfg(feature = "gpu")]

use mara_headless::{Backend, HeadlessConfig, HeadlessSession};
use mara_ui::prelude::*;
use mara_ui::{Ui, UiConfig};
use std::rc::Rc;

#[test]
fn gpu_sw_matches_cpu_and_trims_across_windows() {
    let mut session = HeadlessSession::with_default_clock(HeadlessConfig {
        backend: Backend::GpuSw,
        verify_damage: true,
        verify_gpu: true,
        gpu_tolerance: 3,
        ..HeadlessConfig::default()
    });
    let clock = session.clock();
    for (label, bg) in [
        ("Window A", Color::hex(0xffffff)),
        ("Window B", Color::hex(0x0f172a)),
    ] {
        let read = clock.clone();
        let fg = if bg == Color::hex(0xffffff) {
            Color::hex(0x0f172a)
        } else {
            Color::WHITE
        };
        let ui = Ui::new(
            move |_| {
                column()
                    .padding(24.0)
                    .gap(12.0)
                    .child(text(label).font_size(20.0).color(fg))
                    .child(
                        row()
                            .width(120.0)
                            .height(36.0)
                            .radius(8.0)
                            .bg(Color::hex(0x2563eb)),
                    )
            },
            UiConfig {
                size: Size::new(320.0, 200.0),
                clear: bg,
                fonts: mara_headless::fonts::default_fonts(),
                system_fonts: false,
                clock: Some(Rc::new(move || read.get())),
                ..UiConfig::default()
            },
        );
        session.add_window(None, Box::new(ui)).expect("add window");
    }

    let d0 = session.verify_gpu(0, 3).expect("verify gpu win 0");
    assert!(d0.max_delta <= 3, "win 0 diff: {d0:?}");
    let d1 = session.verify_gpu(1, 3).expect("verify gpu win 1");
    assert!(d1.max_delta <= 3, "win 1 diff: {d1:?}");
    // Switching back verifies gpu.trim() prevents FontId collisions.
    let d0_again = session.verify_gpu(0, 3).expect("verify gpu win 0 again");
    assert!(
        d0_again.max_delta <= 3,
        "win 0 re-verify diff: {d0_again:?}"
    );
}
