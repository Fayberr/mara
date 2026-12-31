//! Case conversion changes the display string before shaping, preserving an explicit byte map.

use crate::source::{BoxMap, Source};
use crate::{RichText, SpanStyle, TextCase, TextStyle};
use icu_segmenter::WordSegmenter;

fn base_case(style: &TextStyle) -> TextCase {
    style
        .options
        .as_ref()
        .and_then(|o| o.case)
        .unwrap_or_default()
}

fn span_case(style: &SpanStyle) -> Option<TextCase> {
    style.options.as_ref().and_then(|o| o.case)
}

pub(crate) fn requested(text: &RichText, style: &TextStyle) -> bool {
    base_case(style) != TextCase::Original
        || text
            .spans
            .iter()
            .any(|s| span_case(&s.style).is_some_and(|c| c != TextCase::Original))
}

pub(crate) fn apply(source: &mut Source, map: &mut BoxMap, style: &TextStyle) {
    let base = base_case(style);
    let needs = |case| {
        base == case
            || source
                .segments
                .iter()
                .any(|s| span_case(&s.style) == Some(case))
    };
    if base == TextCase::Original
        && !source
            .segments
            .iter()
            .any(|s| span_case(&s.style).is_some_and(|c| c != base))
    {
        return;
    }
    // str::to_lowercase applies context-sensitive Greek sigma across span boundaries.
    let lowercase = needs(TextCase::Lowercase).then(|| source.text.to_lowercase());
    let mut lower = lowercase.as_deref().map(str::chars);
    let starts = if needs(TextCase::Capitalize) {
        word_initials(&source.text)
    } else {
        Vec::new()
    };

    let changes = source.rewrite(|at, ch, span| {
        let case = span_case(span).unwrap_or(base);
        let count = ch.to_lowercase().count();
        let shown: String = match case {
            TextCase::Lowercase => lower.as_mut()?.take(count).collect(),
            TextCase::Uppercase => ch.to_uppercase().collect(),
            TextCase::Capitalize if starts.binary_search(&at).is_ok() => titlecase(ch),
            _ => String::new(),
        };
        if case != TextCase::Lowercase
            && let Some(lower) = &mut lower
        {
            lower.nth(count - 1);
        }
        (!shown.is_empty() && (shown.chars().next() != Some(ch) || shown.len() != ch.len_utf8()))
            .then_some((shown, None))
    });
    map.push_display(changes);
}

fn word_initials(text: &str) -> Vec<usize> {
    let segmenter = WordSegmenter::new_for_non_complex_scripts(Default::default());
    let mut start = 0;
    segmenter
        .segment_str(text)
        .filter_map(|end| {
            let from = std::mem::replace(&mut start, end);
            text[from..end]
                .char_indices()
                .find(|&(_, ch)| !ch.to_uppercase().eq(ch.to_lowercase()))
                .map(|(offset, _)| from + offset)
        })
        .collect()
}

fn titlecase(ch: char) -> String {
    // These letters have a distinct titlecase code point from their uppercase form.
    match ch {
        'Ǆ'..='ǆ' => "ǅ".to_owned(),
        'Ǉ'..='ǉ' => "ǈ".to_owned(),
        'Ǌ'..='ǌ' => "ǋ".to_owned(),
        'Ǳ'..='ǳ' => "ǲ".to_owned(),
        _ => {
            let mut capital = ch.to_uppercase();
            capital
                .next()
                .into_iter()
                .chain(capital.flat_map(char::to_lowercase))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, SpanStyle, TextOptions, TextPosition, TextSystem};
    use mara_types::Point;
    use std::sync::Arc;

    #[test]
    fn expansion_keeps_source_selection_links_and_visual_motion() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let style = TextStyle::default();
        let c = Constraints::default();
        let original = RichText::from("aßz");
        let before = system.layout(&original, &style, c);
        let rich = original.with_span(
            1..3,
            SpanStyle {
                link: Some(7),
                options: Some(Arc::new(TextOptions {
                    case: Some(TextCase::Uppercase),
                    ..Default::default()
                })),
                ..Default::default()
            },
        );
        let after = system.relayout(before, &rich, &style, c);
        assert_eq!(system.shaped_count(), 2);
        assert_eq!(after.text(), "aßz");
        let rect = after.selection_rects(1..3)[0];
        let reference = system.layout(&"aSSz".into(), &style, c);
        assert_eq!(rect, reference.selection_rects(1..3)[0]);
        for fraction in [0.25, 0.75] {
            let p = Point::new(rect.x + rect.width * fraction, rect.y + rect.height * 0.5);
            assert_eq!(after.link_at(p), Some(7));
        }
        assert_eq!(
            after.visual_step(TextPosition::downstream(1), true).index,
            3
        );
    }

    #[test]
    fn lowercasing_a_span_consumes_the_prefix_as_context() {
        let span = SpanStyle {
            options: Some(Arc::new(TextOptions {
                case: Some(TextCase::Lowercase),
                ..Default::default()
            })),
            ..Default::default()
        };
        let rich = RichText::from("Before MIXED After").with_span(7..12, span);
        let (mut source, mut map) = crate::source::prepare(&rich);
        apply(&mut source, &mut map, &TextStyle::default());
        assert_eq!(source.text, "Before mixed After");
    }

    #[test]
    fn lowercase_uses_context_and_capitalization_respects_words() {
        let style = |case| TextStyle {
            options: Some(Arc::new(TextOptions {
                case: Some(case),
                ..Default::default()
            })),
            ..Default::default()
        };
        let (mut source, mut map) = crate::source::prepare(&"ΟΣ ΟΣΑ İ".into());
        apply(&mut source, &mut map, &style(TextCase::Lowercase));
        assert_eq!(source.text, "ος οσα i\u{307}");
        let (mut source, mut map) = crate::source::prepare(&"don't stop, ßeta".into());
        apply(&mut source, &mut map, &style(TextCase::Capitalize));
        assert_eq!(source.text, "Don't Stop, Sseta");
    }
}
