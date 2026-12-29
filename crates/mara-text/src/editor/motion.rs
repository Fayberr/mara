//! Caret movement and pointer selection. These need the layout the user is looking at.

use super::boundary::{next_word, paragraph, previous_word, word_at};
use super::{TextEditor, Unit};
use crate::layout::TextLayout;
use crate::types::{Affinity, TextPosition};
use mara_types::Point;

/// A caret movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// One grapheme to the left on screen.
    Left,
    Right,
    WordLeft,
    WordRight,
    /// One visual line up, keeping the horizontal position.
    Up,
    Down,
    LineStart,
    LineEnd,
    ParagraphStart,
    ParagraphEnd,
    TextStart,
    TextEnd,
}

impl TextEditor {
    /// Moves the caret, extending the selection if `extend`.
    ///
    /// `layout` must be the layout of [`Self::rich_text`]. Does nothing while an input method
    /// is composing, since the keys belong to it then.
    pub fn move_caret(&mut self, layout: &TextLayout, motion: Motion, extend: bool) {
        if self.preedit.is_some() {
            return;
        }
        self.history.close_group();
        self.unit = Unit::Grapheme;
        let collapse = !extend && self.anchor.index != self.focus.index;
        let (start, end) = if self.anchor.index <= self.focus.index {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        };
        let rtl = layout.is_rtl_at(self.focus.index);
        let mut preferred_x = None;
        let target = match motion {
            Motion::Left | Motion::Right if collapse => {
                if (motion == Motion::Left) == rtl {
                    end
                } else {
                    start
                }
            }
            Motion::Left => layout.visual_step(self.focus, false),
            Motion::Right => layout.visual_step(self.focus, true),
            Motion::WordLeft | Motion::WordRight => {
                if (motion == Motion::WordRight) != rtl {
                    TextPosition::upstream(next_word(self.doc.text(), self.focus.index))
                } else {
                    TextPosition::downstream(previous_word(self.doc.text(), self.focus.index))
                }
            }
            Motion::Up | Motion::Down => {
                let from = match (collapse, motion) {
                    (false, _) => self.focus,
                    (true, Motion::Up) => start,
                    (true, _) => end,
                };
                let x = self
                    .preferred_x
                    .unwrap_or_else(|| layout.caret_rect(from).x);
                preferred_x = Some(x);
                let lines = layout.lines();
                let current = line_of(layout, from);
                let next = if motion == Motion::Up {
                    current.checked_sub(1)
                } else {
                    Some(current + 1)
                };
                match next.and_then(|i| lines.get(i)) {
                    Some(line) => layout.hit_test(Point::new(x, line.top + line.height * 0.5)),
                    None if motion == Motion::Up => TextPosition::downstream(0),
                    None => TextPosition::upstream(self.doc.text().len()),
                }
            }
            Motion::LineStart => layout
                .lines()
                .get(line_of(layout, self.focus))
                .map_or(TextPosition::default(), |line| {
                    TextPosition::downstream(line.range.start)
                }),
            Motion::LineEnd => layout.lines().get(line_of(layout, self.focus)).map_or(
                TextPosition::default(),
                |line| {
                    let range = line.range.clone();
                    if self
                        .text()
                        .get(range.clone())
                        .is_some_and(|t| t.ends_with('\n'))
                    {
                        TextPosition::downstream(range.end - 1)
                    } else {
                        TextPosition::upstream(range.end)
                    }
                },
            ),
            Motion::ParagraphStart => {
                let at = self.focus.index;
                let mut start = paragraph(self.doc.text(), at).start;
                if start == at && at > 0 {
                    start = paragraph(self.doc.text(), at - 1).start;
                }
                TextPosition::downstream(start)
            }
            Motion::ParagraphEnd => {
                let at = self.focus.index;
                let content_end = |p: std::ops::Range<usize>| {
                    p.start + self.doc.text()[p].trim_end_matches('\n').len()
                };
                let mut end = content_end(paragraph(self.doc.text(), at));
                if end == at && at < self.doc.text().len() {
                    end = content_end(paragraph(self.doc.text(), at + 1));
                }
                TextPosition::upstream(end)
            }
            Motion::TextStart => TextPosition::downstream(0),
            Motion::TextEnd => TextPosition::upstream(self.doc.text().len()),
        };
        self.preferred_x = preferred_x;
        self.focus = self.clamped(target);
        if !extend {
            self.anchor = self.focus;
        }
    }

    /// A pointer press: one click places the caret, two select a word, three a paragraph.
    /// With `extend` (shift held) the selection grows to the point.
    ///
    /// A composition in progress is committed first, as text fields do; the host should then
    /// reset its input method.
    pub fn click(&mut self, layout: &TextLayout, point: Point, count: u32, extend: bool) {
        // Committing makes the text match the layout the point refers to.
        if let Some(composing) = self.preedit.take() {
            self.insert(&composing.text);
        }
        self.history.close_group();
        self.preferred_x = None;
        let hit = self.clamped(layout.hit_test(point));
        self.unit = match count {
            0 | 1 => Unit::Grapheme,
            2 => Unit::Word,
            _ => Unit::Paragraph,
        };
        if extend {
            self.drag_origin = self.anchor.index..self.anchor.index;
            self.extend_to(hit);
            return;
        }
        let under = self.unit_around(hit);
        self.drag_origin = under.clone();
        if self.unit == Unit::Grapheme {
            self.anchor = hit;
            self.focus = hit;
        } else {
            self.anchor = TextPosition::downstream(under.start);
            self.focus = TextPosition::upstream(under.end);
        }
    }

    /// The pointer moved with the button still down after [`Self::click`].
    pub fn drag(&mut self, layout: &TextLayout, point: Point) {
        let hit = self.clamped(layout.hit_test(point));
        self.preferred_x = None;
        self.extend_to(hit);
    }

    /// Extends from the pressed unit to the unit under `hit`, in whole units.
    fn extend_to(&mut self, hit: TextPosition) {
        if self.unit == Unit::Grapheme {
            self.focus = hit;
            return;
        }
        let len = self.doc.text().len();
        let at = |i: usize| self.text().floor_char_boundary(i.min(len));
        let origin = at(self.drag_origin.start)..at(self.drag_origin.end);
        let under = self.unit_around(hit);
        if under.start < origin.start {
            self.anchor = TextPosition::upstream(origin.end);
            self.focus = TextPosition::downstream(under.start);
        } else {
            self.anchor = TextPosition::downstream(origin.start);
            self.focus = TextPosition::upstream(under.end.max(origin.end));
        }
    }

    /// Keeps a position from a layout inside the text, should the layout be out of date.
    fn clamped(&self, pos: TextPosition) -> TextPosition {
        let index = self
            .text()
            .floor_char_boundary(pos.index.min(self.doc.text().len()));
        TextPosition::new(index, pos.affinity)
    }

    fn unit_around(&self, hit: TextPosition) -> std::ops::Range<usize> {
        // The grapheme under the pointer is the one before an upstream hit.
        let inside = match hit.affinity {
            Affinity::Upstream => super::boundary::previous_grapheme(self.doc.text(), hit.index),
            Affinity::Downstream => hit.index,
        };
        match self.unit {
            Unit::Grapheme => hit.index..hit.index,
            Unit::Word => word_at(self.doc.text(), inside),
            Unit::Paragraph => paragraph(self.doc.text(), inside),
        }
    }
}

/// The index of the visual line the caret at `pos` is drawn on.
fn line_of(layout: &TextLayout, pos: TextPosition) -> usize {
    let caret = layout.caret_rect(pos);
    let middle = caret.y + caret.height * 0.5;
    let lines = layout.lines();
    lines
        .iter()
        .position(|line| middle < line.top + line.height)
        .unwrap_or(lines.len().saturating_sub(1))
}
