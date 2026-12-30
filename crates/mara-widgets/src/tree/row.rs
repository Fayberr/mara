//! What the views of a tree's parts can read.

use super::data::{DropPlace, Shown};
use mara_reactive::{Memo, Signal};

/// The state of one row of a tree, for its views. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct TreeRow {
    pub(super) shown: Signal<Shown>,
    pub(super) selected: Memo<bool>,
    pub(super) active: Memo<bool>,
    pub(super) hovered: Signal<bool>,
    pub(super) drop: Memo<Option<DropPlace>>,
    pub(super) dragged: Memo<bool>,
}

impl TreeRow {
    /// How deep the node lies; 0 for a root.
    pub fn depth(&self) -> usize {
        usize::from(self.shown.with(|s| s.depth))
    }

    /// Whether the node has children, loaded or not.
    pub fn branch(&self) -> bool {
        self.shown.with(|s| s.branch)
    }

    pub fn open(&self) -> bool {
        self.shown.with(|s| s.open)
    }

    pub fn selected(&self) -> bool {
        self.selected.get()
    }

    /// Whether the keyboard is on this row.
    pub fn active(&self) -> bool {
        self.active.get()
    }

    /// Whether the pointer is over it.
    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }

    /// Where a dragged node would go if it were dropped now, when this row is
    /// what it is dropped on.
    pub fn drop_place(&self) -> Option<DropPlace> {
        self.drop.get()
    }

    /// Whether this is the row being dragged.
    pub fn dragged(&self) -> bool {
        self.dragged.get()
    }
}
