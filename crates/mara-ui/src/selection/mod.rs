//! Selecting text across elements with one drag, see
//! [`Styled::selectable`](crate::Styled::selectable).
//!
//! Nothing is kept for text that is not selectable, and nothing is looked at
//! until a press lands in a selectable element.

mod input;
mod spot;
mod walk;

use crate::tree::NodeId;
use crate::ui::Ui;
use mara_scene::host::HostRequest;
use spot::{Caret, Spot};

/// What a drag extends by, chosen by how often the button was clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Char,
    Word,
    Line,
}

#[derive(Clone, Debug)]
struct Selection {
    region: Spot,
    unit: Unit,
    /// The unit first pressed on, which stays selected whichever way the drag
    /// goes.
    base: [Caret; 2],
    range: [Caret; 2],
}

#[derive(Default)]
pub(crate) struct SelectionState {
    current: Option<Selection>,
    drag: Option<input::Drag>,
    /// The nodes that carry a highlight.
    marked: Vec<NodeId>,
    /// A handler asked for the selection to be copied.
    pub copy_requested: bool,
}

impl SelectionState {
    pub(crate) fn is_active(&self) -> bool {
        self.current.is_some() || !self.marked.is_empty()
    }

    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(input::Drag::moved)
    }
}

impl Ui {
    /// The selected text as it would be copied, without soft hyphens, or `None` without a
    /// selection.
    ///
    /// Rows of a virtual list that are scrolled away are built for a moment to
    /// read them, so this takes time in proportion to how much is selected.
    pub fn selected_text(&mut self) -> Option<String> {
        let selection = self.selection.current.as_ref()?;
        let [start, end] = &selection.range;
        if start == end {
            return None;
        }
        let range = walk::Range {
            start: self.tree.caret_key(start)?,
            end: self.tree.caret_key(end)?,
        };
        let region = selection.region.clone();
        let mut key = self.tree.spot_key(&region)?;
        let mut copy = walk::Copy::default();
        if let Some(node) = self.tree.resolve(&region) {
            self.copy_node(node, &mut key, &range, walk::Level::TOP, &mut copy);
        }
        let text = crate::text::without_soft_hyphens(&copy.out).into_owned();
        (!text.is_empty()).then_some(text)
    }

    /// Writes the selection to the clipboard. Returns whether there was one.
    pub(crate) fn copy_selection(&mut self) -> bool {
        let Some(text) = self.selected_text() else {
            return false;
        };
        self.requests.push(HostRequest::WriteClipboard(text.into()));
        true
    }

    /// Drops the selection.
    pub fn clear_selection(&mut self) {
        self.selection.current = None;
        self.selection.drag = None;
        self.refresh_selection();
    }

    /// Selects everything in the region of the current selection or caret.
    pub(crate) fn select_all(&mut self) -> bool {
        let Some(selection) = &mut self.selection.current else {
            return false;
        };
        selection.unit = Unit::Char;
        selection.range = [0, spot::END].map(|offset| Caret {
            spot: selection.region.clone(),
            offset,
        });
        selection.base = selection.range.clone();
        self.refresh_selection();
        true
    }

    /// Brings the highlights up to date with the selection and the tree.
    pub(crate) fn refresh_selection(&mut self) {
        let mut marks = Vec::new();
        if let Some(selection) = &self.selection.current {
            let [start, end] = &selection.range;
            let keys = self.tree.caret_key(start).zip(self.tree.caret_key(end));
            match keys.zip(self.tree.spot_key(&selection.region)) {
                Some(((start, end), mut key)) => {
                    let range = walk::Range { start, end };
                    if let Some(region) = self.tree.resolve(&selection.region) {
                        self.tree
                            .mark_selection(region, &mut key, &range, &mut marks);
                    }
                }
                // What was selected is gone.
                None => self.selection.current = None,
            }
        }
        for id in std::mem::take(&mut self.selection.marked) {
            if !marks.iter().any(|&(m, _)| m == id)
                && let Some(node) = self.tree.nodes.get_mut(id)
                && node.selected.take().is_some()
            {
                self.tree.mark_paint(id);
            }
        }
        for (id, range) in marks {
            self.selection.marked.push(id);
            if let Some(node) = self.tree.nodes.get_mut(id)
                && node.selected.replace(range) != Some(range)
            {
                self.tree.mark_paint(id);
            }
        }
    }
}
