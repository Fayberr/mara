//! What a field holds: the editor, how its text is shown, and the edits the
//! user can make. No `Debug` here or on anything that holds it: a password
//! field's text must never reach a log.

use super::clipboard;
use super::completion::Insertion;
use super::highlight::Highlighter;
use icu_segmenter::GraphemeClusterSegmenter;
use mara_text::{
    BoxAlign, Document, InlineBox, Motion, RichText, TextEditor, TextLayout, TextPosition,
};
use mara_types::{Point, Rect, SharedStr, Size};
use std::ops::Range;
use std::time::Instant;

/// What stands for one grapheme of a password.
const BULLET: char = '\u{2022}';

/// The byte offsets between the graphemes of `text`, including both ends.
fn boundaries(text: &str) -> Vec<usize> {
    GraphemeClusterSegmenter::new().segment_str(text).collect()
}

/// The longest start of `text` with at most `limit` characters that does not
/// split a grapheme.
fn truncate(text: &str, limit: usize) -> &str {
    let mut remaining = limit;
    let mut end = 0;
    for next in GraphemeClusterSegmenter::new().segment_str(text).skip(1) {
        let Some(left) = remaining.checked_sub(text[end..next].chars().count()) else {
            break;
        };
        remaining = left;
        end = next;
    }
    &text[..end]
}

/// Lines the user sees and the flags that change how input is taken.
#[derive(Clone, Copy, Default)]
pub(crate) struct Options {
    pub multiline: bool,
    pub password: bool,
    /// Enter submits a multiline field; Shift+Enter breaks the line.
    pub submit_on_enter: bool,
    /// The value is a document, whose objects have elements of their own.
    pub rich: bool,
    pub max_length: Option<usize>,
}

pub(crate) struct Field {
    pub editor: TextEditor,
    pub options: Options,
    pub placeholder: SharedStr,
    /// Fewest and most visible lines of a text area.
    pub rows: (usize, usize),
    pub focused: bool,
    /// The primary button is down on the text.
    pub selecting: bool,
    /// How far the text is scrolled, in logical pixels.
    pub scroll: Point,
    /// Scroll so that the caret shows at the next paint.
    pub follow_caret: bool,
    /// Start the blink over, so the caret shows right after input.
    pub restart_blink: bool,
    pub blink_since: Option<Instant>,
    pub caret: super::Caret,
    /// The layout on screen, of [`Self::shown`].
    pub layout: Option<TextLayout>,
    pub view: Size,
    /// Where the text was last painted in the window.
    pub origin: Point,
    /// The natural size and baseline of each object's element, in order.
    pub object_sizes: Vec<(Size, Option<f32>)>,
    /// Styles computed from the text as it changes.
    pub highlighter: Option<Highlighter>,
    /// What the app and the field last agreed on.
    reported: Document,
}

impl Field {
    pub fn new(document: Document, options: Options) -> Self {
        let mut editor = if options.multiline {
            TextEditor::new("")
        } else {
            TextEditor::single_line("")
        };
        editor.set_document(document);
        let reported = editor.document().clone();
        Self {
            editor,
            options,
            placeholder: SharedStr::default(),
            rows: (3, 8),
            focused: false,
            selecting: false,
            scroll: Point::ZERO,
            follow_caret: false,
            restart_blink: false,
            blink_since: None,
            caret: super::Caret::new(),
            layout: None,
            view: Size::ZERO,
            origin: Point::ZERO,
            object_sizes: Vec::new(),
            highlighter: None,
            reported,
        }
    }

    /// Takes a text set by the app. Returns whether it differs from what is shown.
    pub fn set_text(&mut self, value: &str) -> bool {
        // The value of a field with objects is their plain form.
        if value == self.reported.plain_text() {
            return false;
        }
        self.editor.set_text(value);
        self.accept_from_app()
    }

    /// Like [`Self::set_text`] for a rich field.
    pub fn set_document(&mut self, value: &Document) -> bool {
        if *value == self.reported {
            return false;
        }
        self.editor.set_document(value.clone());
        self.accept_from_app()
    }

    fn accept_from_app(&mut self) -> bool {
        if *self.editor.document() == self.reported {
            return false;
        }
        self.reported = self.editor.document().clone();
        self.follow_caret |= !self.options.multiline || self.focused;
        true
    }

    /// The new content, if the user changed it since the last call.
    pub fn take_change(&mut self) -> Option<Document> {
        // What is being composed is not part of the value yet.
        if *self.editor.document() == self.reported {
            return None;
        }
        self.reported = self.editor.document().clone();
        Some(self.reported.clone())
    }

    /// Records that the user did something: the caret shows and is kept in view.
    pub fn touched(&mut self) {
        self.follow_caret = true;
        self.restart_blink = true;
    }

    /// The text to lay out: bullets for a password, otherwise the editor's text
    /// with any composition.
    pub fn shown(&self) -> RichText {
        if self.options.password {
            let count = boundaries(self.editor.text()).len().saturating_sub(1);
            RichText::new(std::iter::repeat_n(BULLET, count).collect::<String>())
        } else {
            let mut text = self.editor.rich_text();
            if let Some(highlighter) = &self.highlighter {
                let mut spans = highlighter.spans(&text.text);
                // The composition's underline stays on top.
                if let Some(range) = self.editor.preedit_range() {
                    for span in &mut spans {
                        if span.range.start < range.end && range.start < span.range.end {
                            span.style.underline = None;
                        }
                    }
                }
                text.spans.append(&mut spans);
            }
            if self.options.rich {
                let document = self.editor.display_document();
                text.boxes = document
                    .objects()
                    .enumerate()
                    .map(|(n, (index, _))| self.object_box(n, index))
                    .collect();
            }
            text
        }
    }

    /// The room in the text for the element of the `n`th object.
    fn object_box(&self, n: usize, index: usize) -> InlineBox {
        let (size, baseline) = self.object_sizes.get(n).copied().unwrap_or_default();
        InlineBox {
            index,
            id: n as u64,
            width: size.width,
            height: size.height,
            align: baseline.map_or(BoxAlign::CapHeight, BoxAlign::OwnBaseline),
        }
    }

    /// A byte offset in the text as one in [`Self::shown`].
    fn shown_index(&self, index: usize) -> usize {
        if !self.options.password {
            return index;
        }
        let before = boundaries(self.editor.text())
            .into_iter()
            .take_while(|&b| b < index)
            .count();
        before * BULLET.len_utf8()
    }

    fn real_index(&self, index: usize) -> usize {
        if !self.options.password {
            return index;
        }
        let bounds = boundaries(self.editor.text());
        let n = (index / BULLET.len_utf8()).min(bounds.len().saturating_sub(1));
        bounds.get(n).copied().unwrap_or(0)
    }

    pub fn shown_caret(&self) -> TextPosition {
        if self.options.password {
            TextPosition::downstream(self.shown_index(self.editor.focus().index))
        } else {
            self.editor.display_caret()
        }
    }

    pub fn shown_selection(&self) -> Range<usize> {
        if self.options.password {
            let range = self.editor.selection();
            self.shown_index(range.start)..self.shown_index(range.end)
        } else {
            self.editor.display_selection()
        }
    }

    /// The caret in the coordinates of the unscrolled text.
    pub fn caret_rect(&self, layout: &TextLayout) -> Rect {
        layout.caret_rect(self.shown_caret())
    }

    /// How many more characters fit, counting what objects stand for.
    fn room(&self) -> Option<usize> {
        let limit = self.options.max_length?;
        let kept = self.editor.document().plain_text().chars().count()
            - self.editor.selected_document().plain_text().chars().count();
        Some(limit.saturating_sub(kept))
    }

    /// Types or pastes over the selection, within the length limit.
    pub fn insert(&mut self, text: &str) -> bool {
        let text = match self.room() {
            Some(room) => truncate(text, room),
            None => text,
        };
        // With no room left, typing over nothing does nothing.
        !text.is_empty() && self.editor.insert(text)
    }

    /// Puts a chosen suggestion in place of `range`, followed by a space, unless the
    /// length limit has no room for it.
    pub fn complete(&mut self, range: Range<usize>, insertion: Insertion) -> bool {
        let mut fragment = Document::default();
        match insertion {
            Insertion::Object(object) if self.options.rich => fragment.push_object(object),
            Insertion::Object(object) => fragment.push_str(&object.text),
            Insertion::Text(text) => fragment.push_str(&text),
        }
        fragment.push_str(" ");
        // A space that is already there is not doubled.
        let after = self.editor.text().get(range.end..).unwrap_or_default();
        let range = range.start..range.end + usize::from(after.starts_with(' '));
        self.replace_within_limit(range, &fragment)
    }

    /// Puts a correction in place of `word`, if it is still there.
    pub fn correct(&mut self, range: Range<usize>, word: &str, replacement: &str) -> bool {
        self.editor.text().get(range.clone()) == Some(word)
            && self.replace_within_limit(range, &Document::from(replacement))
    }

    pub fn replace_within_limit(&mut self, range: Range<usize>, fragment: &Document) -> bool {
        if let Some(limit) = self.options.max_length {
            let document = self.editor.document();
            let length = |d: &Document| d.plain_text().chars().count();
            let rest = length(document) - length(&document.slice(range.clone()));
            if rest + length(fragment) > limit {
                return false;
            }
        }
        self.editor.replace_range(range, fragment)
    }

    /// Text on the clipboard. In a rich field, what was copied from one comes back
    /// with its objects.
    pub fn paste(&mut self, text: &str) -> bool {
        self.editor.break_undo_group();
        let fragment = self
            .options
            .rich
            .then(|| clipboard::recall(text))
            .flatten()
            .filter(|f| {
                self.room()
                    .is_none_or(|room| f.plain_text().chars().count() <= room)
            });
        let changed = match fragment {
            Some(fragment) => self.editor.insert_document(&fragment),
            None => self.insert(text),
        };
        self.editor.break_undo_group();
        changed
    }

    /// The selection as plain text, unless it must stay secret.
    pub fn copy(&self) -> Option<String> {
        if self.options.password || self.editor.selection().is_empty() {
            return None;
        }
        let fragment = self.editor.selected_document();
        clipboard::remember(&fragment);
        Some(fragment.plain_text())
    }

    pub fn cut(&mut self) -> Option<String> {
        self.copy()?;
        self.editor.cut()
    }

    /// Moves the caret, extending the selection if `extend`.
    pub fn go(&mut self, motion: Motion, extend: bool) {
        if !self.options.password {
            if let Some(layout) = &self.layout {
                self.editor.move_caret(layout, motion, extend);
            }
            return;
        }
        // The bullets all follow the paragraph direction.
        let motion = if self.layout.as_ref().is_some_and(TextLayout::is_rtl) {
            match motion {
                Motion::Left => Motion::Right,
                Motion::Right => Motion::Left,
                Motion::WordLeft => Motion::WordRight,
                Motion::WordRight => Motion::WordLeft,
                _ => motion,
            }
        } else {
            motion
        };
        let text = self.editor.text();
        let (anchor, focus) = (self.editor.anchor().index, self.editor.focus().index);
        let bounds = boundaries(text);
        let selection = self.editor.selection();
        let target = match motion {
            Motion::Left if !extend && !selection.is_empty() => selection.start,
            Motion::Right if !extend && !selection.is_empty() => selection.end,
            Motion::Left => bounds
                .iter()
                .rev()
                .copied()
                .find(|&b| b < focus)
                .unwrap_or(0),
            Motion::Right => bounds
                .iter()
                .copied()
                .find(|&b| b > focus)
                .unwrap_or(text.len()),
            Motion::WordLeft | Motion::LineStart | Motion::ParagraphStart => 0,
            Motion::TextStart | Motion::Up => 0,
            Motion::WordRight | Motion::LineEnd | Motion::ParagraphEnd => text.len(),
            Motion::TextEnd | Motion::Down => text.len(),
        };
        let anchor = if extend { anchor } else { target };
        self.editor.set_selection(anchor, target);
    }

    /// Backspace, or delete when `forward`; a whole word when `word`.
    pub fn delete(&mut self, forward: bool, word: bool) {
        if word && self.options.password {
            // All of it on that side, since there are no words to find.
            if self.editor.selection().is_empty() {
                let focus = self.editor.focus().index;
                let end = if forward { self.editor.text().len() } else { 0 };
                self.editor.set_selection(focus, end);
                if self.editor.selection().is_empty() {
                    return;
                }
            }
            self.editor.delete_backward();
            return;
        }
        match (forward, word) {
            (false, false) => self.editor.delete_backward(),
            (true, false) => self.editor.delete_forward(),
            (false, true) => self.editor.delete_word_backward(),
            (true, true) => self.editor.delete_word_forward(),
        };
    }

    /// A press at `point` in the coordinates of the unscrolled text.
    pub fn press(&mut self, point: Point, clicks: u32, extend: bool) {
        let Some(layout) = &self.layout else {
            return;
        };
        if self.editor.text().is_empty() && self.editor.preedit().is_none() {
            // The layout on screen is the placeholder's.
            self.editor.set_selection(0, 0);
        } else if !self.options.password {
            self.editor.click(layout, point, clicks, extend);
        } else if clicks > 1 {
            self.editor.select_all();
        } else {
            let index = self.real_index(layout.hit_test(point).index);
            let anchor = if extend {
                self.editor.anchor().index
            } else {
                index
            };
            self.editor.set_selection(anchor, index);
        }
    }

    /// The pointer moved with the button down.
    pub fn drag(&mut self, point: Point) {
        let Some(layout) = &self.layout else {
            return;
        };
        if self.editor.text().is_empty() {
            return;
        }
        if self.options.password {
            let index = self.real_index(layout.hit_test(point).index);
            self.editor.set_selection(self.editor.anchor().index, index);
        } else {
            self.editor.drag(layout, point);
        }
    }

    /// Keeps the composition, as when the field loses focus.
    pub fn commit_composition(&mut self) {
        if let Some(composing) = self.editor.preedit().map(str::to_owned) {
            self.editor.set_preedit("", None);
            self.insert(&composing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_counts_characters_and_keeps_graphemes_whole() {
        assert_eq!(truncate("abcdef", 3), "abc");
        assert_eq!(truncate("abc", 9), "abc");
        assert_eq!(truncate("abc", 0), "");
        // e with a combining accent is one grapheme of two characters.
        assert_eq!(truncate("ae\u{301}b", 2), "a");
        assert_eq!(truncate("ae\u{301}b", 3), "ae\u{301}");
    }

    #[test]
    fn truncation_scales_with_the_number_of_graphemes() {
        fn fastest(graphemes: usize) -> std::time::Duration {
            let text = "e\u{301}".repeat(graphemes);
            (0..5)
                .map(|_| {
                    let start = Instant::now();
                    let prefix = truncate(std::hint::black_box(&text), graphemes * 2 - 1);
                    let elapsed = start.elapsed();
                    assert_eq!(prefix.len(), text.len() - 3);
                    elapsed
                })
                .min()
                .expect("five measurements")
        }

        let small = fastest(10_000);
        let large = fastest(80_000);
        // Linear is about 8 times as long, quadratic 64 times; the margin is for a busy host.
        assert!(large < small * 40, "8x input takes {small:?} vs {large:?}");
    }

    #[test]
    fn bullets_stand_for_graphemes() {
        let mut field = Field::new(
            "a\u{1F468}\u{200D}\u{1F469}b".into(),
            Options {
                password: true,
                ..Options::default()
            },
        );
        assert_eq!(field.shown().text.as_str(), "\u{2022}\u{2022}\u{2022}");
        let end = field.editor.text().len();
        assert_eq!(field.shown_caret().index, 9);
        for shown in [0, 3, 6, 9] {
            assert_eq!(field.shown_index(field.real_index(shown)), shown);
        }
        assert_eq!(field.real_index(3), 1);
        assert_eq!(field.real_index(9), end);
        field.editor.select_all();
        assert_eq!(field.shown_selection(), 0..9);
        assert_eq!(field.copy(), None);
        assert_eq!(field.cut(), None);
    }
}
