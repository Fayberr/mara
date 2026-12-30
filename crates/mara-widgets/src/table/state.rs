//! What the views of a table's parts can read.

use super::SortDirection;
use mara_reactive::{Memo, Signal};
use mara_types::SharedStr;

/// The state of one row, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct TableRow {
    pub(super) selected: Memo<bool>,
    pub(super) active: Memo<bool>,
    pub(super) hovered: Signal<bool>,
    pub(super) frozen: bool,
}

impl TableRow {
    /// Whether this view draws the frozen part of the row.
    pub fn frozen(&self) -> bool {
        self.frozen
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
}

/// The state of one column's header, for its view. Reactive.
#[derive(Clone, Debug)]
pub struct TableHeader {
    pub(super) column: usize,
    pub(super) title: SharedStr,
    pub(super) sort: Memo<Option<SortDirection>>,
    pub(super) active: Signal<bool>,
    pub(super) dragging: Signal<bool>,
}

impl TableHeader {
    /// The column's number, in the order of declaration.
    pub fn column(&self) -> usize {
        self.column
    }

    pub fn title(&self) -> SharedStr {
        self.title.clone()
    }

    /// How the table is sorted by this column, if it is.
    pub fn sort(&self) -> Option<SortDirection> {
        self.sort.get()
    }

    /// Whether it has the focus.
    pub fn active(&self) -> bool {
        self.active.get()
    }

    /// Whether the column is being dragged to another place.
    pub fn dragging(&self) -> bool {
        self.dragging.get()
    }
}

/// The state of the handle that resizes a column, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct TableGrip {
    pub(super) column: usize,
    pub(super) at_frozen_edge: Memo<bool>,
    pub(super) dragging: Signal<bool>,
    pub(super) hovered: Signal<bool>,
}

impl TableGrip {
    pub fn column(&self) -> usize {
        self.column
    }

    /// Whether this is where the frozen columns end, where a line already is.
    pub fn at_frozen_edge(&self) -> bool {
        self.at_frozen_edge.get()
    }

    pub fn dragging(&self) -> bool {
        self.dragging.get()
    }

    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }
}
