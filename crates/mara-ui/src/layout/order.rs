//! Children that stand in another order than in the code.
//!
//! Taffy places children in the order it is given them, so it gets them sorted. Everything that
//! reads the tree (focus, accessibility, selection) goes by the children as they are.

use crate::cells::Within;
use crate::tree::{NodeId, Tree};
use rustc_hash::{FxHashMap, FxHashSet};

/// Kept apart from the nodes, because few have an order.
#[derive(Default)]
pub(crate) struct Ordered {
    /// The nodes with an order other than 0.
    items: FxHashSet<NodeId>,
    /// The sorted children of the boxes they stand in.
    children: FxHashMap<NodeId, Vec<NodeId>>,
}

impl Tree {
    /// The children of a box in the order they are laid out and painted in.
    #[inline]
    pub(crate) fn placed_children(&self, id: NodeId) -> &[NodeId] {
        if !self.ordered.children.is_empty()
            && let Some(sorted) = self.ordered.children.get(&id)
        {
            return sorted;
        }
        &self.nodes[id].layout_children
    }

    pub(crate) fn note_order(&mut self, id: NodeId, order: i32) {
        if order != 0 {
            self.ordered.items.insert(id);
        } else {
            self.ordered.items.remove(&id);
        }
    }

    /// Sorts anew before each layout: any change to the children or their order asks for one.
    pub(super) fn sort_children(&mut self) {
        if self.ordered.items.is_empty() && self.ordered.children.is_empty() {
            return;
        }
        let mut ordered = std::mem::take(&mut self.ordered);
        ordered.children.clear();
        ordered.items.retain(|&id| self.nodes.contains_key(id));
        for &id in &ordered.items {
            let Some(parent) = self.box_parent_id(id) else {
                continue;
            };
            let node = &self.nodes[parent];
            if ordered.children.contains_key(&parent) || Within::of(&node.kind) == Within::Cells {
                continue;
            }
            let mut sorted = node.layout_children.clone();
            // Stable, so equal ones keep the order of the code.
            sorted.sort_by_key(|&child| {
                let node = self.nodes.get(child);
                node.map_or(0, |node| node.computed.paint.order())
            });
            ordered.children.insert(parent, sorted);
        }
        self.ordered = ordered;
    }
}
