//! Shaping, fallback, spans, boxes, decorations, alignment and scale factors.

mod common;

use common::*;
use mara_scene::{Brush, Op, RectOp, Scene};
use mara_text::{
    BoxAlign, Constraints, LineHeight, RichText, SpanStyle, TextAlign, TextLayout, TextPosition,
    TextStyle, TextSystem, TextWrap,
};
use mara_types::{Color, Point, Rect, SharedStr};

const PARAGRAPH: &str = "The quick brown fox jumps over the lazy dog. Sphinx of black quartz, \
                         judge my vow! Waxy and quivering, jocks fumble the pizza.";

fn width(system: &mut TextSystem, text: &'static str) -> f32 {
    layout(system, text, 100.0).size().width
}

fn mono(size: f32) -> TextStyle {
    TextStyle {
        family: SharedStr::from("JetBrains Mono"),
        ..style(size)
    }
}

fn rects(layout: &TextLayout, origin: Point) -> Vec<RectOp> {
    let mut scene = Scene::new((1, 1), Color::WHITE);
    layout.paint(origin, &mut scene);
    scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Rect(rect) => Some(rect.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn pairs_are_kerned() {
    let mut s = system();
    let pair = width(&mut s, "AV");
    let apart = width(&mut s, "A") + width(&mut s, "V");
    assert!(pair < apart - 4.0, "AV {pair} against {apart}");
}

#[test]
fn code_ligatures_replace_the_glyphs() {
    let mut s = system();
    let ids = |s: &mut TextSystem, text: &'static str| {
        glyph_ids(&s.layout(&text.into(), &mono(16.0), Constraints::default()))
    };
    let single = [ids(&mut s, "!"), ids(&mut s, "=")].concat();
    let joined = ids(&mut s, "!=");
    assert_eq!(joined.len(), 2);
    assert_ne!(joined, single);
}

#[test]
fn arabic_letters_join_and_ligate() {
    let mut s = system();
    // Lam followed by alef takes forms of its own, not the two isolated letters.
    let joined = glyph_ids(&layout(&mut s, "\u{644}\u{627}", 20.0));
    let apart = [
        glyph_ids(&layout(&mut s, "\u{627}", 20.0)),
        glyph_ids(&layout(&mut s, "\u{644}", 20.0)),
    ]
    .concat();
    assert!(
        joined.iter().all(|id| !apart.contains(id)),
        "{joined:?} {apart:?}"
    );
    // Three times the same letter takes its initial, medial and final forms, none of which
    // is the isolated one.
    let alone = glyph_ids(&layout(&mut s, "\u{628}", 20.0));
    let mut forms = glyph_ids(&layout(&mut s, "\u{628}\u{628}\u{628}", 20.0));
    forms.retain(|id| !alone.contains(id));
    forms.sort_unstable();
    forms.dedup();
    assert!(forms.len() >= 3, "{forms:?} against {alone:?}");
}

#[test]
fn missing_scripts_fall_back_to_fonts_that_have_them() {
    let mut s = system();
    let l = layout(&mut s, "a \u{5D0} \u{627} \u{1F600}", 20.0);
    let runs = runs(&l);
    let mut fonts: Vec<_> = runs.iter().map(|r| r.font).collect();
    fonts.sort_by_key(|f| f.0);
    fonts.dedup();
    assert_eq!(fonts.len(), 4, "Latin, Hebrew, Arabic and emoji");
    assert!(
        glyph_ids(&l).iter().all(|&id| id != 0),
        "no missing glyph boxes"
    );
}

#[test]
fn two_text_systems_never_give_different_fonts_the_same_id() {
    let only = |name| TextSystem::with_fonts_only(vec![font(name)]);
    let id = |system: &mut TextSystem| runs(&layout(system, "a", 20.0))[0].font;
    let mut inter = only("Inter-Regular.ttf");
    let mut mono = only("JetBrainsMono-Regular.ttf");
    let (first, second) = (id(&mut inter), id(&mut mono));
    assert_ne!(first, second);
    assert_eq!(id(&mut inter), first, "a face keeps its id");
    // A system made after another is gone must not take over its ids.
    drop(inter);
    let later = id(&mut only("Inter-Regular.ttf"));
    assert!(later != first && later != second, "{later:?}");
}

#[test]
fn registered_fonts_are_found_by_name() {
    let mut s = TextSystem::with_fonts_only(vec![font("Inter-Regular.ttf")]);
    let names = s.register_font(font("JetBrainsMono-Regular.ttf"));
    assert_eq!(names, [SharedStr::from("JetBrains Mono")]);
    assert!(s.register_font(b"not a font".to_vec()).is_empty());
    let wide = |s: &mut TextSystem, style: &TextStyle| {
        s.layout(&"iiii".into(), style, Constraints::default())
            .size()
            .width
    };
    assert!(wide(&mut s, &mono(20.0)) > 1.5 * wide(&mut s, &style(20.0)));
}

#[test]
fn a_font_registered_later_fills_missing_glyphs() {
    let mut s = TextSystem::with_fonts_only(vec![font("Inter-Regular.ttf")]);
    let before_layout = layout(&mut s, "\u{5D0}", 20.0);
    let mut before_scene = Scene::new((100, 40), Color::WHITE);
    before_layout.paint(Point::ZERO, &mut before_scene);
    assert!(glyph_ids(&before_layout).is_empty());
    assert_eq!(
        before_scene
            .ops()
            .iter()
            .filter(|op| matches!(op, Op::Rect(_)))
            .count(),
        4
    );

    s.register_font(font("NotoSansHebrew-Regular.ttf"));
    let after_layout = layout(&mut s, "\u{5D0}", 20.0);
    let mut after_scene = Scene::new((100, 40), Color::WHITE);
    after_layout.paint(Point::ZERO, &mut after_scene);
    let after = glyph_ids(&after_layout);
    assert!(!after.is_empty());
    assert!(after.iter().all(|&id| id != 0));
    assert_eq!(
        after_scene
            .ops()
            .iter()
            .filter(|op| matches!(op, Op::Rect(_)))
            .count(),
        0
    );
}

#[test]
fn lines_wrap_within_the_width_and_report_min_content() {
    let mut s = system();
    let l = s.layout(&PARAGRAPH.into(), &style(14.0), Constraints::width(200.0));
    assert!(l.lines().len() > 3);
    assert!(l.lines().iter().all(|line| line.width <= 200.0));
    assert!(l.size().width <= 200.0);
    let min = l.min_content_width();
    assert!(min > 20.0 && min < 100.0, "longest word, got {min}");
    let narrow = s.layout(&PARAGRAPH.into(), &style(14.0), Constraints::width(min));
    assert!(narrow.lines().iter().all(|line| line.width <= min));
    let joined: usize = narrow.lines().iter().map(|line| line.range.len()).sum();
    assert_eq!(joined, PARAGRAPH.len(), "lines cover the text");
}

#[test]
fn a_word_longer_than_the_line_is_broken() {
    let mut s = system();
    let text = "Donaudampfschifffahrtsgesellschaftskapitaen";
    let l = s.layout(&text.into(), &style(16.0), Constraints::width(80.0));
    assert!(l.lines().len() > 2);
    assert!(l.lines().iter().all(|line| line.width <= 80.0));
}

#[test]
fn no_wrap_keeps_one_line() {
    let mut s = system();
    let one = TextStyle {
        wrap: TextWrap::NoWrap,
        ..style(14.0)
    };
    let l = s.layout(&PARAGRAPH.into(), &one, Constraints::width(100.0));
    assert_eq!(l.lines().len(), 1);
    assert!(l.size().width > 500.0);
    assert!(!l.is_truncated());
}

#[test]
fn the_reported_width_gives_the_same_lines_again() {
    let mut s = system();
    let text = RichText::from(PARAGRAPH);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for max in (60..400).step_by(17) {
            let first = s.layout(
                &text,
                &style(13.0),
                Constraints::width(max as f32).scaled(scale),
            );
            let again = s.layout(
                &text,
                &style(13.0),
                Constraints::width(first.size().width).scaled(scale),
            );
            assert_eq!(first.lines().len(), again.lines().len(), "{max} at {scale}");
            assert_eq!(first.size(), again.size(), "{max} at {scale}");
        }
    }
}

#[test]
fn every_scale_factor_shapes_in_physical_pixels() {
    let mut s = system();
    let one = s.layout(&PARAGRAPH.into(), &style(14.0), Constraints::default());
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let c = Constraints::default().scaled(scale);
        let l = s.layout(&PARAGRAPH.into(), &style(14.0), c);
        let runs = runs(&l);
        assert!(runs.iter().all(|r| r.size == 14.0 * scale));
        let difference = (l.size().width - one.size().width).abs();
        assert!(difference <= 1.0, "logical width at {scale}: {difference}");
        let baseline = runs[0].glyphs[0].y;
        assert_eq!(baseline, baseline.round(), "baseline on a pixel at {scale}");
        let end = l.caret_rect(TextPosition::upstream(PARAGRAPH.len()));
        assert!((end.x - l.size().width).abs() <= 1.0, "caret in logical px");
    }
}

#[test]
fn painting_moves_glyphs_and_keeps_baselines_whole() {
    let mut s = system();
    let l = layout(&mut s, "Hello", 14.0);
    let mut scene = Scene::new((100, 100), Color::WHITE);
    l.paint(Point::new(10.25, 20.4), &mut scene);
    let Some(Op::Glyphs(run)) = scene.ops().first() else {
        panic!("expected a glyph run");
    };
    assert_eq!(run.glyphs[0].x, 10.25);
    assert_eq!(run.glyphs[0].y, (20.4 + l.first_baseline()).round());
    assert_eq!(run.brush, Brush::Solid(Color::BLACK));
}

#[test]
fn line_height_and_letter_spacing() {
    let mut s = system();
    let height = |s: &mut TextSystem, line_height| {
        let style = TextStyle {
            line_height,
            ..style(20.0)
        };
        s.layout(&"a\nb".into(), &style, Constraints::default())
            .size()
            .height
    };
    assert_eq!(height(&mut s, LineHeight::Px(30.0)), 60.0);
    assert_eq!(height(&mut s, LineHeight::Factor(2.0)), 80.0);
    let normal = height(&mut s, LineHeight::Normal);
    assert!((44.0..52.0).contains(&normal), "{normal}");

    let spaced = TextStyle {
        letter_spacing: 3.0,
        ..style(20.0)
    };
    let plain = layout(&mut s, "abcde", 20.0).size().width;
    let wide = s.layout(
        &"abcde".into(),
        &spaced,
        Constraints::scaled(Default::default(), 2.0),
    );
    let extra = wide.size().width - plain;
    assert!((11.0..=16.0).contains(&extra), "{extra}");
}

#[test]
fn alignment_uses_the_constraint_width() {
    let mut s = system();
    let at = |s: &mut TextSystem, align, text: &'static str| {
        let style = TextStyle {
            align,
            ..style(20.0)
        };
        let l = s.layout(&text.into(), &style, Constraints::width(300.0));
        (l.lines()[0].x, l.lines()[0].width)
    };
    let (x, w) = at(&mut s, TextAlign::Center, "abc");
    assert!((x - (300.0 - w) / 2.0).abs() < 1.0, "{x} {w}");
    let (x, w) = at(&mut s, TextAlign::End, "abc");
    assert!((x + w - 300.0).abs() < 1.0);
    assert_eq!(at(&mut s, TextAlign::Start, "abc").0, 0.0);
    let (x, w) = at(&mut s, TextAlign::Start, "\u{5D0}\u{5D1} ");
    assert!(
        (x + w - 300.0).abs() < 1.0,
        "right to left starts right: {x} {w}"
    );
    assert_eq!(at(&mut s, TextAlign::Left, "\u{5D0}\u{5D1}").0, 0.0);
}

#[test]
fn justified_lines_fill_the_width_except_the_last() {
    let mut s = system();
    let justified = TextStyle {
        align: TextAlign::Justify,
        ..style(14.0)
    };
    let l = s.layout(&PARAGRAPH.into(), &justified, Constraints::width(200.0));
    let (last, others) = l.lines().split_last().expect("lines");
    for line in others {
        let end = l.caret_rect(TextPosition::upstream(line.range.end - 1)).x;
        assert!((end - 200.0).abs() < 1.0, "{end} {line:?}");
    }
    assert!(last.width < 195.0);
    assert!(l.size().width <= 200.0);
}

#[test]
fn spans_change_size_and_color() {
    let mut s = system();
    let big = SpanStyle {
        size: Some(40.0),
        color: Some(Color::hex(0xff0000)),
        ..SpanStyle::default()
    };
    let text = RichText::new("small big").with_span(6..9, big);
    let l = s.layout(&text, &style(16.0), Constraints::default());
    let runs = runs(&l);
    assert_eq!(runs.len(), 2);
    assert_eq!((runs[0].size, runs[1].size), (16.0, 40.0));
    assert_eq!(runs[1].brush, Brush::Solid(Color::hex(0xff0000)));
    assert_eq!(runs[0].glyphs[0].y, runs[1].glyphs[0].y, "one baseline");
    let plain = layout(&mut s, "small big", 16.0);
    assert!(l.size().height > plain.size().height + 20.0);
    assert!(l.size().width > plain.size().width + 20.0);
}

#[test]
fn spans_choose_weight_family_and_survive_bad_ranges() {
    let mut s = system();
    let code = SpanStyle {
        family: Some(SharedStr::from("JetBrains Mono")),
        ..SpanStyle::default()
    };
    let bold = SpanStyle {
        weight: Some(800),
        ..SpanStyle::default()
    };
    // Out of bounds and in the middle of a character: clamped, not a panic.
    let text = RichText::new("\u{E9}t\u{E9} code")
        .with_span(1..3, bold.clone())
        .with_span(6..999, code)
        .with_span(500..600, bold);
    let l = s.layout(&text, &style(16.0), Constraints::default());
    let runs = runs(&l);
    assert!(runs[0].embolden, "static Inter has no bold, so it is made");
    assert_ne!(runs[0].font, runs[runs.len() - 1].font);
}

#[test]
fn italic_without_an_italic_face_is_slanted() {
    let mut s = system();
    let italic = TextStyle {
        italic: true,
        ..style(16.0)
    };
    let l = s.layout(&"abc".into(), &italic, Constraints::default());
    let skew = runs(&l)[0].skew;
    assert!(skew > 0.15 && skew < 0.4, "{skew}");
}

#[test]
fn variable_fonts_get_coordinates_for_the_weight() {
    let mut s = TextSystem::with_fonts_only(vec![font("InterVariable.ttf")]);
    let weighted = |s: &mut TextSystem, weight| {
        let style = TextStyle {
            family: SharedStr::from("Inter Variable"),
            weight,
            ..style(30.0)
        };
        s.layout(&"Weight".into(), &style, Constraints::default())
    };
    let thin = weighted(&mut s, 200);
    let black = weighted(&mut s, 900);
    assert!(black.size().width > thin.size().width + 2.0);
    let coords = runs(&black)[0].coords.clone();
    assert!(coords.iter().any(|&c| c != 0));
    assert!(!runs(&black)[0].embolden);
}

#[test]
fn inline_boxes_take_space_and_leave_indices_alone() {
    let mut s = system();
    let text = RichText::new("ab cd").with_box(3, 7, 50.0, 40.0);
    let l = s.layout(&text, &style(16.0), Constraints::default().scaled(1.5));
    let plain = layout(&mut s, "ab cd", 16.0);
    let [placed] = l.boxes() else {
        panic!("one box, got {:?}", l.boxes());
    };
    assert_eq!(placed.id, 7);
    assert_eq!((placed.rect.width, placed.rect.height), (50.0, 40.0));
    // Taller than the line, so it grows the line to its own height and no more.
    assert!((l.size().height - 40.0).abs() < 1.0, "{}", l.size().height);
    assert!(placed.rect.y.abs() < 1.0 && (placed.rect.bottom() - 40.0).abs() < 1.0);
    assert!((l.size().width - plain.size().width - 50.0).abs() < 1.0);
    assert!(l.size().height >= 40.0);

    // The box sits before "c" at byte 3 of the caller's text.
    let before = l.caret_rect(TextPosition::upstream(3));
    let after = l.caret_rect(TextPosition::downstream(3));
    assert!((before.x - placed.rect.x).abs() < 0.5);
    assert!((after.x - placed.rect.right()).abs() < 0.5);
    let end = l.caret_rect(TextPosition::upstream(5));
    let right = Point::new(1000.0, end.center().y);
    assert_eq!(l.hit_test(right).index, 5);
    assert_eq!(glyph_ids(&l).len(), 5, "no glyph for the box itself");
    assert_eq!(l.lines()[0].range, 0..5);
}

#[test]
fn a_box_wraps_like_a_word_and_works_without_text() {
    let mut s = system();
    let text = RichText::new("word").with_box(4, 1, 80.0, 10.0);
    let l = s.layout(&text, &style(16.0), Constraints::width(90.0));
    assert_eq!(l.lines().len(), 2);
    assert!(l.boxes()[0].rect.y > 10.0);
    let alone = RichText::new("").with_box(0, 2, 30.0, 30.0);
    let l = s.layout(&alone, &style(16.0), Constraints::default());
    assert_eq!(l.boxes()[0].rect.width, 30.0);
    assert!(l.size().height >= 30.0);
}

#[test]
fn underline_below_and_strikethrough_through_the_text() {
    let mut s = system();
    let marked = SpanStyle {
        underline: Some(true),
        strikethrough: Some(true),
        color: Some(Color::hex(0x00ff00)),
        ..SpanStyle::default()
    };
    let text = RichText::new("plain marked").with_span(6..12, marked);
    for scale in [1.0, 2.0] {
        let l = s.layout(&text, &style(20.0), Constraints::default().scaled(scale));
        let lines = rects(&l, Point::new(3.3, 0.0));
        let [underline, strike] = &lines[..] else {
            panic!("two rects, got {lines:?}");
        };
        let baseline = (l.first_baseline() * scale).round();
        let under: Rect = underline.shape.rect;
        let through: Rect = strike.shape.rect;
        assert!(under.y >= baseline, "{under:?} baseline {baseline}");
        assert!(through.bottom() < baseline - 4.0 * scale, "{through:?}");
        for rect in [under, through] {
            assert_eq!(rect, rect.round_out().into(), "on whole pixels");
            assert!(rect.height >= 1.0 && rect.height <= 3.0 * scale);
            let start = l.caret_rect(TextPosition::downstream(6)).x * scale + 3.3;
            assert!((rect.x - start).abs() <= 1.0, "{rect:?} {start}");
        }
        assert_eq!(underline.brush, Brush::Solid(Color::hex(0x00ff00)));
    }
}

#[test]
fn an_underline_is_one_line_across_fallback_fonts() {
    let mut s = system();
    let under = SpanStyle {
        underline: Some(true),
        ..SpanStyle::default()
    };
    let text = RichText::new("ab\u{5D0}\u{5D1}cd ").with_span(0..9, under);
    let l = s.layout(&text, &style(20.0), Constraints::default());
    assert_eq!(rects(&l, Point::ZERO).len(), 1);
}

#[test]
fn links_are_found_under_the_pointer() {
    let mut s = system();
    let link = SpanStyle {
        link: Some(42),
        ..SpanStyle::default()
    };
    let text = RichText::new("go here now").with_span(3..7, link);
    let l = s.layout(&text, &style(18.0), Constraints::default());
    let middle = l.selection_rects(3..7)[0].center();
    assert_eq!(l.link_at(middle), Some(42));
    assert_eq!(l.link_at(l.selection_rects(0..2)[0].center()), None);
    assert_eq!(l.link_at(Point::new(middle.x, 500.0)), None);
    assert_eq!(l.link_at(Point::new(5000.0, middle.y)), None);
}

#[test]
fn empty_text_has_a_line_and_a_caret() {
    let mut s = system();
    let full = layout(&mut s, "x", 16.0);
    let empty = layout(&mut s, "", 16.0);
    assert_eq!(empty.size().width, 0.0);
    assert_eq!(empty.size().height, full.size().height);
    assert!(glyph_ids(&empty).is_empty());
    let caret = empty.caret_rect(TextPosition::default());
    assert_eq!((caret.x, caret.height), (0.0, full.size().height));
    assert_eq!(empty.hit_test(Point::new(50.0, 5.0)).index, 0);
    assert!(empty.selection_rects(0..10).is_empty());

    let centered = TextStyle {
        align: TextAlign::Center,
        ..style(16.0)
    };
    let l = s.layout(&"".into(), &centered, Constraints::width(100.0));
    let x = l.caret_rect(TextPosition::default()).x;
    assert!((x - 50.0).abs() <= 3.0, "{x}");
}

#[test]
fn a_trailing_newline_opens_a_line() {
    let mut s = system();
    let l = layout(&mut s, "ab\n", 16.0);
    assert_eq!(l.lines().len(), 2);
    assert_eq!(l.lines()[1].range, 3..3);
    let caret = l.caret_rect(TextPosition::downstream(3));
    assert_eq!(caret.x, 0.0);
    assert!(caret.y >= l.lines()[0].height);
}

#[test]
fn absurd_input_does_not_panic() {
    let mut s = system();
    let style = TextStyle {
        size: f32::NAN,
        letter_spacing: f32::INFINITY,
        weight: 0,
        max_lines: Some(0),
        line_height: LineHeight::Factor(-3.0),
        ..style(16.0)
    };
    let text = RichText::new("a\0b\r\n\u{202E}c\u{FFFC}")
        .with_box(99, 1, f32::NAN, -5.0)
        .with_span(0..0, SpanStyle::default());
    for max_width in [
        None,
        Some(0.0),
        Some(-1.0),
        Some(f32::NAN),
        Some(f32::INFINITY),
    ] {
        let c = Constraints {
            max_width,
            scale: f32::NAN,
        };
        let l = s.layout(&text, &style, c);
        assert!(l.size().width.is_finite() && l.size().height.is_finite());
        l.hit_test(Point::new(f32::NAN, f32::INFINITY));
        l.caret_rect(TextPosition::upstream(usize::MAX));
        l.selection_rects(0..usize::MAX);
    }
}

#[test]
fn repeated_calls_and_new_styles_are_not_confused_by_the_cache() {
    let mut s = system();
    let text = RichText::from("cache me");
    let narrow = s.layout(&text, &style(16.0), Constraints::width(50.0));
    let wide = s.layout(&text, &style(16.0), Constraints::width(500.0));
    let again = s.layout(&text, &style(16.0), Constraints::width(50.0));
    assert_eq!((narrow.lines().len(), wide.lines().len()), (2, 1));
    assert_eq!(again.lines().len(), 2);
    assert!(
        s.layout(&text, &style(32.0), Constraints::default())
            .size()
            .width
            > 100.0
    );
    let red = TextStyle {
        color: Color::hex(0xff0000),
        ..style(16.0)
    };
    let l = s.layout(&text, &red, Constraints::width(50.0));
    assert_eq!(runs(&l)[0].brush, Brush::Solid(Color::hex(0xff0000)));
    // Far more texts than the cache holds.
    for i in 0..2000 {
        let l = s.layout(
            &format!("row {i}").into(),
            &style(14.0),
            Constraints::default(),
        );
        assert!(l.size().width > 0.0);
    }
    let fresh = s.layout(&text, &style(16.0), Constraints::width(50.0));
    assert_eq!(fresh.size(), narrow.size());
}

/// The box and the baseline of one line holding "Hx " and a box of `height`.
fn boxed(s: &mut TextSystem, height: f32, align: BoxAlign, scale: f32) -> (Rect, f32, f32) {
    let mut text = RichText::new("Hx ").with_box(3, 1, 20.0, height);
    text.boxes[0].align = align;
    let l = s.layout(&text, &style(16.0), Constraints::default().scaled(scale));
    (l.boxes()[0].rect, l.first_baseline(), l.size().height)
}

#[test]
fn a_box_that_fits_never_changes_the_line_height() {
    let mut s = system();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let plain = s
            .layout(
                &"Hx ".into(),
                &style(16.0),
                Constraints::default().scaled(scale),
            )
            .size()
            .height;
        for align in [
            BoxAlign::Baseline,
            BoxAlign::OwnBaseline(13.0),
            BoxAlign::OwnBaseline(0.0),
            BoxAlign::XHeight,
            BoxAlign::CapHeight,
            BoxAlign::Top,
            BoxAlign::Bottom,
        ] {
            for height in [4.0, 12.0, 16.0, 18.0, plain.floor()] {
                let (rect, _, line) = boxed(&mut s, height, align, scale);
                assert_eq!(line, plain, "{align:?} {height} at {scale}");
                assert!(
                    rect.y >= -0.5 && rect.bottom() <= line + 0.5,
                    "{align:?} {height} at {scale}: {rect:?} in {line}"
                );
            }
        }
    }
}

#[test]
fn box_alignment_places_the_box_against_the_letters() {
    let mut s = system();
    for scale in [1.0, 1.25, 1.5] {
        let (rect, baseline, _) = boxed(&mut s, 8.0, BoxAlign::Baseline, scale);
        assert!(
            (rect.bottom() - baseline).abs() <= 0.5 / scale,
            "{rect:?} {baseline}"
        );
        let (own, baseline, _) = boxed(&mut s, 16.0, BoxAlign::OwnBaseline(13.0), scale);
        assert!(
            (own.y + 13.0 - baseline).abs() <= 1.0 / scale,
            "{own:?} {baseline} at {scale}"
        );
        // Inter: x-height 0.546 em, capital height 0.727 em.
        let (x, baseline, _) = boxed(&mut s, 12.0, BoxAlign::XHeight, scale);
        let middle = baseline - 16.0 * 0.546 / 2.0;
        assert!(
            (x.center().y - middle).abs() <= 1.0 / scale,
            "{x:?} {middle}"
        );
        let (cap, baseline, _) = boxed(&mut s, 12.0, BoxAlign::CapHeight, scale);
        let middle = baseline - 16.0 * 0.727 / 2.0;
        assert!(
            (cap.center().y - middle).abs() <= 1.0 / scale,
            "{cap:?} {middle}"
        );
        assert!(cap.center().y < x.center().y);
        let (top, _, _) = boxed(&mut s, 6.0, BoxAlign::Top, scale);
        assert!(top.y.abs() < 0.5);
        let (bottom, _, line) = boxed(&mut s, 6.0, BoxAlign::Bottom, scale);
        assert!((bottom.bottom() - line).abs() <= 1.0 / scale);
    }
}

#[test]
fn exact_box_places_hold_and_the_line_grows() {
    let mut s = system();
    for scale in [1.0, 1.25, 1.5] {
        let near = |a: f32, b: f32| (a - b).abs() <= 1.0 / scale;
        let (_, _, plain) = boxed(&mut s, 1.0, BoxAlign::Baseline, scale);
        for by in [-20.0, -4.0, 0.0, 5.0, 24.0] {
            let align = BoxAlign::Raised { baseline: 9.0, by };
            let (rect, baseline, line) = boxed(&mut s, 12.0, align, scale);
            assert!(
                near(rect.y + 9.0, baseline - by),
                "{by}: {rect:?} {baseline}"
            );
            assert!(
                rect.y >= -0.5 && rect.bottom() <= line + 0.5,
                "{by}: {rect:?} in {line}"
            );
            match by.abs() {
                0.0 => assert_eq!(line, plain),
                20.0.. => assert!(line > plain + 8.0, "{by}: {line} {plain}"),
                _ => {}
            }
        }
        for height in [8.0, 60.0] {
            let (rect, baseline, line) = boxed(&mut s, height, BoxAlign::Middle, scale);
            let middle = baseline - 16.0 * 0.546 / 2.0;
            assert!(near(rect.center().y, middle), "{rect:?} {middle}");
            assert!(rect.y >= -0.5 && rect.bottom() <= line + 0.5);
        }
    }
}

#[test]
fn wrap_balance_evens_lines_and_keeps_center_alignment() {
    let mut s = system();
    let heading = "An introduction to crisp layout and calm typography";
    let base = TextStyle {
        align: mara_text::TextAlign::Center,
        ..style(16.0)
    };
    let balanced_style = TextStyle {
        wrap_style: mara_text::WrapStyle::Balance,
        ..base.clone()
    };
    let width = 300.0;
    let greedy = s.layout(&heading.into(), &base, Constraints::width(width));
    let balanced = s.layout(&heading.into(), &balanced_style, Constraints::width(width));
    assert_eq!(balanced.lines().len(), greedy.lines().len());
    assert!(balanced.lines().len() >= 2);
    let spread = |l: &mara_text::TextLayout| {
        let min = l
            .lines()
            .iter()
            .map(|line| line.width)
            .fold(f32::MAX, f32::min);
        let max = l
            .lines()
            .iter()
            .map(|line| line.width)
            .fold(0.0_f32, f32::max);
        max - min
    };
    assert!(
        spread(&balanced) < spread(&greedy),
        "balanced spread {} should be < greedy {}",
        spread(&balanced),
        spread(&greedy)
    );
    // Every centered line stays centered within the outer width.
    for line in balanced.lines() {
        let center = line.x + line.width * 0.5;
        assert!(
            (center - width * 0.5).abs() <= 1.5,
            "line center {center} expected ~{}",
            width * 0.5
        );
    }
}

#[test]
fn wrap_pretty_avoids_single_word_last_line() {
    let mut s = system();
    // Pick a width where greedy leaves one short word on the last line.
    let copy = "Use the command palette to jump between rooms, people and settings quickly.";
    let normal = style(14.0);
    let pretty = TextStyle {
        wrap_style: mara_text::WrapStyle::Pretty,
        ..normal.clone()
    };
    let mut tested = 0;
    for w in (180..360).step_by(4) {
        let g = s.layout(&copy.into(), &normal, Constraints::width(w as f32));
        if g.lines().len() >= 2 {
            let last = &copy[g.lines().last().unwrap().range.clone()];
            if !last.trim().contains(char::is_whitespace) {
                let p = s.layout(&copy.into(), &pretty, Constraints::width(w as f32));
                assert_eq!(p.lines().len(), g.lines().len(), "width {w}");
                let plast = &copy[p.lines().last().unwrap().range.clone()];
                assert!(
                    plast.trim().contains(char::is_whitespace),
                    "width {w}: pretty still left orphan {plast:?} (greedy had {last:?})"
                );
                tested += 1;
            }
        }
    }
    assert!(tested > 0, "no greedy single-word width found in range");
}

#[test]
fn tabular_nums_gives_digits_equal_widths() {
    // The subsetted test Inter fonts strip OpenType GSUB tables; use a real system font
    // with `tnum` when available so the test verifies HarfRust actually applies the feature.
    let font_path = [
        "/usr/share/fonts/truetype/lato/Lato-Regular.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).exists());
    let Some(font_path) = font_path else {
        return;
    };
    let data = std::fs::read(font_path).expect("read system font");
    let mut s = TextSystem::with_fonts_only(vec![data]);
    let prop = TextStyle {
        family: SharedStr::from_static("sans-serif"),
        size: 16.0,
        ..Default::default()
    };
    let tab = TextStyle {
        tabular_nums: true,
        ..prop.clone()
    };
    let p1 = s.layout(&"11111111".into(), &prop, Constraints::default());
    let p8 = s.layout(&"88888888".into(), &prop, Constraints::default());
    let w1 = s.layout(&"11111111".into(), &tab, Constraints::default());
    let w8 = s.layout(&"88888888".into(), &tab, Constraints::default());
    let diff = (w1.size().width - w8.size().width).abs();
    assert!(
        diff <= 1.0,
        "tabular digits differed: 1s={}, 8s={} (proportional: {} vs {})",
        w1.size().width,
        w8.size().width,
        p1.size().width,
        p8.size().width
    );
}
