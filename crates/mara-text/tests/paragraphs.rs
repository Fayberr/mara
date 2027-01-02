//! Paragraphs stacked one by one answer like one layout of the whole text.

mod common;

use common::*;
use mara_scene::Scene;
use mara_text::{
    Affinity, Constraints, Motion, PaintLayer, RichText, SpanStyle, TextAlign, TextEditor,
    TextLayout, TextPosition, TextStyle, TextSystem,
};
use mara_types::{Color, Point, Rect};

const TEXT: &str = "The low route is usable for an hour.\n\nBring the flask, and the spare \
                    batteries from the blue cupboard by the door.\nOK\n";

fn rich() -> RichText {
    let bold = SpanStyle {
        weight: Some(700),
        ..SpanStyle::default()
    };
    let big = SpanStyle {
        size: Some(24.0),
        ..SpanStyle::default()
    };
    // One span crosses the empty line into the second paragraph.
    RichText::new(TEXT)
        .with_span(30..44, bold)
        .with_span(48..53, big)
        .with_box(4, 7, 30.0, 12.0)
        .with_box(60, 8, 20.0, 30.0)
}

fn both(s: &mut TextSystem, text: &RichText, style: &TextStyle, width: f32) -> [TextLayout; 2] {
    let c = Constraints::width(width);
    [
        s.layout(text, style, c),
        s.layout_paragraphs(text, style, c),
    ]
}

fn close(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() < 0.01
        && (a.y - b.y).abs() < 1.01
        && (a.width - b.width).abs() < 0.01
        && (a.height - b.height).abs() < 1.01
}

#[test]
fn stacked_paragraphs_have_the_lines_carets_and_boxes_of_one_layout() {
    let mut s = system();
    let [one, many] = both(&mut s, &rich(), &style(16.0), 220.0);
    assert_eq!(one.lines().len(), many.lines().len());
    assert!(one.lines().len() > 6, "wrapped");
    for (a, b) in one.lines().iter().zip(many.lines()) {
        assert_eq!(a.range, b.range, "{a:?} {b:?}");
        assert!((a.baseline - b.baseline).abs() < 1.01, "{a:?} {b:?}");
        assert!((a.width - b.width).abs() < 0.01, "{a:?} {b:?}");
    }
    assert!((one.size().height - many.size().height).abs() < 1.01);
    assert!((one.size().width - many.size().width).abs() < 0.01);
    assert_eq!(one.boxes().len(), many.boxes().len());
    for (a, b) in one.boxes().iter().zip(many.boxes()) {
        assert_eq!(a.id, b.id);
        assert!(close(a.rect, b.rect), "{a:?} {b:?}");
    }
    for index in (0..=TEXT.len()).filter(|&i| TEXT.is_char_boundary(i)) {
        for affinity in [Affinity::Upstream, Affinity::Downstream] {
            let pos = TextPosition::new(index, affinity);
            let (a, b) = (one.caret_rect(pos), many.caret_rect(pos));
            assert!(close(a, b), "caret {pos:?}: {a:?} {b:?}");
        }
    }
}

#[test]
fn selections_and_hits_match_one_layout() {
    let mut s = system();
    let [one, many] = both(&mut s, &rich(), &style(16.0), 220.0);
    for (start, end) in [
        (0, 3),
        (10, 40),
        (30, 38),
        (36, 37),
        (36, 39),
        (0, TEXT.len()),
        (TEXT.len() - 3, TEXT.len()),
        (20, 90),
    ] {
        let (a, b) = (
            one.selection_rects(start..end),
            many.selection_rects(start..end),
        );
        assert_eq!(a.len(), b.len(), "{start}..{end}: {a:?} {b:?}");
        for (a, b) in a.iter().zip(&b) {
            assert!(close(*a, *b), "{start}..{end}: {a:?} {b:?}");
        }
    }
    let size = many.size();
    let mut y = -10.0;
    while y < size.height + 10.0 {
        let mut x = -10.0;
        while x < 240.0 {
            let p = Point::new(x, y);
            // Near a line border the two may round to different lines.
            let near = many
                .lines()
                .iter()
                .any(|l| (p.y - l.top).abs() < 2.0 || (p.y - l.top - l.height).abs() < 2.0);
            if !near {
                assert_eq!(one.hit_test(p).index, many.hit_test(p).index, "at {p:?}");
            }
            x += 7.0;
        }
        y += 5.0;
    }
}

#[test]
fn painting_stacked_paragraphs_draws_the_same_pixels_of_glyphs() {
    let mut s = system();
    let [one, many] = both(&mut s, &rich(), &style(16.0), 220.0);
    let glyphs = |layout: &TextLayout| {
        let mut all: Vec<(u32, i64, i64)> = runs(layout)
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .map(|g| (g.id, (g.x * 100.0).round() as i64, g.y.round() as i64))
            .collect();
        all.sort_unstable();
        all
    };
    let (a, b) = (glyphs(&one), glyphs(&many));
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(&b) {
        assert!(
            a.0 == b.0 && a.1 == b.1 && (a.2 - b.2).abs() <= 1,
            "{a:?} {b:?}"
        );
    }
    // Only paragraphs near the rows asked for are painted.
    let mut part = Scene::new((1, 1), Color::WHITE);
    many.paint_rows(Point::ZERO, 0.0, 10.0, PaintLayer::Text, &mut part);
    let mut whole = Scene::new((1, 1), Color::WHITE);
    many.paint(Point::ZERO, &mut whole);
    assert!(part.ops().len() < whole.ops().len());
    assert!(!part.ops().is_empty());
}

#[test]
fn arrows_cross_paragraphs_like_in_one_layout() {
    let mut s = system();
    let text = "ab\ncd\n\nef";
    let c = Constraints::width(200.0);
    let mut editor = TextEditor::new(text);
    editor.set_selection(0, 0);
    let mut seen = vec![0];
    for _ in 0..12 {
        let layout = s.layout_paragraphs(&editor.rich_text(), &style(16.0), c);
        editor.move_caret(&layout, Motion::Right, false);
        seen.push(editor.focus().index);
    }
    assert_eq!(seen, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 9, 9]);
    seen.clear();
    for _ in 0..10 {
        let layout = s.layout_paragraphs(&editor.rich_text(), &style(16.0), c);
        editor.move_caret(&layout, Motion::Left, false);
        seen.push(editor.focus().index);
    }
    assert_eq!(seen, [8, 7, 6, 5, 4, 3, 2, 1, 0, 0]);
}

#[test]
fn each_paragraph_has_its_own_direction() {
    let mut s = system();
    let text = "שלום עולם\nhello\nשלום\n";
    let c = Constraints::width(200.0);
    let layout = s.layout_paragraphs(&text.into(), &style(16.0), c);
    let lines = layout.lines();
    assert_eq!(lines.len(), 4);
    let right = |i: usize| lines[i].x + lines[i].width;
    assert!(right(0) > 199.0 && right(2) > 199.0, "{lines:?}");
    assert!(lines[1].x < 1.0, "{lines:?}");
    // The empty last line goes the way of the text above it.
    let caret = layout.caret_rect(TextPosition::downstream(text.len()));
    assert!(caret.x > 190.0, "{caret:?}");

    let mut editor = TextEditor::new(text);
    let end_of_first = "שלום עולם".len();
    editor.set_selection(end_of_first, end_of_first);
    // In a right to left line, left is forward, into the next paragraph.
    editor.move_caret(&layout, Motion::Left, false);
    assert_eq!(editor.focus().index, end_of_first + 1);
    // Right in the left to right one goes back, to the end of the first.
    editor.move_caret(&layout, Motion::Left, false);
    assert_eq!(editor.focus().index, end_of_first);
}

#[test]
fn without_a_width_alignment_is_relative_to_the_longest_paragraph() {
    let mut s = system();
    let mut centered = style(16.0);
    centered.align = TextAlign::Center;
    let c = Constraints::default();
    let layout = s.layout_paragraphs(&"a much longer line\nab".into(), &centered, c);
    let lines = layout.lines();
    let middle = |i: usize| lines[i].x + lines[i].width / 2.0;
    assert!((middle(0) - middle(1)).abs() < 1.0, "{lines:?}");
}

/// Edits, other widths and going back give what a system that never saw the text gives.
#[test]
fn a_document_edited_many_times_lies_like_a_fresh_one() {
    let lines = [
        "short",
        "",
        "a line that is long enough to be wrapped at the narrower widths",
        "שלום עולם",
        "ends in spaces     ",
        "tab\there",
    ];
    let aligns = [TextAlign::Start, TextAlign::Center, TextAlign::Justify];
    let mut seed = 7_u32;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % below
    };
    let mut used = system();
    let mut text = "first\nsecond\nthird".to_owned();
    for step in 0..120 {
        let at = (0..=next(text.len() + 1))
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        match next(4) {
            0 => text.insert(at, 'x'),
            1 => text.insert_str(at, &format!("\n{}\n", lines[next(lines.len())])),
            2 => text.replace_range(text.floor_char_boundary(at.saturating_sub(9))..at, ""),
            _ => {}
        }
        let mut rich = RichText::new(text.clone());
        if step % 3 == 0 && !text.is_empty() {
            let bold = SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            };
            let start = text.floor_char_boundary(next(text.len()));
            let end = text.floor_char_boundary((start + 12).min(text.len()));
            rich = rich
                .with_span(start..end, bold)
                .with_box(at, 3, 20.0, 12.0);
        }
        let style = TextStyle {
            align: aligns[next(20).min(2)],
            ..style(16.0)
        };
        let c = match next(4) {
            0 => Constraints::default(),
            1 => Constraints::width(90.0),
            2 => Constraints::width(91.5),
            _ => Constraints::width(300.0),
        };
        let a = used.layout_paragraphs(&rich, &style, c);
        let b = system().layout_paragraphs(&rich, &style, c);
        assert_eq!(a.size(), b.size(), "step {step}");
        assert_eq!(a.min_content_width(), b.min_content_width(), "step {step}");
        assert_eq!(
            format!("{:?}{:?}", a.lines(), a.boxes()),
            format!("{:?}{:?}", b.lines(), b.boxes()),
            "step {step}"
        );
        let painted = |layout: &TextLayout| {
            let mut all = Vec::new();
            for run in runs(layout) {
                all.extend(run.glyphs.iter().map(|g| (g.id, g.x, g.y)));
            }
            all
        };
        assert_eq!(painted(&a), painted(&b), "step {step}");
        for index in (0..=text.len()).step_by(5) {
            let pos = TextPosition::downstream(index);
            assert_eq!(a.caret_rect(pos), b.caret_rect(pos), "step {step}");
        }
    }
}
