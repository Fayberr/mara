//! Text without blank space above and below, in columns, and flowing around boxes.

use mara_text::{
    BoxAlign, Constraints, LineHeight, RichText, TextAlign, TextColumns, TextLayout, TextOptions,
    TextPosition, TextStyle, TextSystem, TextTrim,
};
use mara_types::{Point, Rect};
use std::sync::Arc;

const PROSE: &str = "The harbor lies quiet at dawn. Boats come in with the tide, one after the \
    other, and the gulls follow them to the pier. Later the market opens, and everybody who \
    lives near the water walks down to see what the night has brought.";

const HEBREW: &str = "הנמל שקט עם שחר. הסירות נכנסות עם הגאות זו אחר זו והשחפים הולכים בעקבותיהן \
    אל המזח. מאוחר יותר נפתח השוק וכל מי שגר ליד המים יורד לראות מה הביא הלילה.";

fn system() -> TextSystem {
    let fonts = ["Inter-Regular.ttf", "NotoSansHebrew-Regular.ttf"];
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/test-fonts/");
    let read = |name| std::fs::read(format!("{root}{name}")).ok();
    TextSystem::with_fonts_only(fonts.into_iter().filter_map(read).collect())
}

fn style(change: impl FnOnce(&mut TextOptions)) -> TextStyle {
    let mut options = TextOptions::default();
    change(&mut options);
    TextStyle {
        size: 16.0,
        line_height: LineHeight::Px(24.0),
        options: Some(Arc::new(options)),
        ..TextStyle::default()
    }
}

fn at(width: f32, scale: f32) -> Constraints {
    Constraints {
        max_width: Some(width),
        scale,
    }
}

/// Every caret is on a line that says it holds it, and pointing at a letter finds it.
fn answers_agree(layout: &TextLayout) {
    let text = layout.text().to_owned();
    for (index, c) in text.char_indices() {
        let caret = layout.caret_rect(TextPosition::downstream(index));
        let line = layout
            .lines()
            .iter()
            .find(|l| l.range.contains(&index))
            .unwrap_or_else(|| panic!("no line for {index}"));
        assert!(
            (caret.y - line.top).abs() < 1.0,
            "{index}: {caret:?} {line:?}"
        );
        if c.is_whitespace() {
            continue;
        }
        let rects = layout.selection_rects(index..index + c.len_utf8());
        let r = rects[0];
        assert!((r.y - line.top).abs() < 1.0);
        let forward = if layout.is_rtl() { 0.75 } else { 0.25 };
        let hit = layout.hit_test(Point::new(r.x + r.width * forward, r.y + r.height * 0.5));
        assert_eq!(hit.index, index, "{c:?} at {r:?}");
    }
}

fn same(a: &TextLayout, b: &TextLayout) {
    assert_eq!(a.lines(), b.lines());
    assert_eq!(a.boxes(), b.boxes());
    assert_eq!(a.size(), b.size());
}

#[test]
fn trimmed_text_is_as_tall_as_its_capitals() {
    let mut s = system();
    for scale in [1.0, 1.25, 2.0] {
        let plain = s.layout(&"Hxg".into(), &style(|_| {}), at(200.0, scale));
        let both = style(|o| o.trim = Some(TextTrim::Both));
        let one = s.layout(&"Hxg".into(), &both, at(200.0, scale));
        // Inter's capitals are 0.727 em tall.
        let capitals = (16.0_f32 * 0.727 * scale).round() / scale;
        assert!(
            (one.size().height - capitals).abs() < 0.01,
            "{:?}",
            one.size()
        );
        assert_eq!(one.size().width, plain.size().width);
        assert!((one.first_baseline() - capitals).abs() < 0.01);

        let two = s.layout(&"H\nH".into(), &both, at(200.0, scale));
        assert!((two.size().height - capitals - 24.0).abs() < 0.01);
        answers_agree(&two);

        let top = s.layout(
            &"H".into(),
            &style(|o| o.trim = Some(TextTrim::Top)),
            at(200.0, scale),
        );
        let bottom = style(|o| o.trim = Some(TextTrim::Bottom));
        let bottom = s.layout(&"H".into(), &bottom, at(200.0, scale));
        let cut = |l: &TextLayout| plain.size().height - l.size().height;
        assert!((cut(&top) + cut(&bottom) - cut(&one)).abs() < 0.01);
        assert_eq!(bottom.first_baseline(), plain.first_baseline());
    }
}

#[test]
fn columns_are_even_and_read_one_after_the_other() {
    let mut s = system();
    for text in [PROSE, HEBREW] {
        for scale in [1.0, 1.25] {
            let three = style(|o| o.columns = Some(TextColumns::count(3).gap(20.0)));
            let layout = s.layout(&text.into(), &three, at(640.0, scale));
            assert_eq!(layout.size().width, 640.0);
            answers_agree(&layout);
            let starts: Vec<_> = layout.lines().iter().filter(|l| l.top == 0.0).collect();
            assert_eq!(starts.len(), 3);
            let rows = layout.lines().len();
            assert_eq!(layout.size().height, rows.div_ceil(3) as f32 * 24.0);
            let left = |n: usize| layout.line_room(n).map(|r| r.0);
            let first = if layout.is_rtl() { 440.0 } else { 0.0 };
            assert_eq!(left(0), Some(first));
            assert!(layout.has_columns());
            // All of it is one selection, in three stacks that do not touch.
            let all = layout.selection_rects(0..text.len());
            assert_eq!(all.len(), rows);
            assert!(
                all.iter()
                    .all(|r| r.bottom() <= layout.size().height + 0.01)
            );
        }
    }
}

#[test]
fn the_number_of_columns_follows_the_width() {
    let mut s = system();
    let some = style(|o| o.columns = Some(TextColumns::min_width(200.0).gap(20.0).at_most(3)));
    let mut count = |width: f32| {
        let layout = s.layout(&PROSE.into(), &some, at(width, 1.0));
        layout.lines().iter().filter(|l| l.top == 0.0).count()
    };
    assert_eq!(
        [190.0, 419.0, 420.0, 640.0, 2000.0].map(&mut count),
        [1, 1, 2, 3, 3]
    );
}

#[test]
fn columns_filled_in_order_leave_the_rest_to_the_last() {
    let mut s = system();
    let filled = |height| {
        style(move |o| o.columns = Some(TextColumns::count(3).gap(20.0).fill_height(height)))
    };
    let layout = s.layout(&PROSE.into(), &filled(100.0), at(640.0, 1.0));
    let below: Vec<usize> = (0..layout.lines().len())
        .filter(|&n| layout.lines()[n].top == 0.0)
        .collect();
    assert_eq!(&below[..2], [0, 4]);
    let short = s.layout(&PROSE.into(), &filled(24.0), at(640.0, 1.0));
    let lines = short.lines().len();
    assert_eq!(
        short.size().height,
        (lines - 2) as f32 * 24.0,
        "nothing is lost"
    );
    answers_agree(&short);
}

#[test]
fn trimmed_columns_all_start_at_their_capitals() {
    let mut s = system();
    let look = style(|o| {
        o.columns = Some(TextColumns::count(2));
        o.trim = Some(TextTrim::Both);
    });
    let layout = s.layout(&PROSE.into(), &look, at(500.0, 1.0));
    let first = layout.first_baseline();
    let tops = layout
        .lines()
        .iter()
        .filter(|l| l.baseline == first)
        .count();
    assert_eq!((first, tops), (12.0, 2));
    answers_agree(&layout);
}

#[test]
fn cut_columns_end_with_the_ellipsis() {
    let mut s = system();
    let mut look = style(|o| o.columns = Some(TextColumns::count(2).gap(20.0)));
    look.max_lines = Some(4);
    look.ellipsis = true;
    let layout = s.layout(&PROSE.into(), &look, at(420.0, 1.0));
    assert!(layout.is_truncated());
    assert_eq!(layout.lines().len(), 4);
    assert_eq!(layout.size().height, 48.0);
    let last = &layout.lines()[3];
    assert!(last.x >= 220.0 && last.x + last.width <= 420.0);
    let end = layout.caret_rect(TextPosition::upstream(PROSE.len()));
    assert!(end.x > 220.0 && end.y == 24.0, "{end:?}");
}

fn beside(text: &str, index: usize, size: (f32, f32), align: BoxAlign) -> RichText {
    let mut text = RichText::from(text.to_owned()).with_box(index, 7, size.0, size.1);
    text.boxes[0].align = align;
    text
}

#[test]
fn text_flows_around_a_box_at_either_side() {
    let mut s = system();
    for (text, rtl) in [(PROSE, false), (HEBREW, true)] {
        for (align, end) in [(BoxAlign::StartSide, false), (BoxAlign::EndSide, true)] {
            for scale in [1.0, 1.25] {
                let rich = beside(text, 0, (100.0, 60.0), align);
                let layout = s.layout(&rich, &style(|_| {}), at(300.0, scale));
                let left = end == rtl;
                let x = if left { 0.0 } else { 200.0 };
                assert_eq!(layout.boxes()[0].rect, Rect::new(x, 0.0, 100.0, 60.0));
                for (n, line) in layout.lines().iter().enumerate() {
                    let (a, b) = if n > 2 {
                        (0.0, 300.0)
                    } else if left {
                        (100.0, 300.0)
                    } else {
                        (0.0, 200.0)
                    };
                    assert!(
                        line.x >= a - 0.1 && line.x + line.width <= b + 0.1,
                        "{n} {line:?}"
                    );
                    assert_eq!(line.top, n as f32 * 24.0);
                }
                answers_agree(&layout);
            }
        }
    }
}

#[test]
fn a_box_starts_at_the_line_after_its_place() {
    let mut s = system();
    let text = format!("{PROSE}\n{PROSE}");
    let rich = beside(&text, PROSE.len() + 1, (80.0, 40.0), BoxAlign::EndSide);
    let layout = s.layout(&rich, &style(|_| {}), at(300.0, 1.0));
    let second = layout
        .lines()
        .iter()
        .find(|l| l.range.start == PROSE.len() + 1);
    assert_eq!(second.map(|l| l.top), Some(layout.boxes()[0].rect.y));
    // At the very end it is below the text, which is taller by it.
    let rich = beside("Short", 5, (80.0, 40.0), BoxAlign::StartSide);
    let layout = s.layout(&rich, &style(|_| {}), at(300.0, 1.0));
    assert_eq!(layout.boxes()[0].rect.y, 24.0);
    assert_eq!(layout.size().height, 64.0);
}

#[test]
fn a_word_too_long_for_the_room_goes_below_the_box() {
    let mut s = system();
    let rich = beside("Extraordinary", 0, (150.0, 50.0), BoxAlign::StartSide);
    let layout = s.layout(&rich, &style(|_| {}), at(200.0, 1.0));
    assert_eq!(layout.lines().len(), 1);
    assert_eq!((layout.lines()[0].x, layout.lines()[0].top), (0.0, 50.0));
    answers_agree(&layout);
}

#[test]
fn the_size_of_text_around_a_box_gives_the_same_lines_again() {
    let mut s = system();
    let look = style(|_| {});
    for align in [BoxAlign::StartSide, BoxAlign::EndSide] {
        for text in ["Short", PROSE] {
            let rich = beside(text, 0, (90.0, 70.0), align);
            for width in [None, Some(300.0)] {
                let c = Constraints {
                    max_width: width,
                    scale: 1.0,
                };
                let first = s.layout(&rich, &look, c);
                assert!(first.size().height >= 70.0);
                let again = s.layout(&rich, &look, at(first.size().width, 1.0));
                assert_eq!(
                    first.lines().len(),
                    again.lines().len(),
                    "{align:?} {width:?}"
                );
                assert_eq!(first.size(), again.size());
            }
        }
    }
}

#[test]
fn a_big_letter_stands_on_the_third_line() {
    let mut s = system();
    // Two lines and one capital tall.
    let rich = beside(PROSE, 0, (50.0, 60.0), BoxAlign::StartSide);
    let look = style(|o| o.trim = Some(TextTrim::Top));
    let layout = s.layout(&rich, &look, at(300.0, 1.0));
    let letter = layout.boxes()[0].rect;
    assert_eq!(
        (letter.y, letter.bottom()),
        (0.0, layout.lines()[2].baseline)
    );
    let beside = layout.lines().iter().filter(|l| l.x >= 50.0).count();
    assert_eq!(beside, 3);
}

#[test]
fn a_new_width_gives_what_a_new_layout_does() {
    let options: [(TextStyle, RichText); 3] = [
        (style(|o| o.trim = Some(TextTrim::Both)), PROSE.into()),
        (
            style(|o| o.columns = Some(TextColumns::count(2))),
            PROSE.into(),
        ),
        (
            style(|_| {}),
            beside(PROSE, 0, (60.0, 60.0), BoxAlign::EndSide),
        ),
    ];
    for (mut look, text) in options {
        for align in [TextAlign::Start, TextAlign::Center, TextAlign::Justify] {
            look.align = align;
            let mut s = system();
            let wide = s.layout(&text, &look, at(500.0, 1.0));
            let moved = s.relayout(wide, &text, &look, at(320.0, 1.0));
            assert_eq!(s.shaped_count(), 1);
            same(&moved, &system().layout(&text, &look, at(320.0, 1.0)));
            answers_agree(&moved);
        }
    }
}

#[test]
fn turning_a_frame_on_shapes_nothing() {
    let mut s = system();
    let plain = style(|_| {});
    let trimmed = style(|o| o.trim = Some(TextTrim::Both));
    let before = s.layout(&PROSE.into(), &plain, at(300.0, 1.0));
    let after = s.relayout(before.clone(), &PROSE.into(), &trimmed, at(300.0, 1.0));
    assert!(after.size().height < before.size().height);
    let back = s.relayout(after, &PROSE.into(), &plain, at(300.0, 1.0));
    same(&back, &before);
    assert_eq!(s.shaped_count(), 1);
}
