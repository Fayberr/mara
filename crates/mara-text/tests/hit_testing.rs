//! Carets, hit testing and selections, including right to left and mixed text.

mod common;

use common::*;
use icu_segmenter::GraphemeClusterSegmenter;
use mara_text::{Affinity, Constraints, TextLayout, TextPosition, TextSystem};
use mara_types::{Point, Rect};

const TEXTS: &[&str] = &[
    "Hello, world",
    "office affluent AVATAR",
    "abc \u{5D0}\u{5D1}\u{5D2} def",
    "\u{5E9}\u{5DC}\u{5D5}\u{5DD} world 123 \u{5E9}",
    "\u{627}\u{644}\u{633}\u{651}\u{64E}\u{644}\u{627}\u{645}\u{64F} \u{639}\u{644}\u{64A}\u{643}\u{645}",
    "mixed \u{627}\u{644}\u{639}\u{631}\u{628}\u{64A}\u{629} 42 end",
    "e\u{301}a\u{308} \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{1F1E9}\u{1F1EA}!",
    "one two three four five six seven eight nine ten",
    "first\nsecond \u{5D0}\u{5D1}\n\nlast",
];

fn graphemes(text: &str) -> Vec<(usize, usize)> {
    let breaks: Vec<usize> = GraphemeClusterSegmenter::new().segment_str(text).collect();
    breaks.windows(2).map(|w| (w[0], w[1])).collect()
}

fn wrapped(system: &mut TextSystem, text: &'static str, scale: f32) -> TextLayout {
    system.layout(
        &text.into(),
        &style(18.0),
        Constraints::width(130.0).scaled(scale),
    )
}

fn caret(l: &TextLayout, index: usize, affinity: Affinity) -> Rect {
    l.caret_rect(TextPosition::new(index, affinity))
}

#[test]
fn a_point_inside_each_grapheme_finds_its_edges() {
    let mut s = system();
    for text in TEXTS {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let l = wrapped(&mut s, text, scale);
            for (start, end) in graphemes(text) {
                if text[start..end].contains('\n') {
                    continue;
                }
                let lead = caret(&l, start, Affinity::Downstream);
                let trail = caret(&l, end, Affinity::Upstream);
                assert_eq!(lead.y, trail.y, "{text:?} {start} on one line");
                let width = trail.x - lead.x;
                if width.abs() < 0.5 {
                    // Whitespace hanging at a line end can have no width.
                    assert!(text[start..end].trim().is_empty(), "{text:?} {start}");
                    continue;
                }
                let y = lead.center().y;
                for (edge, toward, expected) in [
                    (lead.x, width, TextPosition::downstream(start)),
                    (trail.x, -width, TextPosition::upstream(end)),
                ] {
                    let hit = l.hit_test(Point::new(edge + toward * 0.2, y));
                    assert_eq!(hit.index, expected.index, "{text:?} at {start} x{scale}");
                    // At the very start of the text both affinities are the same place.
                    assert_eq!(
                        l.caret_rect(hit),
                        l.caret_rect(expected),
                        "{text:?} at {start} x{scale}"
                    );
                }
            }
        }
    }
}

#[test]
fn hitting_a_caret_gives_a_caret_in_the_same_place() {
    let mut s = system();
    for text in TEXTS {
        let l = wrapped(&mut s, text, 1.0);
        let mut boundaries: Vec<usize> = graphemes(text).iter().map(|g| g.0).collect();
        boundaries.push(text.len());
        for index in boundaries {
            for affinity in [Affinity::Downstream, Affinity::Upstream] {
                let rect = caret(&l, index, affinity);
                let hit = l.hit_test(Point::new(rect.x, rect.center().y));
                let back = l.caret_rect(hit);
                assert!(
                    (back.x - rect.x).abs() < 0.01 && back.y == rect.y,
                    "{text:?} {index} {affinity:?}: {rect:?} -> {hit:?} {back:?}"
                );
            }
        }
    }
}

#[test]
fn one_directional_text_round_trips_to_the_same_index() {
    let mut s = system();
    for text in [TEXTS[0], TEXTS[1], TEXTS[6], TEXTS[7]] {
        let l = wrapped(&mut s, text, 1.5);
        for (index, _) in graphemes(text) {
            let rect = caret(&l, index, Affinity::Downstream);
            let hit = l.hit_test(Point::new(rect.x, rect.center().y));
            assert_eq!(hit.index, index, "{text:?}");
        }
    }
}

#[test]
fn carets_advance_in_reading_direction() {
    let mut s = system();
    let ltr = layout(&mut s, "abc", 20.0);
    let rtl = layout(&mut s, "\u{5D0}\u{5D1}\u{5D2}", 20.0);
    let xs = |l: &TextLayout, len: usize, step: usize| -> Vec<f32> {
        (0..=len)
            .step_by(step)
            .map(|i| caret(l, i, Affinity::Downstream).x)
            .collect()
    };
    let forward = xs(&ltr, 3, 1);
    assert!(forward.windows(2).all(|w| w[1] > w[0] + 4.0), "{forward:?}");
    let backward = xs(&rtl, 6, 2);
    assert!(
        backward.windows(2).all(|w| w[1] < w[0] - 4.0),
        "{backward:?}"
    );
    assert!(rtl.is_rtl() && !ltr.is_rtl());
}

#[test]
fn selections_cover_each_line_and_split_at_direction_changes() {
    let mut s = system();
    let l = layout(&mut s, "one\ntwo", 20.0);
    let rects = l.selection_rects(1..6);
    assert_eq!(rects.len(), 2, "{rects:?}");
    assert!(rects[1].y >= rects[0].bottom() - 0.5);
    assert_eq!(rects[1].x, 0.0);
    let start = caret(&l, 1, Affinity::Downstream).x;
    assert!((rects[0].x - start).abs() < 0.01);

    // Logically contiguous, visually two pieces with a gap between them.
    let l = layout(&mut s, "abc \u{5D0}\u{5D1}\u{5D2} def", 20.0);
    let rects = l.selection_rects(2..6);
    assert_eq!(rects.len(), 2, "{rects:?}");
    assert!(rects[1].x > rects[0].right() + 4.0, "{rects:?}");
    assert!(l.selection_rects(3..3).is_empty());
}

#[test]
fn a_ligature_is_still_selectable_letter_by_letter() {
    let mut s = system();
    // Lam alef: one glyph, two graphemes, each gets a part of it.
    let l = layout(&mut s, "\u{644}\u{627}", 40.0);
    let right = caret(&l, 0, Affinity::Downstream).x;
    let middle = caret(&l, 2, Affinity::Downstream).x;
    let left = caret(&l, 4, Affinity::Upstream).x;
    assert!(right - middle > 5.0, "{left} {middle} {right}");
    assert!(middle - left > 5.0, "{left} {middle} {right}");
    assert!((right - left - l.size().width).abs() <= 1.0);
}

#[test]
fn points_outside_clamp_to_the_nearest_position() {
    let mut s = system();
    let l = layout(&mut s, "ab\ncd", 20.0);
    assert_eq!(l.hit_test(Point::new(-50.0, -50.0)).index, 0);
    assert_eq!(
        l.hit_test(Point::new(500.0, 5.0)).index,
        2,
        "before the newline"
    );
    assert_eq!(l.hit_test(Point::new(500.0, 500.0)).index, 5);
}
