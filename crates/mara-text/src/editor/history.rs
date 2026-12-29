//! Undo and redo. Consecutive keystrokes of one kind undo together, a word at a time.

use super::document::Document;
use crate::types::{Span, TextPosition};

const MAX_STEPS: usize = 500;
const MAX_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Typing,
    Backspace,
    Delete,
    /// Never merged: paste, cut, word deletion, replacing a selection.
    Other,
}

/// Anchor and focus.
pub(super) type Ends = (TextPosition, TextPosition);

#[derive(Clone, Debug)]
pub(super) struct Edit {
    pub at: usize,
    pub removed: Document,
    pub inserted: Document,
    /// All styles before and after, since an edit can reshape any of them.
    pub styles: (Vec<Span>, Vec<Span>),
    pub before: Ends,
    pub after: Ends,
    pub kind: Kind,
}

impl Edit {
    fn bytes(&self) -> usize {
        self.removed.weight() + self.inserted.weight()
    }

    /// Folds `next` into this step if they are parts of one gesture.
    fn merge(&mut self, next: &Edit) -> bool {
        if self.kind != next.kind {
            return false;
        }
        let (old, new) = (self.inserted.text(), next.inserted.text());
        match self.kind {
            Kind::Typing => {
                let space = |c: Option<char>| c.is_some_and(char::is_whitespace);
                let new_word = space(old.chars().last()) && !space(new.chars().next());
                let line = old.ends_with('\n') || new.contains('\n');
                if !next.removed.is_empty() || next.at != self.at + old.len() || new_word || line {
                    return false;
                }
                self.inserted.append(&next.inserted);
            }
            Kind::Backspace => {
                if next.at + next.removed.text().len() != self.at {
                    return false;
                }
                self.removed.prepend(&next.removed);
                self.at = next.at;
            }
            Kind::Delete => {
                if next.at != self.at {
                    return false;
                }
                self.removed.append(&next.removed);
            }
            Kind::Other => return false,
        }
        self.styles.1.clone_from(&next.styles.1);
        self.after = next.after;
        true
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Whether the last step may still grow.
    open: bool,
}

impl History {
    pub fn push(&mut self, edit: Edit) {
        self.redo.clear();
        let merged = self.open && self.undo.last_mut().is_some_and(|last| last.merge(&edit));
        if !merged {
            self.undo.push(edit);
        }
        self.open = true;
        let mut bytes: usize = self.undo.iter().map(Edit::bytes).sum();
        while self.undo.len() > 1 && (self.undo.len() > MAX_STEPS || bytes > MAX_BYTES) {
            bytes -= self.undo.remove(0).bytes();
        }
    }

    pub fn close_group(&mut self) {
        self.open = false;
    }

    pub fn undo(&mut self, document: &mut Document) -> Option<Ends> {
        let edit = self.undo.pop()?;
        document.splice(edit.at..edit.at + edit.inserted.text().len(), &edit.removed);
        document.set_styles(edit.styles.0.clone());
        let ends = edit.before;
        self.redo.push(edit);
        self.open = false;
        Some(ends)
    }

    pub fn redo(&mut self, document: &mut Document) -> Option<Ends> {
        let edit = self.redo.pop()?;
        document.splice(edit.at..edit.at + edit.removed.text().len(), &edit.inserted);
        document.set_styles(edit.styles.1.clone());
        let ends = edit.after;
        self.undo.push(edit);
        self.open = false;
        Some(ends)
    }
}
