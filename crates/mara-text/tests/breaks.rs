//! Soft hyphens and the choice of where lines may break.

use mara_scene::{Op, Scene};
use mara_text::{
    Constraints, LineBreaks, RichText, SpanStyle, TextAlign, TextLayout, TextOptions, TextPosition,
    TextStyle, TextSystem, WrapStyle,
};
use mara_types::{Color, Point};
use std::sync::Arc;

fn system() -> TextSystem {
    let font = |name| std::fs::read(format!("../../assets/test-fonts/{name}")).expect("font");
    TextSystem::with_fonts_only(vec![
        font("Inter-Regular.ttf"),
        font("NotoSansArabic-Regular.ttf"),
    ])
}

fn style(align: TextAlign) -> TextStyle {
    TextStyle {
        align,
        ..Default::default()
    }
}

/// Left and right end of the glyphs painted on each line.
fn ink(layout: &TextLayout) -> Vec<(f32, f32, usize)> {
    let mut scene = Scene::new((10, 10), Color::WHITE);
    layout.paint(Point::ZERO, &mut scene);
    let mut lines: Vec<(f32, f32, usize)> = vec![(f32::MAX, f32::MIN, 0); layout.lines().len()];
    for op in scene.ops() {
        let Op::Glyphs(run) = op else { continue };
        for g in run.glyphs.iter() {
            let y = g.y / layout.scale();
            let n = layout.lines().partition_point(|l| l.top + l.height <= y);
            let line = &mut lines[n];
            let x = g.x / layout.scale();
            *line = (line.0.min(x), line.1.max(x), line.2 + 1);
        }
    }
    lines
}

const WORDS: &str = "The un\u{AD}for\u{AD}get\u{AD}ta\u{AD}ble har\u{AD}bor mas\u{AD}ter \
    re\u{AD}mem\u{AD}bered ev\u{AD}ery in\u{AD}di\u{AD}vid\u{AD}ual light\u{AD}house";

#[test]
fn a_soft_hyphen_shows_only_where_a_line_ends_and_always_fits() {
    let mut s = system();
    let text: RichText = WORDS.into();
    let sign = s
        .layout(&"-".into(), &style(TextAlign::Left), Constraints::default())
        .size()
        .width;
    let mut shown = 0;
    for align in [
        TextAlign::Start,
        TextAlign::Center,
        TextAlign::End,
        TextAlign::Justify,
    ] {
        for scale in [1.0, 1.25] {
            for width in 70..200 {
                let width = width as f32;
                let layout = s.layout(
                    &text,
                    &style(align),
                    Constraints::width(width).scaled(scale),
                );
                let plain = s.layout(
                    &text,
                    &style(TextAlign::Left),
                    Constraints::width(width).scaled(scale),
                );
                for (n, line) in layout.lines().iter().enumerate() {
                    let part = &WORDS[line.range.clone()];
                    assert_eq!(
                        line.range,
                        plain.lines()[n].range,
                        "alignment moves no break"
                    );
                    let hyphen = usize::from(part.ends_with('\u{AD}'));
                    shown += hyphen;
                    let letters = part.trim_end().chars().filter(|c| *c != '\u{AD}').count();
                    let (_, end, painted) = ink(&layout)[n];
                    // Spaces and soft hyphens may have glyphs without ink.
                    assert!(painted >= letters + hyphen, "{part:?}: {painted}");
                    assert!(
                        line.x >= -0.01 && line.x + line.width <= width + 0.01,
                        "{part:?} {line:?} in {width}"
                    );
                    let last = n + 1 == layout.lines().len();
                    let right = line.x + line.width;
                    match align {
                        TextAlign::Center => assert!((line.x - (width - right)).abs() < 0.1),
                        TextAlign::End => assert!((right - width).abs() < 0.1),
                        // The gaps of a justified line are not part of its width.
                        TextAlign::Justify
                            if !last && hyphen == 1 && part.trim_end().contains(' ') =>
                        {
                            let right = end + sign;
                            assert!((right - width).abs() < 1.5, "{part:?}: {right} of {width}");
                        }
                        _ => assert!(line.x.abs() < 0.1),
                    }
                }
            }
        }
    }
    assert!(shown > 500, "{shown}");
}

#[test]
fn lines_end_as_late_as_their_hyphen_allows() {
    let mut s = system();
    let base = style(TextAlign::Left);
    let hyphen = s
        .layout(&"-".into(), &base, Constraints::default())
        .size()
        .width;
    for width in 70..160 {
        let layout = s.layout(&WORDS.into(), &base, Constraints::width(width as f32));
        for pair in layout.lines().windows(2) {
            let rest = &WORDS[pair[1].range.clone()];
            // The next piece, up to its own soft hyphen or space.
            let end = rest.find(['\u{AD}', ' ']).unwrap_or(rest.len());
            let soft = rest[end..].starts_with('\u{AD}');
            let start = pair[0].range.start;
            let longer = &WORDS[start..pair[1].range.start + end];
            let needs = s
                .layout(&longer.into(), &base, Constraints::default())
                .size()
                .width
                + if soft { hyphen } else { 0.0 };
            assert!(needs > width as f32 - 1.5, "{longer:?} would fit {width}");
        }
    }
}

#[test]
fn an_unused_soft_hyphen_changes_nothing() {
    let mut s = system();
    let base = style(TextAlign::Left);
    // Kerned letters around it, and Arabic ones that join across it.
    for text in [
        WORDS,
        "\u{645}\u{631}\u{62D}\u{628}\u{AD}\u{627}\u{644}\u{639}\u{AD}\u{645}",
    ] {
        let with = s.layout(&text.into(), &base, Constraints::default());
        let without = text.replace('\u{AD}', "");
        let without = s.layout(&without.into(), &base, Constraints::default());
        let widths = (with.lines()[0].width, without.lines()[0].width);
        assert!((widths.0 - widths.1).abs() < 0.01, "{text}: {widths:?}");
    }
}

#[test]
fn a_right_to_left_line_has_its_hyphen_on_the_left() {
    let mut s = system();
    let text = "مرحبا\u{AD}بالعالم";
    let layout = s.layout(
        &text.into(),
        &style(TextAlign::Start),
        Constraints::width(60.0),
    );
    let first = &layout.lines()[0];
    assert!(text[first.range.clone()].ends_with('\u{AD}'), "{first:?}");
    assert!((first.x + first.width - 60.0).abs() < 0.1, "{first:?}");
    let end = layout.caret_rect(TextPosition::upstream(first.range.end)).x;
    assert!(
        end > first.x + 3.0,
        "the hyphen is left of {end}: {first:?}"
    );
}

#[test]
fn a_new_width_gives_the_lines_of_a_new_layout() {
    let mut s = system();
    for wrap_style in [WrapStyle::Normal, WrapStyle::Balance, WrapStyle::Pretty] {
        let base = TextStyle {
            wrap_style,
            ..style(TextAlign::Left)
        };
        let mut layout = s.layout(&WORDS.into(), &base, Constraints::width(300.0));
        for width in [90.0, 140.0, 71.0, 220.0] {
            layout = s.relayout(layout, &WORDS.into(), &base, Constraints::width(width));
            let fresh = system().layout(&WORDS.into(), &base, Constraints::width(width));
            assert_eq!(layout.lines(), fresh.lines(), "{wrap_style:?} {width}");
        }
        let fitted = layout.size().width;
        let again = s.layout(&WORDS.into(), &base, Constraints::width(fitted));
        assert_eq!(again.size(), layout.size(), "{wrap_style:?}");
    }
}

#[test]
fn an_ellipsis_still_cuts_text_with_soft_hyphens() {
    let mut s = system();
    let base = TextStyle {
        max_lines: Some(2),
        ellipsis: true,
        ..style(TextAlign::Left)
    };
    for width in 60..160 {
        let layout = s.layout(&WORDS.into(), &base, Constraints::width(width as f32));
        assert!(layout.lines().len() <= 2 && layout.size().width <= width as f32 + 0.01);
        assert!(layout.is_truncated());
    }
}

fn breaking(breaks: LineBreaks) -> TextStyle {
    TextStyle {
        options: Some(Arc::new(TextOptions {
            breaks: Some(breaks),
            ..Default::default()
        })),
        ..style(TextAlign::Left)
    }
}

#[test]
fn lines_break_where_they_are_allowed_to() {
    let mut s = system();
    let text = "serial 8842917730015526";
    let mut lines = |breaks, width| -> Vec<String> {
        let layout = s.layout(&text.into(), &breaking(breaks), Constraints::width(width));
        let lines = layout.lines().iter();
        lines.map(|l| text[l.range.clone()].to_owned()).collect()
    };
    let words = lines(LineBreaks::Words, 100.0);
    assert_eq!(words[0], "serial ");
    assert!(words.len() == 3, "{words:?}");
    let anywhere = lines(LineBreaks::Anywhere, 100.0);
    assert!(anywhere[0].starts_with("serial 88"), "{anywhere:?}");
    assert_eq!(
        lines(LineBreaks::KeepWords, 100.0),
        ["serial ", "8842917730015526"]
    );
    assert_eq!(lines(LineBreaks::Never, 100.0), [text]);
}

#[test]
fn a_kept_span_moves_to_the_next_line_as_a_whole() {
    let mut s = system();
    let text = "The parcel weighs 12 kg now";
    let at = text.find("12 kg").expect("there");
    let keep = SpanStyle {
        options: breaking(LineBreaks::Never).options,
        ..Default::default()
    };
    let rich = RichText::new(text).with_span(at..at + 5, keep);
    let base = style(TextAlign::Left);
    let mut split = 0;
    for width in 50..220 {
        let c = Constraints::width(width as f32);
        let ends = |l: &TextLayout| l.lines().iter().any(|l| l.range.end == at + 3);
        split += usize::from(ends(&s.layout(&text.into(), &base, c)));
        assert!(!ends(&s.layout(&rich, &base, c)), "{width}");
    }
    assert!(split > 5, "{split}");
}
