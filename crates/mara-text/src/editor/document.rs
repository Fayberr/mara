//! What an editor holds: text, the atomic objects in it and styled ranges.

use crate::types::{Span, SpanStyle};
use mara_types::SharedStr;
use std::ops::Range;

/// The character that stands for an object in [`Document::text`].
pub const OBJECT: char = '\u{FFFC}';

/// Something in a text that is edited as one character: a mention, a custom emoji.
/// What `kind` and `id` mean is the app's business.
///
/// ```
/// use mara_text::TextObject;
/// const MENTION: u32 = 1;
/// let sam = TextObject::new(MENTION, 42, "@Sam");
/// assert_eq!(sam.text.as_str(), "@Sam");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextObject {
    pub kind: u32,
    pub id: u64,
    /// The plain text form, used where the object cannot be shown: the clipboard,
    /// accessibility and [`Document::plain_text`].
    pub text: SharedStr,
}

impl TextObject {
    pub fn new(kind: u32, id: u64, text: impl Into<SharedStr>) -> Self {
        Self {
            kind,
            id,
            text: text.into(),
        }
    }
}

/// One stretch of a [`Document`], in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    Object(&'a TextObject),
}

/// Text with atomic objects and styled ranges. In [`text`](Self::text) each
/// object is one [`OBJECT`] character, and byte positions refer to that text.
///
/// ```
/// use mara_text::{Document, Piece, TextObject};
/// let mut message = Document::from("hi ");
/// message.push_object(TextObject::new(1, 42, "@Sam"));
/// message.push_str("!");
/// assert_eq!(message.plain_text(), "hi @Sam!");
/// assert_eq!(message.pieces().count(), 3);
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    text: String,
    /// One per [`OBJECT`] in `text`, in order.
    objects: Vec<TextObject>,
    styles: Vec<Span>,
}

impl From<&str> for Document {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

impl From<String> for Document {
    /// Any [`OBJECT`] characters are dropped, as there is nothing they stand for.
    fn from(mut text: String) -> Self {
        if text.contains(OBJECT) {
            text.retain(|c| c != OBJECT);
        }
        Self {
            text,
            ..Self::default()
        }
    }
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    /// The text, with one [`OBJECT`] where each object stands.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The objects and the byte each one stands at.
    pub fn objects(&self) -> impl Iterator<Item = (usize, &TextObject)> {
        self.text
            .match_indices(OBJECT)
            .map(|(at, _)| at)
            .zip(&self.objects)
    }

    /// Styled byte ranges. Where they overlap, later ones win per property.
    pub fn styles(&self) -> &[Span] {
        &self.styles
    }

    pub fn push_str(&mut self, text: &str) {
        self.text.extend(text.chars().filter(|&c| c != OBJECT));
    }

    pub fn push_object(&mut self, object: TextObject) {
        self.text.push(OBJECT);
        self.objects.push(object);
    }

    /// Styles a byte range, moved to character boundaries.
    pub fn push_style(&mut self, range: Range<usize>, style: SpanStyle) {
        let range = self.clamp(range);
        if !range.is_empty() {
            self.styles.push(Span { range, style });
        }
    }

    /// The text with every object replaced by its plain form.
    pub fn plain_text(&self) -> String {
        let mut out = String::with_capacity(self.text.len());
        for piece in self.pieces() {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Object(object) => out.push_str(&object.text),
            }
        }
        out
    }

    /// Stretches of text and the objects between them.
    pub fn pieces(&self) -> impl Iterator<Item = Piece<'_>> {
        let mut objects = self.objects.iter();
        self.text
            .split_inclusive(OBJECT)
            .flat_map(move |part| {
                let (text, object) = match part.strip_suffix(OBJECT) {
                    Some(text) => (text, objects.next()),
                    None => (part, None),
                };
                [
                    (!text.is_empty()).then_some(Piece::Text(text)),
                    object.map(Piece::Object),
                ]
            })
            .flatten()
    }

    /// The part in a byte range, with its objects and styles.
    pub fn slice(&self, range: Range<usize>) -> Document {
        let range = self.clamp(range);
        let skipped = count(&self.text[..range.start]);
        let text = self.text[range.clone()].to_owned();
        let objects = self.objects[skipped..skipped + count(&text)].to_vec();
        let styles = self
            .styles
            .iter()
            .filter_map(|span| {
                let start = span.range.start.max(range.start);
                let end = span.range.end.min(range.end);
                (start < end).then(|| Span {
                    range: start - range.start..end - range.start,
                    style: span.style.clone(),
                })
            })
            .collect();
        Document {
            text,
            objects,
            styles,
        }
    }

    fn clamp(&self, range: Range<usize>) -> Range<usize> {
        let end = self
            .text
            .floor_char_boundary(range.end.min(self.text.len()));
        self.text.floor_char_boundary(range.start.min(end))..end
    }

    /// Replaces `range`, which must lie on character boundaries, with `insert`,
    /// and returns what was there. Styles stretch over text typed inside or at
    /// the end of them.
    pub(super) fn splice(&mut self, range: Range<usize>, insert: &Document) -> Document {
        let removed = self.slice(range.clone());
        let before = count(&self.text[..range.start]);
        self.objects.splice(
            before..before + removed.objects.len(),
            insert.objects.iter().cloned(),
        );
        self.text.replace_range(range.clone(), &insert.text);

        let (at, gone, added) = (range.start, range.len(), insert.text.len());
        self.styles.retain_mut(|span| {
            let shrunk = |p: usize| {
                if p <= at {
                    p
                } else if p >= at + gone {
                    p - gone
                } else {
                    at
                }
            };
            let (mut start, mut end) = (shrunk(span.range.start), shrunk(span.range.end));
            if start >= end {
                return false;
            }
            if end >= at && start < at {
                end += added;
            } else if start >= at {
                start += added;
                end += added;
            }
            span.range = start..end;
            true
        });
        self.styles.extend(insert.styles.iter().map(|span| Span {
            range: span.range.start + at..span.range.end + at,
            style: span.style.clone(),
        }));
        removed
    }

    /// Adds `other` at the end, keeping its own styles only.
    pub(super) fn append(&mut self, other: &Document) {
        let at = self.text.len();
        self.text.push_str(&other.text);
        self.objects.extend_from_slice(&other.objects);
        self.styles.extend(other.styles.iter().map(|span| Span {
            range: span.range.start + at..span.range.end + at,
            style: span.style.clone(),
        }));
    }

    /// Puts `other` in front.
    pub(super) fn prepend(&mut self, other: &Document) {
        let mut joined = other.clone();
        joined.append(self);
        *self = joined;
    }

    pub(super) fn set_styles(&mut self, styles: Vec<Span>) {
        self.styles = styles;
    }

    /// Bytes held, for limiting the undo history.
    pub(super) fn weight(&self) -> usize {
        self.text.len() + self.styles.len() * std::mem::size_of::<Span>()
    }
}

fn count(text: &str) -> usize {
    text.matches(OBJECT).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Document {
        let mut d = Document::from("ab ");
        d.push_object(TextObject::new(1, 1, "@A"));
        d.push_str(" cd ");
        d.push_object(TextObject::new(1, 2, "@B"));
        d.push_style(
            0..2,
            SpanStyle {
                weight: Some(700),
                ..SpanStyle::default()
            },
        );
        d
    }

    #[test]
    fn objects_stay_with_their_places_through_splices() {
        let mut d = sample();
        assert_eq!(d.plain_text(), "ab @A cd @B");
        let removed = d.splice(0..3, &Document::from("x"));
        assert_eq!(removed.plain_text(), "ab ");
        assert_eq!(d.plain_text(), "x@A cd @B");
        let mut d = sample();
        let first = d.objects().next().map(|(at, _)| at).unwrap_or_default();
        let removed = d.splice(0..first + 3, &Document::default());
        assert_eq!(removed.plain_text(), "ab @A");
        assert_eq!(d.plain_text(), " cd @B");
        assert_eq!(d.objects().count(), 1);
        d.splice(0..0, &removed);
        assert_eq!(d, sample());
    }

    #[test]
    fn styles_grow_at_their_end_and_move_after_their_start() {
        let mut d = sample();
        d.splice(2..2, &Document::from("XY"));
        assert_eq!(d.styles()[0].range, 0..4);
        d.splice(0..0, &Document::from("Z"));
        assert_eq!(d.styles()[0].range, 1..5);
        d.splice(0..5, &Document::default());
        assert!(d.styles().is_empty());
    }

    #[test]
    fn text_cannot_smuggle_in_objects() {
        let d = Document::from(format!("a{OBJECT}b"));
        assert_eq!(d.text(), "ab");
    }
}
