//! Keeping the keyboard where it was when the focused element is built again.
//!
//! A rebuild removes the element and mounts another one. The new one is found
//! by its [`focus_key`](crate::Styled::focus_key) or else its `test_id`,
//! inside the nearest ancestor that stayed, and only if exactly one element
//! there carries it: guessing would put Enter on the wrong button.

use crate::tree::{NodeId, Tree};
use crate::ui::Ui;
use mara_types::SharedStr;

/// What is known about a focused element before a change that may remove it.
pub(crate) struct FocusMemory {
    node: NodeId,
    key: SharedStr,
    /// From the window down to the element.
    path: Vec<NodeId>,
    /// Whether the focus ring showed.
    visible: bool,
}

fn key_of(tree: &Tree, id: NodeId) -> Option<&SharedStr> {
    let meta = &tree.nodes.get(id)?.computed.meta;
    meta.focus_key.as_ref().or(meta.test_id.as_ref())
}

impl Ui {
    /// The focused element, if it could be recognized again.
    pub(crate) fn focus_memory(&self) -> Option<FocusMemory> {
        let node = self.input.focus?;
        let key = key_of(&self.tree, node)?.clone();
        Some(FocusMemory {
            node,
            key,
            path: self.tree.path_to(node),
            visible: self
                .tree
                .nodes
                .get(node)
                .is_some_and(|n| n.interaction.focus_visible),
        })
    }

    /// Keeps `memory` if its element has been removed or is on its way out.
    pub(crate) fn note_focus_loss(&mut self, memory: Option<FocusMemory>) {
        let Some(memory) = memory else {
            return;
        };
        if self.tree.nodes.get(memory.node).is_none_or(|n| n.exiting) {
            self.lost_focus = Some(memory);
        }
    }

    /// Focuses the successor of a lost element, if it is there by now.
    /// Something else that took the keyboard meanwhile keeps it.
    pub(crate) fn restore_focus(&mut self) -> bool {
        let Some(memory) = &self.lost_focus else {
            return false;
        };
        // The old element may still hold it while it animates out.
        if self.input.focus.is_some_and(|f| f != memory.node) {
            self.lost_focus = None;
            return false;
        }
        let Some(successor) = self.successor(memory) else {
            return false;
        };
        let visible = memory.visible;
        self.lost_focus = None;
        self.set_focus(Some(successor), visible);
        true
    }

    fn successor(&self, memory: &FocusMemory) -> Option<NodeId> {
        let within = memory
            .path
            .iter()
            .rev()
            .skip(1)
            .copied()
            .find(|&id| self.tree.nodes.get(id).is_some_and(|n| !n.exiting))?;
        // Every overlay hangs there: a closed one must not hand its focus to
        // a namesake in another.
        if within == self.tree.overlay_layer {
            return None;
        }
        let mut found = None;
        let mut stack = vec![within];
        while let Some(id) = stack.pop() {
            let Some(node) = self.tree.nodes.get(id) else {
                continue;
            };
            stack.extend_from_slice(&node.children);
            if id != memory.node
                && key_of(&self.tree, id) == Some(&memory.key)
                && self.focusable(id)
                && self.can_receive(id)
                && found.replace(id).is_some()
            {
                return None;
            }
        }
        found
    }
}
