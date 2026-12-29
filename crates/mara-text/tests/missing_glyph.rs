//! Missing-glyph fallback box rendering.

mod common;

use common::system;
use mara_scene::{Op, Scene};
use mara_text::{Constraints, TextStyle};
use mara_types::{Color, Point};

#[test]
fn missing_glyph_draws_hollow_box_instead_of_notdef_glyph() {
    let mut s = system();
    let style = TextStyle {
        size: 16.0,
        color: Color::BLACK,
        ..TextStyle::default()
    };
    // U+1F33F (herb emoji) is not in the bundled test fonts.
    let layout = s.layout(&"a\u{1F33F}b".into(), &style, Constraints::width(200.0));
    let mut scene = Scene::new((200, 40), Color::WHITE);
    layout.paint(Point::new(4.0, 4.0), &mut scene);

    let rects = scene
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::Rect(_)))
        .count();
    assert_eq!(
        rects, 4,
        "expected 4 border edges for missing-glyph box, got {rects}"
    );

    // No glyph id 0 should leak into scene glyph runs.
    for op in scene.ops() {
        if let Op::Glyphs(run) = op {
            assert!(
                run.glyphs.iter().all(|g| g.id != 0),
                "found raw .notdef glyph id 0 in painted run"
            );
        }
    }
}

#[test]
fn covered_text_draws_no_missing_glyph_box() {
    let mut s = system();
    let style = TextStyle {
        size: 16.0,
        color: Color::BLACK,
        ..TextStyle::default()
    };
    let layout = s.layout(&"Hello".into(), &style, Constraints::width(200.0));
    let mut scene = Scene::new((200, 40), Color::WHITE);
    layout.paint(Point::new(4.0, 4.0), &mut scene);

    let rects = scene
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::Rect(_)))
        .count();
    assert_eq!(rects, 0);
}
