//! Styles that follow the text as it is typed, asked for one paragraph at a time.

use mara_text::Span;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub(super) type Hook = Box<dyn Fn(&str) -> Vec<Span>>;

/// The app's hook and what it answered for each paragraph on screen.
pub(super) struct Highlighter {
    hook: Hook,
    /// By paragraph text, so that only what changed is asked about again.
    cache: RefCell<HashMap<String, Rc<[Span]>>>,
}

impl Highlighter {
    pub fn new(hook: Hook) -> Self {
        Self {
            hook,
            cache: RefCell::default(),
        }
    }

    /// Forgets all answers, when something they depend on changed.
    pub fn clear(&self) {
        self.cache.borrow_mut().clear();
    }

    /// The spans of every paragraph of `text`, in its byte positions.
    pub fn spans(&self, text: &str) -> Vec<Span> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut count = 0;
        for paragraph in text.split('\n') {
            count += 1;
            if !paragraph.is_empty() {
                out.extend(self.paragraph(paragraph).iter().map(|span| Span {
                    range: span.range.start + start..span.range.end + start,
                    style: span.style.clone(),
                }));
            }
            start += paragraph.len() + 1;
        }
        // Old versions of edited paragraphs are kept for undo, but not without end.
        if self.cache.borrow().len() > 2 * count + 32 {
            let present: HashSet<&str> = text.split('\n').collect();
            self.cache
                .borrow_mut()
                .retain(|paragraph, _| present.contains(paragraph.as_str()));
        }
        out
    }

    fn paragraph(&self, paragraph: &str) -> Rc<[Span]> {
        if let Some(spans) = self.cache.borrow().get(paragraph) {
            return spans.clone();
        }
        // Without the borrow, since the hook is the app's code.
        let spans: Rc<[Span]> = (self.hook)(paragraph)
            .into_iter()
            .filter_map(|mut span| {
                // Kept inside the paragraph and on character boundaries.
                let end = paragraph.floor_char_boundary(span.range.end.min(paragraph.len()));
                let start = paragraph.floor_char_boundary(span.range.start.min(end));
                span.range = start..end;
                (start < end).then_some(span)
            })
            .collect();
        self.cache
            .borrow_mut()
            .insert(paragraph.to_owned(), spans.clone());
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_text::SpanStyle;
    use std::cell::Cell;

    #[test]
    fn only_changed_paragraphs_are_asked_about_again() {
        let asked = Rc::new(Cell::new(0));
        let count = asked.clone();
        let highlighter = Highlighter::new(Box::new(move |p| {
            count.set(count.get() + 1);
            // Too far and inside a character: both are trimmed.
            vec![Span {
                range: 1..99,
                style: SpanStyle {
                    weight: Some(p.len() as u16),
                    ..SpanStyle::default()
                },
            }]
        }));
        let ranges = |text: &str| {
            highlighter
                .spans(text)
                .into_iter()
                .map(|s| s.range)
                .collect::<Vec<_>>()
        };
        assert_eq!(ranges("ab\n\ncd\néf"), [1..2, 5..6, 7..10]);
        assert_eq!(asked.get(), 3);
        assert_eq!(ranges("ab\n\ncdx\néf"), [1..2, 5..7, 8..11]);
        assert_eq!(asked.get(), 4, "only the edited one");
        highlighter.clear();
        ranges("ab");
        assert_eq!(asked.get(), 5);
    }
}
