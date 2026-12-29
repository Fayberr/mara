//! Naming places in the tree so that they compare in reading order and still
//! mean the same after the rows of a virtual list have come and gone.
//!
//! A place is compared by its key: the child indices from the window down to
//! the node, then twice the byte offset. Inside a text node the key step of an
//! inline element is `2 * box position + 1`, which sorts it between the offsets
//! before and after it. Below a virtual list the step is the row's position in
//! the data, so rows that are not mounted have keys too.

use crate::tree::{NodeId, NodeKind, Tree};

/// An offset behind all content of a node.
pub(super) const END: usize = usize::MAX >> 1;

/// A node, or a place below a row of a virtual list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    /// The node itself, or the virtual list when `row` is set.
    node: NodeId,
    /// The id of the row the list gave the item.
    row: Option<u64>,
    /// Key steps from the row's box down to the node.
    rel: Vec<u64>,
}

/// A position between characters, or before (0) or after an element that is
/// copied as a whole.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Caret {
    pub spot: Spot,
    pub offset: usize,
}

impl Tree {
    /// Appends the key step from `parent` to its child number `index`.
    pub(super) fn push_step(&self, parent: NodeId, index: usize, key: &mut Vec<u64>) {
        if let Some(NodeKind::Text(text)) = self.nodes.get(parent).map(|n| &n.kind) {
            let at = text.content.boxes.get(index).map_or(0, |b| b.index);
            key.push(at as u64 * 2 + 1);
        }
        key.push(index as u64);
    }

    fn steps(&self, path: &[NodeId], key: &mut Vec<u64>) -> Option<()> {
        for pair in path.windows(2) {
            let parent = self.nodes.get(pair[0])?;
            let index = parent.children.iter().position(|&c| c == pair[1])?;
            self.push_step(pair[0], index, key);
        }
        Some(())
    }

    /// The name of a mounted node. The outermost virtual list above it decides
    /// the row.
    pub(super) fn spot_of(&self, id: NodeId) -> Spot {
        let path = self.path_to(id);
        for window in 0..path.len().saturating_sub(2) {
            let (list, rows, row) = (path[window], path[window + 1], path[window + 2]);
            let listed = matches!(
                self.nodes.get(list).map(|n| &n.kind),
                Some(NodeKind::VirtualList(_))
            );
            if !listed {
                continue;
            }
            let Some(rows) = self.nodes.get(rows) else {
                break;
            };
            let NodeKind::Fragment { slots } = &rows.kind else {
                continue;
            };
            let slot = rows.children.iter().position(|&c| c == row);
            if let Some(slot) = slot.and_then(|i| slots.get(i)) {
                let mut rel = Vec::new();
                if self.steps(&path[window + 2..], &mut rel).is_some() {
                    return Spot {
                        node: list,
                        row: Some(slot.id),
                        rel,
                    };
                }
            }
        }
        Spot {
            node: id,
            row: None,
            rel: Vec::new(),
        }
    }

    /// `None` once the node or the row's item is gone.
    pub(super) fn spot_key(&self, spot: &Spot) -> Option<Vec<u64>> {
        if !self.nodes.contains_key(spot.node) {
            return None;
        }
        let mut key = Vec::new();
        self.steps(&self.path_to(spot.node), &mut key)?;
        if let Some(row) = spot.row {
            let NodeKind::VirtualList(state) = &self.nodes.get(spot.node)?.kind else {
                return None;
            };
            key.push(state.heights.index_of(row)? as u64);
            key.extend_from_slice(&spot.rel);
        }
        Some(key)
    }

    pub(super) fn caret_key(&self, caret: &Caret) -> Option<Vec<u64>> {
        let mut key = self.spot_key(&caret.spot)?;
        key.push(caret.offset.min(END) as u64 * 2);
        Some(key)
    }

    /// The box of a mounted row.
    pub(super) fn row_box(&self, list: NodeId, row: u64) -> Option<NodeId> {
        let rows = self.nodes.get(*self.nodes.get(list)?.children.first()?)?;
        let NodeKind::Fragment { slots } = &rows.kind else {
            return None;
        };
        let at = slots.iter().position(|s| s.id == row && !s.leaving)?;
        rows.children.get(at).copied()
    }

    /// The mounted node a spot names, if it is mounted now.
    pub(super) fn resolve(&self, spot: &Spot) -> Option<NodeId> {
        let Some(row) = spot.row else {
            return self.nodes.contains_key(spot.node).then_some(spot.node);
        };
        let mut id = self.row_box(spot.node, row)?;
        let mut steps = spot.rel.iter();
        while let Some(&step) = steps.next() {
            let node = self.nodes.get(id)?;
            let index = match node.kind {
                NodeKind::Text(_) => *steps.next()?,
                _ => step,
            };
            id = *node.children.get(usize::try_from(index).ok()?)?;
        }
        Some(id)
    }

    /// The outermost node of the unbroken chain of selectable nodes around
    /// `id`. One drag cannot leave it. `None` if `id` is not selectable.
    pub(crate) fn selection_region(&self, id: NodeId) -> Option<NodeId> {
        let mut region = None;
        let mut next = Some(id);
        while let Some((id, node)) = next.and_then(|i| self.nodes.get(i).map(|n| (i, n))) {
            if !node.inherited.selectable {
                break;
            }
            region = Some(id);
            next = node.parent;
        }
        region
    }
}
