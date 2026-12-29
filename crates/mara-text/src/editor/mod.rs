//! The state of a text field: text, selection, input method composition and undo, independent
//! of any UI toolkit.

mod boundary;
pub use boundary::word_at;
mod document;
mod history;
mod motion;

use crate::layout::TextLayout;
use crate::types::{Affinity, RichText, Span, SpanStyle, TextPosition};
use boundary::{floor_grapheme, next_grapheme, next_word, previous_grapheme, previous_word};
use history::{Edit, History, Kind};
use icu_segmenter::GraphemeClusterSegmenter;
use mara_types::{ImeEvent, Rect};
use std::borrow::Cow;
use std::ops::Range;

pub use document::{Document, OBJECT, Piece, TextObject};
pub use motion::Motion;

/// What a drag extends by, set by how often the pointer was clicked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unit {
    #[default]
    Grapheme,
    Word,
    Paragraph,
}

#[derive(Clone, Debug)]
struct Preedit {
    text: String,
    cursor: Option<Range<usize>>,
}

/// Editable text with a selection. Positions are byte indices on grapheme boundaries.
///
/// The content is a [`Document`]: besides text it can hold atomic objects, each one
/// [`OBJECT`] character that the caret, deletion and selection treat as a letter.
///
/// The UI lays out [`Self::rich_text`], paints it with [`Self::caret_rect`] and
/// [`Self::selection_rects`], and forwards input. Movement methods take that layout.
///
/// ```
/// use mara_text::TextEditor;
/// let mut editor = TextEditor::new("Hello");
/// editor.insert(", world");
/// assert_eq!(editor.text(), "Hello, world");
/// editor.undo();
/// assert_eq!(editor.text(), "Hello");
/// ```
#[derive(Clone, Debug, Default)]
pub struct TextEditor {
    doc: Document,
    anchor: TextPosition,
    focus: TextPosition,
    multiline: bool,
    preedit: Option<Preedit>,
    history: History,
    /// The column that up and down keep returning to.
    preferred_x: Option<f32>,
    unit: Unit,
    drag_origin: Range<usize>,
}

impl TextEditor {
    /// A multiline editor with the caret at the end.
    pub fn new(text: impl Into<String>) -> Self {
        let mut editor = Self {
            multiline: true,
            ..Self::default()
        };
        editor.set_text(text);
        editor
    }

    /// An editor that turns line breaks into spaces.
    pub fn single_line(text: impl Into<String>) -> Self {
        let mut editor = Self::default();
        editor.set_text(text);
        editor
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// The committed text, without any composition in progress. Objects are one
    /// [`OBJECT`] character each.
    pub fn text(&self) -> &str {
        self.doc.text()
    }

    /// The committed content, without any composition in progress.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Replaces everything from outside the editor, which also forgets the undo history.
    /// Setting the current text again changes nothing.
    pub fn set_text(&mut self, text: impl Into<String>) {
        let text = self.clean(&text.into()).into_owned();
        self.set_document(Document::from(text));
    }

    /// Like [`set_text`](Self::set_text), with objects and styles.
    pub fn set_document(&mut self, mut document: Document) {
        if !self.multiline && document.text().contains(['\n', '\r']) {
            document = self.cleaned(&document);
        }
        if document == self.doc {
            return;
        }
        self.doc = document;
        let end = TextPosition::upstream(self.doc.text().len());
        (self.anchor, self.focus) = (end, end);
        self.preedit = None;
        self.history = History::default();
        self.preferred_x = None;
    }

    /// The selected byte range; empty when there is only a caret.
    pub fn selection(&self) -> Range<usize> {
        self.anchor.index.min(self.focus.index)..self.anchor.index.max(self.focus.index)
    }

    /// The end of the selection that stays put when extending.
    pub fn anchor(&self) -> TextPosition {
        self.anchor
    }

    /// The caret.
    pub fn focus(&self) -> TextPosition {
        self.focus
    }

    /// The selected part of [`text`](Self::text).
    pub fn selected_text(&self) -> &str {
        &self.doc.text()[self.selection()]
    }

    /// The selection with its objects and styles, for the clipboard.
    pub fn selected_document(&self) -> Document {
        self.doc.slice(self.selection())
    }

    /// Selects from `anchor` to `focus`, both moved back to grapheme boundaries.
    pub fn set_selection(&mut self, anchor: usize, focus: usize) {
        self.end_preedit();
        self.history.close_group();
        self.preferred_x = None;
        self.anchor = TextPosition::downstream(floor_grapheme(self.doc.text(), anchor));
        self.focus = TextPosition::downstream(floor_grapheme(self.doc.text(), focus));
    }

    pub fn select_all(&mut self) {
        self.set_selection(0, self.doc.text().len());
    }

    /// Types or pastes `text` over the selection. Returns whether the text changed.
    pub fn insert(&mut self, text: &str) -> bool {
        self.end_preedit();
        let text = self.clean(text);
        let range = self.selection();
        if text.is_empty() && range.is_empty() {
            return false;
        }
        let typed = GraphemeClusterSegmenter::new()
            .segment_str(&text)
            .take(3)
            .count()
            == 2;
        let kind = if typed { Kind::Typing } else { Kind::Other };
        if !range.is_empty() {
            self.history.close_group();
        }
        let insert = Document::from(text.into_owned());
        self.replace(range, insert, kind);
        true
    }

    /// Puts an object in place of the selection, as an undo step of its own.
    pub fn insert_object(&mut self, object: TextObject) -> bool {
        let mut document = Document::default();
        document.push_object(object);
        self.insert_document(&document)
    }

    /// Puts a fragment in place of a byte range, as an undo step of its own, with the
    /// caret after it, as a completion does. Undo restores the text and the caret.
    ///
    /// ```
    /// use mara_text::{Document, TextEditor};
    /// let mut editor = TextEditor::new("hi @sa");
    /// editor.replace_range(3..6, &Document::from("@Sam "));
    /// assert_eq!(editor.text(), "hi @Sam ");
    /// editor.undo();
    /// assert_eq!((editor.text(), editor.focus().index), ("hi @sa", 6));
    /// ```
    pub fn replace_range(&mut self, range: Range<usize>, fragment: &Document) -> bool {
        self.end_preedit();
        let fragment = self.cleaned(fragment);
        let text = self.doc.text();
        let end = floor_grapheme(text, range.end);
        let range = floor_grapheme(text, range.start.min(end))..end;
        if fragment.is_empty() && range.is_empty() {
            return false;
        }
        self.history.close_group();
        self.replace(range, fragment, Kind::Other);
        true
    }

    /// Puts a fragment in place of the selection, as an undo step of its own.
    pub fn insert_document(&mut self, fragment: &Document) -> bool {
        self.end_preedit();
        let fragment = self.cleaned(fragment);
        let range = self.selection();
        if fragment.is_empty() && range.is_empty() {
            return false;
        }
        self.history.close_group();
        self.replace(range, fragment, Kind::Other);
        true
    }

    /// Styles a byte range, as an undo step. Text typed inside or at the end of
    /// the range takes the style too.
    pub fn format(&mut self, range: Range<usize>, style: SpanStyle) -> bool {
        self.end_preedit();
        let before = self.doc.styles().to_vec();
        self.doc.push_style(range.clone(), style);
        if self.doc.styles() == before {
            return false;
        }
        self.history.close_group();
        let at = self.doc.text().floor_char_boundary(range.start);
        self.history.push(Edit {
            at,
            removed: Document::default(),
            inserted: Document::default(),
            styles: (before, self.doc.styles().to_vec()),
            before: (self.anchor, self.focus),
            after: (self.anchor, self.focus),
            kind: Kind::Other,
        });
        true
    }

    /// Backspace.
    pub fn delete_backward(&mut self) -> bool {
        let to = previous_grapheme(self.doc.text(), self.focus.index);
        self.delete(to..self.focus.index, Kind::Backspace)
    }

    /// The delete key.
    pub fn delete_forward(&mut self) -> bool {
        let to = next_grapheme(self.doc.text(), self.focus.index);
        self.delete(self.focus.index..to, Kind::Delete)
    }

    pub fn delete_word_backward(&mut self) -> bool {
        let to = previous_word(self.doc.text(), self.focus.index);
        self.delete(to..self.focus.index, Kind::Other)
    }

    pub fn delete_word_forward(&mut self) -> bool {
        let to = next_word(self.doc.text(), self.focus.index);
        self.delete(self.focus.index..to, Kind::Other)
    }

    /// Removes the selection and returns its plain text, for the clipboard. Take
    /// [`selected_document`](Self::selected_document) first to keep its objects.
    pub fn cut(&mut self) -> Option<String> {
        self.end_preedit();
        let range = self.selection();
        if range.is_empty() {
            return None;
        }
        let text = self.doc.slice(range.clone()).plain_text();
        self.history.close_group();
        self.replace(range, Document::default(), Kind::Other);
        Some(text)
    }

    pub fn undo(&mut self) -> bool {
        self.end_preedit();
        let ends = self.history.undo(&mut self.doc);
        self.restore(ends)
    }

    pub fn redo(&mut self) -> bool {
        self.end_preedit();
        let ends = self.history.redo(&mut self.doc);
        self.restore(ends)
    }

    /// Makes the next edit its own undo step, for example after a pause in typing.
    pub fn break_undo_group(&mut self) {
        self.history.close_group();
    }

    /// Handles an input method event. Returns whether anything visible changed.
    pub fn ime(&mut self, event: &ImeEvent) -> bool {
        match event {
            ImeEvent::Enabled | ImeEvent::Disabled => self.end_preedit(),
            ImeEvent::Preedit(text, cursor) => self.set_preedit(text, cursor.clone()),
            ImeEvent::Commit(text) => {
                let composing = self.end_preedit();
                self.insert(text) || composing
            }
        }
    }

    /// Shows text being composed at the caret, replacing the selection. `cursor` is a byte
    /// range inside it. Empty text ends the composition.
    pub fn set_preedit(&mut self, text: &str, cursor: Option<Range<usize>>) -> bool {
        if text.is_empty() {
            return self.end_preedit();
        }
        if self.preedit.is_none() {
            // The selection is only removed by commit, as part of the same undo step.
            self.history.close_group();
        }
        let text = self.clean(text).into_owned();
        let cursor = cursor.map(|c| {
            let end = text.floor_char_boundary(c.end.min(text.len()));
            text.floor_char_boundary(c.start.min(end))..end
        });
        self.preedit = Some(Preedit { text, cursor });
        self.preferred_x = None;
        true
    }

    /// The composition in progress.
    pub fn preedit(&self) -> Option<&str> {
        self.preedit.as_ref().map(|p| p.text.as_str())
    }

    /// Where the composition sits inside [`Self::display_text`].
    pub fn preedit_range(&self) -> Option<Range<usize>> {
        let p = self.preedit.as_ref()?;
        let start = self.selection().start;
        Some(start..start + p.text.len())
    }

    /// The text to show: committed text with the composition in place of the selection.
    pub fn display_text(&self) -> Cow<'_, str> {
        match self.display_document() {
            Cow::Borrowed(document) => Cow::Borrowed(document.text()),
            Cow::Owned(document) => Cow::Owned(document.text().to_owned()),
        }
    }

    /// The content to show, with the composition in place of the selection.
    pub fn display_document(&self) -> Cow<'_, Document> {
        match &self.preedit {
            None => Cow::Borrowed(&self.doc),
            Some(p) => {
                let mut document = self.doc.clone();
                document.splice(self.selection(), &Document::from(p.text.as_str()));
                Cow::Owned(document)
            }
        }
    }

    /// [`Self::display_text`] with its styles and the composition underlined, ready to
    /// lay out. Objects still need their inline boxes, see [`Self::display_document`].
    pub fn rich_text(&self) -> RichText {
        let document = self.display_document();
        let mut text = RichText::new(document.text().to_owned());
        text.spans = document.styles().to_vec();
        if let Some(range) = self.preedit_range() {
            text.spans.push(Span {
                range,
                style: SpanStyle {
                    underline: Some(true),
                    ..SpanStyle::default()
                },
            });
        }
        text
    }

    /// The caret inside [`Self::display_text`].
    pub fn display_caret(&self) -> TextPosition {
        match &self.preedit {
            None => self.focus,
            Some(p) => {
                let inside = p.cursor.as_ref().map_or(p.text.len(), |c| c.end);
                TextPosition::new(self.selection().start + inside, Affinity::Downstream)
            }
        }
    }

    /// The selection inside [`Self::display_text`]. While composing it is what the input method
    /// highlights.
    pub fn display_selection(&self) -> Range<usize> {
        match &self.preedit {
            None => self.selection(),
            Some(p) => {
                let at = self.selection().start;
                p.cursor
                    .as_ref()
                    .map_or(at..at, |c| at + c.start..at + c.end)
            }
        }
    }

    /// The caret rectangle in a layout of [`Self::rich_text`].
    pub fn caret_rect(&self, layout: &TextLayout) -> Rect {
        layout.caret_rect(self.display_caret())
    }

    /// The selection rectangles in a layout of [`Self::rich_text`].
    pub fn selection_rects(&self, layout: &TextLayout) -> Vec<Rect> {
        layout.selection_rects(self.display_selection())
    }

    fn end_preedit(&mut self) -> bool {
        self.preedit.take().is_some()
    }

    fn delete(&mut self, by_key: Range<usize>, kind: Kind) -> bool {
        self.end_preedit();
        let selected = self.selection();
        let (range, kind) = if selected.is_empty() {
            (by_key, kind)
        } else {
            self.history.close_group();
            (selected, Kind::Other)
        };
        if range.is_empty() {
            return false;
        }
        self.replace(range, Document::default(), kind);
        true
    }

    fn replace(&mut self, range: Range<usize>, inserted: Document, kind: Kind) {
        let before = (self.anchor, self.focus);
        let styles = self.doc.styles().to_vec();
        let removed = self.doc.splice(range.clone(), &inserted);
        let end = range.start + inserted.text().len();
        // After typing, the caret belongs to what was typed.
        let caret = if inserted.is_empty() || inserted.text().ends_with('\n') {
            TextPosition::downstream(end)
        } else {
            TextPosition::upstream(end)
        };
        (self.anchor, self.focus) = (caret, caret);
        self.preferred_x = None;
        self.history.push(Edit {
            at: range.start,
            removed,
            inserted,
            styles: (styles, self.doc.styles().to_vec()),
            before,
            after: (caret, caret),
            kind,
        });
    }

    fn restore(&mut self, ends: Option<history::Ends>) -> bool {
        let Some((anchor, focus)) = ends else {
            return false;
        };
        (self.anchor, self.focus) = (anchor, focus);
        self.preferred_x = None;
        true
    }

    /// A fragment with its text cleaned like typed text, objects kept.
    fn cleaned(&self, fragment: &Document) -> Document {
        let mut out = Document::default();
        for piece in fragment.pieces() {
            match piece {
                Piece::Text(text) => out.push_str(&self.clean(text)),
                Piece::Object(object) => out.push_object(object.clone()),
            }
        }
        // Cleaning can move text, so styles only carry over when it did not.
        if out.text() == fragment.text() {
            out.set_styles(fragment.styles().to_vec());
        }
        out
    }

    /// Normalizes line breaks, drops control characters that key events carry and
    /// characters that would pass for objects.
    fn clean<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let unwanted =
            |c: char| c == OBJECT || c.is_control() && c != '\t' && !(c == '\n' && self.multiline);
        if !text.chars().any(unwanted) {
            return Cow::Borrowed(text);
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = if self.multiline {
            text
        } else {
            text.replace('\n', " ")
        };
        Cow::Owned(text.chars().filter(|&c| !unwanted(c)).collect())
    }
}
