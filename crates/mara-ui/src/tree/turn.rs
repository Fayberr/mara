//! Finding out which way elements read when their style does not say it outright.

use super::{NodeId, NodeKind, Tree};
use crate::style::{Computed, Setting};
use crate::text::Direction;

impl Tree {
    /// The direction of a node whose own style is `own`: the one it sets, that of its text, or
    /// for overlays that of what they opened from.
    #[cold]
    pub(super) fn direction_of(
        &mut self,
        id: NodeId,
        own: &Computed,
        given: Direction,
    ) -> Direction {
        let given = match self.nodes.get(id).map(|node| &node.kind) {
            Some(NodeKind::Overlay(state)) => {
                match state
                    .options
                    .direction_from
                    .and_then(|source| source.get())
                    .or(state.anchor)
                    .or(state.opener)
                    .map(|opener| self.nodes.get(opener))
                {
                    Some(Some(opener)) => opener.inherited.text.direction,
                    // On its way out with its opener gone.
                    Some(None) => self.nodes[id].inherited.text.direction,
                    None => self.window_direction().unwrap_or(given),
                }
            }
            _ => given,
        };
        match own.direction {
            Some(Direction::ByText) => {
                let read = self.read_direction(id);
                self.by_text.insert(id, read);
                read.unwrap_or(given)
            }
            own => own.unwrap_or(given),
        }
    }

    /// The direction of the outermost element.
    fn window_direction(&self) -> Option<Direction> {
        let mut next = self.nodes.get(self.root)?.children.first();
        loop {
            let node = self.nodes.get(*next?)?;
            if !matches!(node.kind, NodeKind::Fragment { .. }) {
                return Some(node.inherited.text.direction);
            }
            next = node.children.first();
        }
    }

    /// The direction of the first letter in a subtree that has one, in reading order.
    fn read_direction(&self, id: NodeId) -> Option<Direction> {
        let node = self.nodes.get(id)?;
        if let NodeKind::Text(text) = &node.kind
            && let Some(direction) = Direction::of(&text.content.text)
        {
            return Some(direction);
        }
        // What is typed into a field.
        let typed = node.base.iter().rev().find_map(|setting| match setting {
            Setting::AriaValue(value) => Some(value),
            _ => None,
        });
        if let Some(direction) = typed.and_then(|value| Direction::of(value)) {
            return Some(direction);
        }
        node.children
            .iter()
            .find_map(|&child| self.read_direction(child))
    }

    /// Has elements that go by their text look at it again.
    #[cold]
    pub(super) fn read_directions(&mut self) {
        let mut known = std::mem::take(&mut self.by_text);
        // One that reads another way is put back when it is styled, if it still goes by its text.
        known.retain(|&id, before| {
            let same = self.nodes.contains_key(id) && self.read_direction(id) == *before;
            if !same {
                self.mark_style(id);
            }
            same
        });
        self.by_text = known;
    }

    /// Overlays go the way of elements that have just turned around.
    pub(super) fn turn_overlays(&mut self) {
        for root in self.overlay_roots() {
            self.mark_style(root);
        }
    }
}
