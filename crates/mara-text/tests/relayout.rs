//! A paragraph moved to another width must be the one a fresh layout makes, down to the
//! glyph positions and every answer it gives, without being shaped again.

mod common;

use mara_scene::Scene;
use mara_text::{
    Constraints, RichText, SpanStyle, TextAlign, TextLayout, TextPosition, TextStyle, TextSystem,
    TextWrap, WrapStyle,
};
use mara_types::{Color, Point};
use std::fmt::Write;
use std::num::NonZeroU8;

/// Everything a layout shows or answers.
fn describe(layout: &TextLayout) -> String {
    let mut out = String::new();
    let size = layout.size();
    let _ = writeln!(
        out,
        "size {size:?} min {} truncated {} rtl {} scale {}",
        layout.min_content_width(),
        layout.is_truncated(),
        layout.is_rtl(),
        layout.scale()
    );
    let _ = writeln!(out, "lines {:?}", layout.lines());
    let _ = writeln!(out, "boxes {:?}", layout.boxes());
    for group in 1..=2 {
        let rect = NonZeroU8::new(group).and_then(|g| layout.group_rect(g));
        let _ = writeln!(out, "group {group} {rect:?}");
    }
    let mut scene = Scene::new((1, 1), Color::WHITE);
    layout.paint(Point::new(3.25, 7.5), &mut scene);
    let _ = writeln!(out, "paint {:?}", scene.ops());

    let text = layout.text();
    let marks: Vec<usize> = (0..=text.len())
        .filter(|&i| text.is_char_boundary(i))
        .collect();
    for &i in &marks {
        let up = layout.caret_rect(TextPosition::upstream(i));
        let down = layout.caret_rect(TextPosition::downstream(i));
        let _ = writeln!(out, "caret {i} {up:?} {down:?}");
    }
    for (n, &from) in marks.iter().enumerate().step_by(3) {
        for &to in marks.iter().skip(n + 1).step_by(5) {
            let _ = writeln!(
                out,
                "select {from}..{to} {:?}",
                layout.selection_rects(from..to)
            );
        }
    }
    let mut y = -4.0;
    while y < size.height + 8.0 {
        let mut x = -6.0;
        while x < size.width + 12.0 {
            let p = Point::new(x, y);
            let _ = write!(out, "hit {:?} {:?};", layout.hit_test(p), layout.link_at(p));
            x += 5.5;
        }
        y += 6.5;
    }
    number_fonts(&out)
}

/// Each system numbers fonts as it first meets them, so they are numbered again here by
/// their first appearance. A run that changes its font still shows.
fn number_fonts(description: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    let mut parts = description.split("FontId(");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (id, rest) = part.split_once(')').unwrap_or((part, ""));
        let at = seen.iter().position(|&s| s == id).unwrap_or_else(|| {
            seen.push(id);
            seen.len() - 1
        });
        let _ = write!(out, "Font#{at}{rest}");
    }
    out
}

#[track_caller]
fn assert_same(moved: &TextLayout, fresh: &TextLayout, context: &str) {
    let (moved, fresh) = (describe(moved), describe(fresh));
    if moved != fresh {
        let at = moved
            .bytes()
            .zip(fresh.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(moved.len().min(fresh.len()));
        let from = moved.floor_char_boundary(at.saturating_sub(120));
        let near = |s: &str| s[from..s.floor_char_boundary((at + 200).min(s.len()))].to_owned();
        panic!(
            "{context}\n moved: {}\n fresh: {}",
            near(&moved),
            near(&fresh)
        );
    }
}

fn styled(text: &str) -> RichText {
    let mid = text.floor_char_boundary(text.len() / 3);
    let end = text.floor_char_boundary(text.len() * 2 / 3);
    let mut rich = RichText::new(text.to_owned());
    if mid < end {
        rich = rich.with_span(
            mid..end,
            SpanStyle {
                size: Some(19.0),
                weight: Some(700),
                underline: Some(true),
                background: Some(Color::hex(0xffee00)),
                link: Some(9),
                paint_group: NonZeroU8::new(1),
                ..SpanStyle::default()
            },
        );
    }
    rich
}

fn corpus() -> Vec<RichText> {
    let plain = [
        "",
        "ok",
        "two words",
        "trailing spaces    ",
        "The tide comes in over the flats and the harbor fills while the boats wait.",
        "السفينة تنتظر المد حتى تغادر الميناء في الصباح الباكر",
        "שלום לכולם, this line mixes Hebrew with Latin words ועוד קצת עברית",
        "Latin then العربية then Latin again 123 (456) then עברית.",
        "潮が満ちるのを待って船は港を出る。潮汐表を確認してください。",
        "family 👨‍👩‍👧‍👦 and flags 🇩🇪🇯🇵 wave 👋🏽 done",
        "Donaudampfschifffahrtsgesellschaftskapitänsmützenhalterung",
        "a\tb\tcolumn\t\ttabs here",
        "first line\nsecond, much longer line that has to wrap somewhere\n\nlast\n",
        "hy\u{ad}phen\u{ad}ation oppor\u{ad}tuni\u{ad}ties inside long\u{ad}er words",
        "office affluent fjord ffi fl AVATAR To Wa",
    ];
    let mut texts: Vec<RichText> = plain.iter().map(|&t| t.into()).collect();
    texts.extend(plain.iter().skip(4).map(|&t| styled(t)));
    texts.push(
        RichText::new("a box \u{fffc} stands here and another one right after this word")
            .with_box(6, 4, 30.0, 26.0)
            .with_box(40, 5, 90.0, 12.0),
    );
    texts
}

fn styles() -> Vec<(&'static str, TextStyle)> {
    let base = common::style(14.0);
    let with = |f: fn(&mut TextStyle)| {
        let mut style = common::style(14.0);
        f(&mut style);
        style
    };
    vec![
        ("start", base),
        ("left", with(|s| s.align = TextAlign::Left)),
        ("right", with(|s| s.align = TextAlign::Right)),
        ("end", with(|s| s.align = TextAlign::End)),
        ("center", with(|s| s.align = TextAlign::Center)),
        ("justify", with(|s| s.align = TextAlign::Justify)),
        ("balance", with(|s| s.wrap_style = WrapStyle::Balance)),
        ("pretty", with(|s| s.wrap_style = WrapStyle::Pretty)),
        ("max lines", with(|s| s.max_lines = Some(2))),
        ("ellipsis", with(|s| s.ellipsis = true)),
        (
            "two lines, ellipsis",
            with(|s| (s.max_lines, s.ellipsis) = (Some(2), true)),
        ),
        ("no wrap", with(|s| s.wrap = TextWrap::NoWrap)),
        (
            "no wrap, ellipsis",
            with(|s| (s.wrap, s.ellipsis) = (TextWrap::NoWrap, true)),
        ),
    ]
}

/// A small fixed sequence, so that a failure can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }

    /// Any width, and often one right at an edge of the lines there are now.
    fn width(&mut self, now: &TextLayout) -> Option<f32> {
        let content = now.size().width;
        match self.below(10) {
            0 => None,
            1 => Some(content),
            2 => Some((content - 0.25).max(0.0)),
            3 => Some(content + 0.25),
            4 => Some(now.min_content_width()),
            5 => Some(self.below(40) as f32),
            _ => Some(self.below(5200) as f32 / 8.0),
        }
    }
}

/// Fills the shared cache with other texts, so that the next layout is held by nobody else.
fn push_out(system: &mut TextSystem) {
    for i in 0..520 {
        system.layout(
            &format!("other {i}").into(),
            &common::style(9.0),
            Constraints::default(),
        );
    }
}

#[test]
fn a_moved_layout_is_a_fresh_one() {
    let mut moving = common::system();
    let mut fresh = common::system();
    let mut random = Random(0x5eed);
    for (t, text) in corpus().iter().enumerate() {
        for (s, (name, style)) in styles().iter().enumerate() {
            let scale = [1.0, 1.25, 2.0][(t + s) % 3];
            let at = |width: Option<f32>| Constraints {
                max_width: width,
                scale,
            };
            let start = at(Some(240.0));
            let mut layout = moving.layout(text, style, start);
            assert_same(&layout, &fresh.layout(text, style, start), name);
            // Half of the time the lines are its own, half of the time shared.
            if (t + s) % 2 == 0 {
                push_out(&mut moving);
            }
            for step in 0..6 {
                let width = random.width(&layout);
                let kept = (step % 3 == 0).then(|| layout.clone());
                let before = kept.as_ref().map(describe);
                let shaped = moving.shaped_count();
                layout = moving.relayout(layout, text, style, at(width));
                let context = format!(
                    "{:?} {name} scale {scale} step {step} width {width:?}",
                    text.text.as_str()
                );
                if !style.ellipsis {
                    assert_eq!(moving.shaped_count(), shaped, "shaped again: {context}");
                }
                assert_same(&layout, &fresh.layout(text, style, at(width)), &context);
                assert_eq!(kept.as_ref().map(describe), before, "changed: {context}");
            }
        }
    }
}

#[test]
fn resizing_hundreds_of_texts_shapes_none_again() {
    let mut system = common::system();
    let style = common::style(14.0);
    // Far more than the shared caches keep.
    let mut held: Vec<(RichText, TextLayout)> = (0..700)
        .map(|i| {
            let text: RichText = format!("message {i}: the boats wait for the tide").into();
            let layout = system.layout(&text, &style, Constraints::width(300.0));
            (text, layout)
        })
        .collect();
    let shaped = system.shaped_count();
    for width in [120.0, 500.0, 80.0, 301.5] {
        held = held
            .into_iter()
            .map(|(text, layout)| {
                let next = system.relayout(layout, &text, &style, Constraints::width(width));
                (text, next)
            })
            .collect();
    }
    assert_eq!(system.shaped_count(), shaped);
}

#[test]
fn another_text_scale_or_set_of_fonts_is_shaped() {
    let mut system = TextSystem::with_fonts_only(vec![common::font("Inter-Regular.ttf")]);
    let style = common::style(14.0);
    let width = Constraints::width(200.0);
    let layout = system.layout(&"tide and harbor".into(), &style, width);

    let before = system.shaped_count();
    let other = system.relayout(layout, &"tide and ferry".into(), &style, width);
    assert_eq!(other.text(), "tide and ferry");
    assert_eq!(system.shaped_count(), before + 1, "text");

    let text: RichText = "tide and ferry".into();
    let scaled = system.relayout(other, &text, &style, width.scaled(2.0));
    assert_eq!(scaled.scale(), 2.0);
    assert_eq!(system.shaped_count(), before + 2, "scale");

    assert!(system.is_current(&scaled));
    system.register_font(common::font("JetBrainsMono-Regular.ttf"));
    assert!(!system.is_current(&scaled));
    let again = system.relayout(scaled, &text, &style, width.scaled(2.0));
    assert!(system.is_current(&again));
    assert_eq!(system.shaped_count(), before + 3, "fonts");
}
