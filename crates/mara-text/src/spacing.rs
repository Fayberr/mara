use crate::shape::ParleyLayout;
use crate::source::Source;
use crate::{TextStyle, ellipsis::line_width};
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, Script},
};
use icu_segmenter::GraphemeClusterSegmenter;
use parley::Cluster;

/// Lets opening and closing punctuation occupy the margins of the paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HangingPunctuation {
    /// Include punctuation in the measured line.
    #[default]
    None,
    /// Hang the first opening punctuation on the reading-side edge.
    Start,
    /// Hang the final closing punctuation on the opposite edge.
    End,
    /// Hang both eligible edges.
    Both,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hang {
    pub start: f32,
    pub end: f32,
    pub natural: f32,
    pub last_byte: usize,
}

impl Hang {
    pub fn new(layout: &ParleyLayout, source: &Source, policy: HangingPunctuation) -> Self {
        let start = source.text.char_indices().next();
        let end = source.text.trim_end().char_indices().next_back();
        let category = CodePointMapData::<GeneralCategory>::new();
        let quote = |c: char| {
            matches!(c, '\'' | '"')
                || matches!(
                    category.get(c),
                    GeneralCategory::InitialPunctuation | GeneralCategory::FinalPunctuation
                )
        };
        let start = start.filter(|&(_, c)| {
            matches!(policy, HangingPunctuation::Start | HangingPunctuation::Both)
                && (quote(c)
                    || c == '\u{3000}'
                    || category.get(c) == GeneralCategory::OpenPunctuation)
        });
        let end = end.filter(|&(_, c)| {
            matches!(policy, HangingPunctuation::End | HangingPunctuation::Both)
                && (quote(c) || category.get(c) == GeneralCategory::ClosePunctuation)
        });
        if start.is_none() && end.is_none() {
            return Self::default();
        }
        let mut probe = layout.clone();
        probe.break_all_lines(None);
        let advance = |at: Option<(usize, char)>| {
            at.and_then(|(i, _)| Cluster::from_byte_index(&probe, i))
                .map_or(0.0, |c| c.advance())
        };
        let start = advance(start);
        let end_width = advance(end);
        let last = end.map_or(0, |(i, _)| i);
        let natural = probe
            .lines()
            .enumerate()
            .map(|(n, line)| {
                let from = if n == 0 { start } else { 0.0 };
                let to = if line.text_range().contains(&last) {
                    end_width
                } else {
                    0.0
                };
                line_width(&probe, n) - from - to
            })
            .fold(0.0_f32, f32::max);
        Self {
            start,
            end: end_width,
            natural,
            last_byte: last,
        }
    }

    pub fn active(self) -> bool {
        self.start > 0.0 || self.end > 0.0
    }

    pub fn sides(self, first: bool, last: bool, rtl: bool) -> (f32, f32) {
        let start = if first { self.start } else { 0.0 };
        let end = if last { self.end } else { 0.0 };
        if rtl { (end, start) } else { (start, end) }
    }
}

pub(crate) fn autospace(source: &mut Source, root: &TextStyle) {
    let boundaries = GraphemeClusterSegmenter::new().segment_str(&source.text);
    let script = CodePointMapData::<Script>::new();
    let class = |ch: char| match script.get(ch) {
        Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul => 1,
        Script::Latin if ch.is_alphabetic() => 2,
        _ if ch.is_ascii_digit() => 2,
        _ => 0,
    };
    let mut previous = None;
    let mut gaps = Vec::new();
    for at in boundaries {
        let Some(ch) = source.text[at..].chars().next() else {
            break;
        };
        let current = class(ch);
        if let Some((before, prior)) = previous
            && ((prior == 1 && current == 2) || (prior == 2 && current == 1))
        {
            let cjk = source.style_at(if prior == 1 { before } else { at });
            let style = source.style_at(before);
            let extra = cjk.size.unwrap_or(root.size) / 8.0;
            let spacing = style.letter_spacing.unwrap_or(root.letter_spacing);
            if extra.is_finite() {
                gaps.push((before..at, spacing + extra));
            }
        }
        previous = Some((at, current));
    }
    source.space_after(gaps);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, TextOptions, TextPosition, TextSystem};
    use std::sync::Arc;

    fn system() -> TextSystem {
        TextSystem::with_fonts_only(vec![
            include_bytes!("../../../assets/test-fonts/JetBrainsMono-Regular.ttf").to_vec(),
            include_bytes!("../../../assets/test-fonts/NotoSansHebrew-Regular.ttf").to_vec(),
        ])
    }

    #[test]
    fn hanging_quotes_keep_their_carets_and_fit_outside_the_measure() {
        let mut system = system();
        let base = TextStyle {
            size: 20.0,
            family: "JetBrains Mono".into(),
            ..TextStyle::default()
        };
        let text = "(alpha)".into();
        let style = TextStyle {
            options: Some(Arc::new(TextOptions {
                hanging_punctuation: Some(HangingPunctuation::Both),
                ..TextOptions::default()
            })),
            ..base.clone()
        };
        let whole = system.layout(&text, &base, Constraints::default());
        let hanging = system.layout(&text, &style, Constraints::width(60.0));
        assert_eq!(hanging.lines().len(), 1);
        assert!(hanging.size().width + 20.0 < whole.size().width);
        let before = hanging.caret_rect(TextPosition::downstream(0));
        let after = hanging.caret_rect(TextPosition::downstream(1));
        assert!(before.x < -11.0);
        assert!(after.x.abs() < 0.1);
        assert_eq!(hanging.selection_rects(0..1).len(), 1);
        assert!(hanging.ink_overflow_bounds().right() > 71.0);

        let rtl = TextStyle {
            direction: crate::Direction::RightToLeft,
            ..style
        };
        let hebrew = "(אב)".into();
        let hanging = system.layout(&hebrew, &rtl, Constraints::width(60.0));
        assert!(hanging.ink_overflow_bounds().right() > 60.0);
        assert_eq!(hanging.text(), "(אב)");
    }

    #[test]
    fn autospace_widens_adjoining_scripts_without_changing_source() {
        let mut system = system();
        let text = "aあ1 한a".into();
        let base = TextStyle {
            size: 24.0,
            ..TextStyle::default()
        };
        let spaced = TextStyle {
            options: Some(Arc::new(TextOptions {
                autospace: Some(true),
                ..TextOptions::default()
            })),
            ..base.clone()
        };
        let ordinary = system.layout(&text, &base, Constraints::default());
        let layout = system.layout(&text, &spaced, Constraints::default());
        assert_eq!(layout.text(), "aあ1 한a");
        assert!((layout.size().width - ordinary.size().width - 9.0).abs() <= 1.0);
        assert_eq!(
            layout.visual_step(TextPosition::downstream(1), true).index,
            4
        );
    }
}
