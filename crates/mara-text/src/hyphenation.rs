use crate::source::{BoxMap, Source};
use icu_segmenter::{GraphemeClusterSegmenter, WordSegmenter};
use std::fmt;
use std::sync::Arc;

type FindBreaks = dyn Fn(&str) -> Vec<usize> + Send + Sync;

/// App-supplied hyphenation, typically backed by patterns for one language.
#[derive(Clone)]
pub struct Hyphenator(Arc<dyn Rules>);

impl Hyphenator {
    /// The callback receives a word as it is displayed. Return byte offsets
    /// inside the word, at grapheme boundaries. Use a new value when the
    /// language or patterns change so cached paragraphs use the new rules.
    pub fn new(find: impl Fn(&str) -> Vec<usize> + Send + Sync + 'static) -> Self {
        Self(Arc::new(find))
    }

    pub(crate) fn identity(&self) -> *const () {
        Arc::as_ptr(&self.0).cast::<()>()
    }

    pub(crate) fn apply(&self, source: &mut Source, map: &mut BoxMap) {
        self.0.apply(source, map);
    }
}

// Only constructing a hyphenator links the word segmenter and rewriting code.
trait Rules: Send + Sync {
    fn apply(&self, source: &mut Source, map: &mut BoxMap);
}

impl<F: Fn(&str) -> Vec<usize> + Send + Sync + 'static> Rules for F {
    fn apply(&self, source: &mut Source, map: &mut BoxMap) {
        apply(self, source, map);
    }
}

#[inline(never)]
fn apply(find: &FindBreaks, source: &mut Source, map: &mut BoxMap) {
    let words = WordSegmenter::new_for_non_complex_scripts(Default::default());
    let graphemes = GraphemeClusterSegmenter::new();
    let mut start = 0;
    let mut points = Vec::new();
    for (end, kind) in words.segment_str(&source.text).iter_with_word_type() {
        let at = std::mem::replace(&mut start, end);
        let word = &source.text[at..end];
        if !kind.is_word_like()
            || !word.chars().any(char::is_alphabetic)
            || word.contains(crate::lines::SOFT_HYPHEN)
        {
            continue;
        }
        let mut candidates = find(word);
        candidates.sort_unstable();
        candidates.dedup();
        let mut boundaries = graphemes.segment_str(word).peekable();
        for offset in candidates.into_iter().filter(|&i| i > 0 && i < word.len()) {
            while boundaries.peek().is_some_and(|&i| i < offset) {
                boundaries.next();
            }
            if boundaries.peek() == Some(&offset)
                && let Some((before, _)) = word[..offset].char_indices().next_back()
            {
                points.push(at + before);
            }
        }
    }
    if !points.is_empty() {
        let changes = source.rewrite(|at, ch, _| {
            points
                .binary_search(&at)
                .is_ok()
                .then(|| (String::from_iter([ch, crate::lines::SOFT_HYPHEN]), None))
        });
        map.push_display(changes);
    }
}

impl fmt::Debug for Hyphenator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hyphenator(..)")
    }
}

impl PartialEq for Hyphenator {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, RichText, TextOptions, TextPosition, TextStyle, TextSystem};

    #[test]
    fn callback_breaks_do_not_enter_the_source_or_its_positions() {
        let font = include_bytes!("../../../assets/test-fonts/JetBrainsMono-Regular.ttf");
        let mut text = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let input = RichText::from("seashore");
        let style = TextStyle {
            family: "JetBrains Mono".into(),
            size: 20.0,
            options: Some(Arc::new(TextOptions {
                hyphenator: Some(Hyphenator::new(|_| vec![usize::MAX, 3, 0, 3])),
                ..Default::default()
            })),
            ..Default::default()
        };
        let narrow = text.layout(&input, &style, Constraints::width(62.0));
        assert_eq!(narrow.text(), "seashore");
        assert_eq!(narrow.lines()[0].range, 0..3);
        assert_eq!(narrow.lines()[1].range, 3..8);
        assert_eq!(narrow.selection_rects(0..8).len(), 2);
        let wide = text.relayout(narrow, &input, &style, Constraints::width(120.0));
        assert_eq!(wide.lines().len(), 1);
        assert_eq!(wide.visual_step(TextPosition::downstream(2), true).index, 3);
    }
}
