//! Checks that physical -> logical -> physical window size conversion stays exact
//! through the real UI host for widths 1..=4096 across common scale factors.

use mara::prelude::*;
use mara::scene::host::WindowContent;
use mara::ui::{Ui, UiConfig};
use mara_types::{Size, WindowEvent};
use std::time::Instant;

#[test]
fn physical_logical_physical_roundtrip_is_exact_in_ui_host() {
    let config = UiConfig {
        system_fonts: false,
        ..UiConfig::default()
    };
    let mut ui = Ui::new(|_| column(), config);
    let now = Instant::now();

    for scale in [1.0_f64, 1.25, 1.333, 1.5, 1.75, 2.0] {
        let _ = ui.handle(WindowEvent::ScaleFactorChanged(scale as f32));
        for width in 1..=4096_u32 {
            // Mirrors EventTranslator::to_logical_size in mara-platform.
            let logical = Size::new(
                (f64::from(width) / scale) as f32,
                (f64::from(width) / scale) as f32,
            );
            let _ = ui.handle(WindowEvent::Resized(logical));
            let scene_size = ui.frame(now).scene.size;
            assert_eq!(
                scene_size,
                (width, width),
                "width {width} at scale {scale} -> logical {} -> {scene_size:?}",
                logical.width
            );
        }
    }
}
