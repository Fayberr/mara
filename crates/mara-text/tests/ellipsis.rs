//! Truncation: never wider than allowed, on grapheme boundaries, in the right style and place.

mod common;

use common::*;
use mara_scene::{Brush, Glyph};
use mara_text::{Constraints, RichText, SpanStyle, TextPosition, TextStyle, TextSystem, TextWrap};
use mara_types::{Color, Point};

const TEXTS: &[&str] = &[
    "The quick brown fox jumps over the lazy dog and keeps running until nightfall.",
    "Donaudampfschifffahrtsgesellschaftskapitaensmuetze",
    "\u{627}\u{644}\u{633}\u{644}\u{627}\u{645} \u{639}\u{644}\u{64A}\u{643}\u{645} \
     \u{648}\u{631}\u{62D}\u{645}\u{629} \u{627}\u{644}\u{644}\u{647} \u{648}\u{628}",
    "Hello \u{5E9}\u{5DC}\u{5D5}\u{5DD} world \u{5E2}\u{5D5}\u{5DC}\u{5DD} again and again",
    "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{1F1E9}\u{1F1EA}\u{1F44D}\u{1F3FD}\u{1F600}\
     \u{1F308}\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{1F1E9}\u{1F1EA}",
    "short\na much longer second line that cannot fit\nthird\nfourth",
];

fn clamped(max_lines: u32, wrap: TextWrap) -> TextStyle {
    TextStyle {
        max_lines: Some(max_lines),
        ellipsis: true,
        wrap,
        ..style(16.0)
    }
}

fn ellipsis_glyph(system: &mut TextSystem) -> u32 {
    glyph_ids(&layout(system, "\u{2026}", 16.0))[0]
}

fn all_glyphs(layout: &mara_text::TextLayout) -> Vec<Glyph> {
    runs(layout)
        .iter()
        .flat_map(|r| r.glyphs.iter().copied())
        .collect()
}

#[test]
fn never_exceeds_the_width_or_the_line_count() {
    let mut s = system();
    for text in TEXTS {
        let rich = RichText::from(*text);
        for wrap in [TextWrap::Wrap, TextWrap::NoWrap] {
            for lines in [1, 2, 3] {
                for width in (0..420).step_by(13) {
                    let width = width as f32;
                    for scale in [1.0, 1.25] {
                        let c = Constraints::width(width).scaled(scale);
                        let l = s.layout(&rich, &clamped(lines, wrap), c);
                        let case = format!("{text:?} {wrap:?} {lines} lines, {width} x{scale}");
                        assert!(l.lines().len() <= lines as usize, "{case}");
                        assert!(l.size().width <= width + 0.01, "{case}: {:?}", l.size());
                        for line in l.lines() {
                            if line.width > 0.0 {
                                assert!(line.x >= -0.05, "{case}: {line:?}");
                                assert!(line.x + line.width <= width + 0.05, "{case}: {line:?}");
                            }
                        }
                        // Origins of marks and dots may sit left of their base's edge.
                        let overhang = 8.0 * scale;
                        for g in all_glyphs(&l) {
                            assert!(
                                g.x >= -overhang && g.x <= width * scale + 1.0,
                                "{case}: glyph at {}",
                                g.x
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn nothing_is_cut_when_everything_fits() {
    let mut s = system();
    let text = RichText::from("two words");
    let l = s.layout(
        &text,
        &clamped(1, TextWrap::Wrap),
        Constraints::width(200.0),
    );
    assert!(!l.is_truncated());
    assert_eq!(glyph_ids(&l), glyph_ids(&layout(&mut s, "two words", 16.0)));
}

#[test]
fn cuts_at_the_end_and_keeps_as_much_as_fits() {
    let mut s = system();
    let dots = ellipsis_glyph(&mut s);
    let rich = RichText::from(TEXTS[0]);
    for wrap in [TextWrap::Wrap, TextWrap::NoWrap] {
        let l = s.layout(&rich, &clamped(1, wrap), Constraints::width(200.0));
        assert!(l.is_truncated());
        assert_eq!(glyph_ids(&l).last(), Some(&dots));
        if wrap == TextWrap::NoWrap {
            // Cut inside a word, so no more than one more letter would fit.
            assert!(l.size().width > 185.0, "{:?}", l.size());
        }
        // The text before the ellipsis is a prefix of the original.
        let kept = glyph_ids(&l);
        let whole = glyph_ids(&layout(&mut s, TEXTS[0], 16.0));
        assert_eq!(kept[..kept.len() - 1], whole[..kept.len() - 1]);
    }
}

#[test]
fn keeps_the_earlier_lines_of_a_clamped_paragraph() {
    let mut s = system();
    let rich = RichText::from(TEXTS[0]);
    let c = Constraints::width(160.0);
    let full = s.layout(&rich, &style(16.0), c);
    assert!(full.lines().len() > 3);
    let cut = s.layout(&rich, &clamped(3, TextWrap::Wrap), c);
    assert_eq!(cut.lines().len(), 3);
    assert_eq!(cut.lines()[..2], full.lines()[..2]);
    assert!(cut.size().height < full.size().height);
}

#[test]
fn without_ellipsis_extra_lines_are_dropped() {
    let mut s = system();
    let style = TextStyle {
        ellipsis: false,
        ..clamped(2, TextWrap::Wrap)
    };
    let rich = RichText::from(TEXTS[0]);
    let l = s.layout(&rich, &style, Constraints::width(160.0));
    assert!(l.is_truncated());
    assert_eq!(l.lines().len(), 2);
    assert!(!glyph_ids(&l).contains(&ellipsis_glyph(&mut s)));
    let end = l.lines()[1].range.end;
    assert!(end < TEXTS[0].len());
    // Points and carets stay within what is shown.
    assert!(l.hit_test(Point::new(1000.0, 1000.0)).index <= end);
    let caret = l.caret_rect(TextPosition::downstream(TEXTS[0].len()));
    assert!(caret.bottom() <= l.size().height + 0.5, "{caret:?}");
    let rects = l.selection_rects(0..TEXTS[0].len());
    assert!(rects.iter().all(|r| r.bottom() <= l.size().height + 0.5));
}

#[test]
fn the_ellipsis_takes_the_style_of_the_last_visible_span() {
    let mut s = system();
    let red = SpanStyle {
        color: Some(Color::hex(0xff0000)),
        weight: Some(700),
        underline: Some(true),
        ..SpanStyle::default()
    };
    let text = RichText::new("black red red red red red red black again").with_span(6..33, red);
    let dots = ellipsis_glyph(&mut s);
    let l = s.layout(
        &text,
        &clamped(1, TextWrap::NoWrap),
        Constraints::width(150.0),
    );
    let last = runs(&l).pop().expect("a run");
    assert_eq!(last.glyphs.last().map(|g| g.id), Some(dots));
    assert_eq!(last.brush, Brush::Solid(Color::hex(0xff0000)));
    assert!(last.embolden);
}

#[test]
fn positions_keep_referring_to_the_original_text() {
    let mut s = system();
    let text = TEXTS[0];
    let l = s.layout(
        &text.into(),
        &clamped(1, TextWrap::NoWrap),
        Constraints::width(200.0),
    );
    assert_eq!(l.text(), text);
    assert_eq!(l.lines()[0].range, 0..text.len());
    let past = l.hit_test(Point::new(1000.0, 5.0));
    assert_eq!(past.index, text.len(), "after the ellipsis is the end");
    let end = l.caret_rect(TextPosition::upstream(text.len()));
    assert!((end.x - l.size().width).abs() <= 1.0);
    // Everything cut off shares the place before the ellipsis.
    let a = l.caret_rect(TextPosition::downstream(text.len() - 10));
    let b = l.caret_rect(TextPosition::downstream(text.len() - 3));
    assert_eq!(a, b);
    assert!(a.x < end.x - 5.0);
    let all = l.selection_rects(0..text.len());
    assert!((all.iter().map(|r| r.width).sum::<f32>() - l.size().width).abs() <= 1.0);
}

#[test]
fn never_splits_a_grapheme() {
    let mut s = system();
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let dots = ellipsis_glyph(&mut s);
    let family_glyph = glyph_ids(&s.layout(&family.into(), &style(16.0), Default::default()))[0];
    let text = RichText::from(format!("{family}{family}{family}{family}{family}"));
    for width in 20..110 {
        let c = Constraints::width(width as f32);
        let l = s.layout(&text, &clamped(1, TextWrap::NoWrap), c);
        let ids = glyph_ids(&l);
        assert!(
            ids.iter().all(|&id| id == family_glyph || id == dots),
            "{width}: {ids:?}"
        );
    }
}

#[test]
fn right_to_left_text_gets_the_ellipsis_on_the_left() {
    let mut s = system();
    let dots = ellipsis_glyph(&mut s);
    for wrap in [TextWrap::Wrap, TextWrap::NoWrap] {
        let l = s.layout(
            &TEXTS[2].into(),
            &clamped(1, wrap),
            Constraints::width(150.0),
        );
        assert!(l.is_truncated() && l.is_rtl());
        let glyphs = all_glyphs(&l);
        let left = glyphs
            .iter()
            .min_by(|a, b| a.x.total_cmp(&b.x))
            .expect("glyphs");
        assert_eq!(left.id, dots, "{wrap:?}");
        let line = &l.lines()[0];
        assert!(
            (line.x + line.width - 150.0).abs() <= 1.0,
            "aligned right: {line:?}"
        );
    }
}

#[test]
fn every_overflowing_line_without_wrapping_is_cut() {
    let mut s = system();
    let dots = ellipsis_glyph(&mut s);
    let style = TextStyle {
        max_lines: None,
        ..clamped(1, TextWrap::NoWrap)
    };
    let l = s.layout(&TEXTS[5].into(), &style, Constraints::width(100.0));
    assert!(l.is_truncated());
    assert_eq!(l.lines().len(), 4);
    let count = glyph_ids(&l).iter().filter(|&&id| id == dots).count();
    assert_eq!(count, 1, "only the long line");
    // Lines still map to the original text.
    assert_eq!(&TEXTS[5][l.lines()[2].range.clone()], "third\n");

    // With a limit, the last kept line says that more follows even though it fits.
    let style = clamped(3, TextWrap::NoWrap);
    let l = s.layout(&TEXTS[5].into(), &style, Constraints::width(100.0));
    let count = glyph_ids(&l).iter().filter(|&&id| id == dots).count();
    assert_eq!((l.lines().len(), count), (3, 2));
}

#[test]
fn hard_breaks_alone_can_truncate() {
    let mut s = system();
    let dots = ellipsis_glyph(&mut s);
    let l = s.layout(
        &"one\ntwo".into(),
        &clamped(1, TextWrap::Wrap),
        Constraints::default(),
    );
    assert!(l.is_truncated());
    assert_eq!(l.lines().len(), 1);
    assert_eq!(glyph_ids(&l).last(), Some(&dots));
}

#[test]
fn too_narrow_for_even_an_ellipsis_shows_nothing() {
    let mut s = system();
    for wrap in [TextWrap::Wrap, TextWrap::NoWrap] {
        let l = s.layout(&TEXTS[0].into(), &clamped(1, wrap), Constraints::width(3.0));
        assert!(l.is_truncated());
        assert!(glyph_ids(&l).is_empty());
        assert_eq!(l.size().width, 0.0);
    }
}

#[test]
fn inline_boxes_beyond_the_cut_disappear() {
    let mut s = system();
    let text = RichText::from(TEXTS[0])
        .with_box(4, 1, 10.0, 10.0)
        .with_box(TEXTS[0].len(), 2, 10.0, 10.0);
    let l = s.layout(
        &text,
        &clamped(1, TextWrap::NoWrap),
        Constraints::width(200.0),
    );
    let ids: Vec<u64> = l.boxes().iter().map(|b| b.id).collect();
    assert_eq!(ids, [1]);
}

#[test]
fn the_truncated_width_gives_the_same_result_again() {
    let mut s = system();
    let rich = RichText::from(TEXTS[0]);
    for width in (60..300).step_by(11) {
        let style = clamped(2, TextWrap::Wrap);
        let first = s.layout(&rich, &style, Constraints::width(width as f32));
        let again = s.layout(&rich, &style, Constraints::width(first.size().width));
        assert_eq!(glyph_ids(&first), glyph_ids(&again), "{width}");
    }
}
