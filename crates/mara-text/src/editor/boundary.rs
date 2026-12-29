//! Grapheme, word and paragraph boundaries, without needing a layout.

use super::document::OBJECT;
use icu_segmenter::{GraphemeClusterSegmenter, WordSegmenter};
use std::ops::Range;

/// The paragraph holding byte `index`, including its newline.
pub(super) fn paragraph(text: &str, index: usize) -> Range<usize> {
    let index = index.min(text.len());
    let start = text.as_bytes()[..index]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1);
    let end = text.as_bytes()[index..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(text.len(), |i| index + i + 1);
    start..end
}

/// Grapheme boundaries. Both sides of an object are boundaries, so that a mark
/// typed after one never fuses with it.
fn graphemes(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut all: Vec<usize> = GraphemeClusterSegmenter::new().segment_str(text).collect();
    let before = all.len();
    for (at, object) in text.match_indices(OBJECT) {
        all.extend([at, at + object.len()]);
    }
    if all.len() > before {
        all.sort_unstable();
        all.dedup();
    }
    all.into_iter()
}

/// The closest grapheme boundary at or before `index`.
pub(super) fn floor_grapheme(text: &str, index: usize) -> usize {
    let index = text.floor_char_boundary(index.min(text.len()));
    let p = paragraph(text, index);
    graphemes(&text[p.clone()])
        .map(|i| p.start + i)
        .take_while(|&i| i <= index)
        .last()
        .unwrap_or(p.start)
}

pub(super) fn previous_grapheme(text: &str, index: usize) -> usize {
    let before = text.floor_char_boundary(index.min(text.len()).saturating_sub(1));
    floor_grapheme(text, before)
}

pub(super) fn next_grapheme(text: &str, index: usize) -> usize {
    let p = paragraph(text, index);
    graphemes(&text[p.clone()])
        .map(|i| p.start + i)
        .find(|&i| i > index)
        .unwrap_or(text.len())
}

/// Consecutive segments and whether each is a word rather than spaces or punctuation.
fn words(text: &str) -> Vec<(Range<usize>, bool)> {
    let segmenter = WordSegmenter::new_for_non_complex_scripts(Default::default());
    let mut start = 0;
    segmenter
        .segment_str(text)
        .iter_with_word_type()
        .filter(|&(end, _)| end > 0)
        .map(|(end, kind)| {
            let range = start..end;
            start = end;
            let object = text
                .get(range.clone())
                .is_some_and(|t| t.starts_with(OBJECT));
            (range, kind.is_word_like() || object)
        })
        .collect()
}

/// Where a leftward word jump from `index` lands.
pub(super) fn previous_word(text: &str, index: usize) -> usize {
    let mut paragraph = paragraph(text, index);
    loop {
        let found = words(&text[paragraph.clone()])
            .iter()
            .rev()
            .find(|(range, word)| *word && paragraph.start + range.start < index)
            .map(|(range, _)| paragraph.start + range.start);
        match found {
            Some(at) => return at,
            None if paragraph.start == 0 => return 0,
            None => paragraph = self::paragraph(text, paragraph.start - 1),
        }
    }
}

/// Where a rightward word jump from `index` lands: the next word's start on Windows, the
/// current or next word's end elsewhere, as users of each system expect.
pub(super) fn next_word(text: &str, index: usize) -> usize {
    let mut paragraph = paragraph(text, index);
    loop {
        let found = words(&text[paragraph.clone()])
            .iter()
            .filter(|(_, word)| *word)
            .map(|(range, _)| {
                paragraph.start
                    + if cfg!(windows) {
                        range.start
                    } else {
                        range.end
                    }
            })
            .find(|&at| at > index);
        match found {
            Some(at) => return at,
            None if paragraph.end >= text.len() => return text.len(),
            None => paragraph = self::paragraph(text, paragraph.end),
        }
    }
}

/// The word, run of spaces or punctuation mark that holds the grapheme starting
/// at byte `index`: what a double click selects.
///
/// ```
/// assert_eq!(mara_text::word_at("to the moon", 4), 3..6);
/// ```
pub fn word_at(text: &str, index: usize) -> Range<usize> {
    let p = paragraph(text, index);
    let line = text[p.clone()].trim_end_matches('\n');
    let segments = words(line);
    segments
        .iter()
        .find(|(range, _)| p.start + range.end > index)
        .or(segments.last())
        .map_or(p.start..p.start, |(range, _)| {
            p.start + range.start..p.start + range.end
        })
}
