//! How input treats overlays: dismissal, focus moving in and back, and Tab
//! staying inside.

use crate::events::{EventKind, Handler};
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;

impl Ui {
    /// The overlay root containing a node, if it is in one.
    pub(crate) fn overlay_of(&self, node: NodeId) -> Option<NodeId> {
        self.tree.path_to(node).into_iter().rev().find(|&n| {
            matches!(
                self.tree.nodes.get(n).map(|n| &n.kind),
                Some(NodeKind::Overlay(_))
            )
        })
    }

    /// Overlay roots that are open and visible, bottom first.
    pub(crate) fn open_overlays(&self) -> Vec<NodeId> {
        let mut roots = self.tree.overlay_roots();
        roots.retain(|&r| {
            self.tree
                .nodes
                .get(r)
                .is_some_and(|n| !n.exiting && !n.suppressed)
        });
        roots
    }

    /// A press on `target` closes the overlays it is outside of.
    pub(crate) fn overlay_press(&mut self, target: Option<NodeId>) {
        let open = self.open_overlays();
        if open.is_empty() {
            return;
        }
        let path = target.map_or_else(Vec::new, |t| self.tree.path_to(t));
        // Overlays up to the one pressed stay. Pressing the area around the
        // content of one (its scrim) is outside of it.
        let keep = match target.and_then(|t| self.overlay_of(t)) {
            Some(root) => {
                let index = open.iter().position(|&r| r == root).unwrap_or(open.len());
                if target == Some(root) {
                    index
                } else {
                    index + 1
                }
            }
            None => 0,
        };
        for &root in open.iter().skip(keep).rev() {
            let Some(state) = self.tree.overlay_state(root) else {
                continue;
            };
            if state.options.passive {
                continue;
            }
            // Its own anchor toggles it through its click handler.
            if state.anchor.is_some_and(|a| path.contains(&a)) {
                continue;
            }
            if !state.options.dismiss_outside {
                break;
            }
            state.open.set(false);
        }
    }

    /// Escape closes the topmost overlay that allows it. Returns whether one did.
    pub(crate) fn overlay_escape(&mut self) -> bool {
        for &root in self.open_overlays().iter().rev() {
            let Some(state) = self.tree.overlay_state(root) else {
                continue;
            };
            if state.options.passive {
                continue;
            }
            if state.options.dismiss_escape {
                state.open.set(false);
                return true;
            }
            return false;
        }
        false
    }

    /// Where keys go while nothing is focused: the top overlay, else the app.
    ///
    /// Boxes that only wrap one other, as `themed` does, are looked through up to the first that
    /// listens to keys. What could be focused itself is not: it gets keys once it is.
    pub(crate) fn unfocused_key_target(&self) -> Option<NodeId> {
        let top = self
            .open_overlays()
            .into_iter()
            .rev()
            .find(|&r| {
                self.tree
                    .overlay_state(r)
                    .is_some_and(|s| !s.options.passive)
            })
            .and_then(|r| self.tree.nodes.get(r)?.layout_children.first().copied());
        let outer = top.or_else(|| {
            let root = self.tree.nodes.get(self.tree.root)?;
            root.layout_children.first().copied()
        })?;
        let mut at = outer;
        while let Some(node) = self.tree.nodes.get(at) {
            if at != outer && self.focusable(at) {
                break;
            }
            let hears = |h: &Handler| matches!(h.kind, EventKind::KeyDown | EventKind::KeyUp);
            if node.handlers.iter().any(hears) {
                return Some(at);
            }
            let [only] = node.layout_children[..] else {
                break;
            };
            at = only;
        }
        Some(outer)
    }

    /// Whether the keyboard must stay inside an overlay. A modal one holds it
    /// too: what the pointer cannot reach, Tab must not either.
    fn holds_focus(&self, root: NodeId) -> bool {
        self.tree.overlay_state(root).is_some_and(|s| {
            let o = &s.options;
            o.trap_focus || (o.modal && o.take_focus && !o.passive)
        })
    }

    pub(crate) fn focus_trapped(&self) -> bool {
        self.open_overlays().iter().any(|&r| self.holds_focus(r))
    }

    /// The trees Tab walks, in order: the topmost holding overlay and what
    /// opened above it, or everything.
    pub(crate) fn tab_roots(&self) -> Vec<NodeId> {
        let open = self.open_overlays();
        match open.iter().rposition(|&r| self.holds_focus(r)) {
            Some(i) => open[i..].to_vec(),
            None => std::iter::once(self.tree.root).chain(open).collect(),
        }
    }

    /// Notes where focus was when an overlay opened, before anything inside
    /// could take it.
    pub(crate) fn overlay_remember(&mut self) {
        // Seen before focus is taken off anything on its way out.
        if let Some(focus) = self.input.focus {
            let path = self.tree.path_to(focus);
            for closed in &mut self.tree.closed {
                closed.held_focus |= path.contains(&closed.root);
            }
        }
        for key in std::mem::take(&mut self.tree.opened) {
            // An overlay opened by one that is closing, such as a dialog from
            // a menu item, returns to where that one would have returned to.
            let closed = &self.tree.closed;
            let mut focus = self
                .input
                .focus
                .or_else(|| closed.last().and_then(|c| c.previous_focus));
            for _ in 0..closed.len() {
                let Some(f) = focus else { break };
                let path = self.tree.path_to(f);
                match closed.iter().find(|c| path.contains(&c.root)) {
                    Some(c) => focus = c.previous_focus,
                    None => break,
                }
            }
            for root in self.tree.overlay_roots() {
                if let Some(state) = self.tree.overlay_state_mut(root)
                    && state.key == key
                {
                    state.previous_focus = focus;
                }
            }
        }
    }

    /// Moves focus into overlays that just opened and back out of closed ones.
    /// Returns whether focus changed.
    pub(crate) fn overlay_focus(&mut self) -> bool {
        let mut changed = false;
        for closed in std::mem::take(&mut self.tree.closed) {
            // Only if focus has not gone somewhere else in the meantime.
            let inside = self.input.focus.map_or(closed.held_focus, |f| {
                self.tree.path_to(f).contains(&closed.root)
            });
            let previous = closed.previous_focus.filter(|&p| self.focusable(p));
            if inside && let Some(previous) = previous {
                let visible = self.input.keyboard_last;
                self.set_focus(Some(previous), visible);
                changed = true;
            }
        }
        for root in self.open_overlays() {
            let Some(state) = self.tree.overlay_state(root) else {
                continue;
            };
            if !state.wants_focus {
                continue;
            }
            let trap = state.options.trap_focus;
            let inside = self
                .input
                .focus
                .is_some_and(|f| self.tree.path_to(f).contains(&root));
            if !inside {
                let first = self.focus_order(&[root]).first().copied();
                if first.is_some() || trap {
                    let visible = self.input.keyboard_last;
                    self.set_focus(first, visible);
                    changed = true;
                }
            }
            if let Some(state) = self.tree.overlay_state_mut(root) {
                state.wants_focus = false;
            }
        }
        changed
    }
}
