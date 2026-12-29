//! Test fonts and scene helpers shared by the integration tests.
#![allow(dead_code)]

use mara_scene::{GlyphRun, Op, Scene};
use mara_text::{Constraints, TextLayout, TextStyle, TextSystem};
use mara_types::{Color, Point, SharedStr};
use std::path::Path;

pub fn font(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/test-fonts")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Inter first, so it is `sans-serif`, then the fallbacks.
pub fn system() -> TextSystem {
    TextSystem::with_fonts_only(
        [
            "Inter-Regular.ttf",
            "JetBrainsMono-Regular.ttf",
            "NotoSansArabic-Regular.ttf",
            "NotoSansHebrew-Regular.ttf",
            "NotoColorEmoji-COLRv1.ttf",
        ]
        .map(font)
        .to_vec(),
    )
}

pub fn style(size: f32) -> TextStyle {
    TextStyle {
        family: SharedStr::from("sans-serif"),
        size,
        ..TextStyle::default()
    }
}

pub fn layout(system: &mut TextSystem, text: &'static str, size: f32) -> TextLayout {
    system.layout(&text.into(), &style(size), Constraints::default())
}

pub fn runs(layout: &TextLayout) -> Vec<GlyphRun> {
    let mut scene = Scene::new((1, 1), Color::WHITE);
    layout.paint(Point::ZERO, &mut scene);
    scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Glyphs(run) => Some(run.clone()),
            _ => None,
        })
        .collect()
}

pub fn glyph_ids(layout: &TextLayout) -> Vec<u32> {
    runs(layout)
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|g| g.id))
        .collect()
}
