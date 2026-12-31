//! What stands where text was cut off.

use mara_text::{Constraints, SpanStyle, TextEnding, TextOptions, TextStyle, TextSystem, TextWrap};
use mara_types::Point;
use std::sync::Arc;

const TEXT: &str = "The lamp keeper walked down to the harbor before the first ferry of the day";

fn system() -> TextSystem {
    let font = std::fs::read("../../assets/test-fonts/Inter-Regular.ttf").expect("font");
    TextSystem::with_fonts_only(vec![font])
}

fn ending_with(ending: TextEnding, lines: u32) -> TextStyle {
    TextStyle {
        max_lines: Some(lines),
        ellipsis: true,
        options: Some(Arc::new(TextOptions {
            ending: Some(ending),
            ..Default::default()
        })),
        ..Default::default()
    }
}

fn more() -> TextEnding {
    let style = SpanStyle {
        link: Some(7),
        weight: Some(700),
        underline: Some(true),
        ..Default::default()
    };
    TextEnding::Text("\u{2026} more".into(), style.into())
}

#[test]
fn an_own_ending_fits_and_can_be_clicked() {
    let mut s = system();
    for width in 90..260 {
        let width = width as f32;
        let layout = s.layout(
            &TEXT.into(),
            &ending_with(more(), 2),
            Constraints::width(width),
        );
        assert!(layout.is_truncated());
        assert_eq!(layout.lines().len(), 2);
        assert_eq!(layout.cut_lines(), [1]);
        let last = &layout.lines()[1];
        assert!(last.x + last.width <= width + 0.01, "{last:?} in {width}");
        let y = last.top + last.height * 0.5;
        assert_eq!(layout.link_at(Point::new(last.width - 4.0, y)), Some(7));
        assert_eq!(layout.link_at(Point::new(4.0, 4.0)), None);
        // Behind it is the end of the text, as with an ellipsis.
        assert_eq!(
            layout.hit_test(Point::new(width + 50.0, y)).index,
            TEXT.len()
        );
        // Under the ending only.
        let ink = layout.ink_overflow_bounds();
        assert!(ink.width > 20.0 && ink.width < 60.0, "{ink:?}");
    }
}

#[test]
fn text_that_fits_has_no_ending() {
    let mut s = system();
    let layout = s.layout(
        &"short".into(),
        &ending_with(more(), 2),
        Constraints::width(200.0),
    );
    assert!(!layout.is_truncated() && layout.cut_lines().is_empty());
    assert_eq!(layout.ink_overflow_bounds().width, 0.0);
}

#[test]
fn a_fading_line_is_filled_to_its_last_letter() {
    let mut s = system();
    for wrap in [TextWrap::Wrap, TextWrap::NoWrap] {
        let style = TextStyle {
            wrap,
            ..ending_with(TextEnding::Fade(30.0), 1)
        };
        for width in 60..300 {
            let width = width as f32;
            let layout = s.layout(&TEXT.into(), &style, Constraints::width(width));
            assert_eq!(layout.cut_lines(), [0]);
            let line = &layout.lines()[0];
            assert!(
                line.width <= width + 0.02 && line.width > width - 20.0,
                "{wrap:?} {width} {line:?}"
            );
        }
    }
}

#[test]
fn another_width_or_ending_is_laid_out_anew() {
    let mut s = system();
    let mut layout = s.layout(
        &TEXT.into(),
        &ending_with(more(), 2),
        Constraints::width(200.0),
    );
    for (ending, width) in [
        (more(), 150.0),
        (TextEnding::from(" [..]"), 150.0),
        (TextEnding::Fade(20.0), 150.0),
        (more(), 1000.0),
        (more(), 120.0),
    ] {
        let style = ending_with(ending, 2);
        let c = Constraints::width(width);
        layout = s.relayout(layout, &TEXT.into(), &style, c);
        let fresh = system().layout(&TEXT.into(), &style, c);
        assert_eq!(layout.lines(), fresh.lines(), "{style:?} {width}");
    }
}
