//! Which nodes input may still reach, and letting go of the ones it may not.
//!
//! A node can be hidden, disabled, cut off, on its way out, behind a modal
//! overlay or gone while something still points at it: focus, a held pointer
//! button, a scrollbar drag, a pending paste. Everything that delivers input
//! later than it picked its target asks here again.

use crate::events::{Event, EventKind};
use crate::overlay::Anchor;
use crate::tree::{NodeId, Tree};
use crate::ui::Ui;
use mara_types::PointerId;

impl Tree {
    /// Whether the user can see the node: mounted, visible, not cut off with
    /// its text and not on its way out. Styles must be up to date.
    pub(crate) fn is_present(&self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        if !node.inherited.visible || node.exiting {
            return false;
        }
        let mut next = Some(id);
        while let Some(node) = next.and_then(|n| self.nodes.get(n)) {
            if node.suppressed {
                return false;
            }
            next = node.parent;
        }
        true
    }

    /// Present and enabled.
    pub(crate) fn is_usable(&self, id: NodeId) -> bool {
        self.is_present(id) && self.nodes.get(id).is_some_and(|n| !n.inherited.disabled)
    }
}

impl Ui {
    /// The topmost modal overlay, of those that also take focus if asked.
    pub(crate) fn modal_overlay(&self, taking_focus: bool) -> Option<NodeId> {
        self.open_overlays().into_iter().rev().find(|&root| {
            self.tree.overlay_state(root).is_some_and(|s| {
                let o = &s.options;
                o.modal && !o.passive && (o.take_focus || !taking_focus)
            })
        })
    }

    /// Whether the modal overlay `modal` keeps input away from `id`. The
    /// element it is anchored to stays usable, as it is for the pointer.
    pub(crate) fn behind(&self, id: NodeId, modal: NodeId) -> bool {
        if let Some(state) = self.tree.overlay_state(modal)
            && state.options.anchor != Anchor::Window
            && state.anchor == Some(id)
        {
            return false;
        }
        let open = self.open_overlays();
        let position = |root| open.iter().position(|&r| r == root);
        let Some(top) = position(modal) else {
            return false;
        };
        self.overlay_of(id)
            .and_then(position)
            .is_none_or(|at| at < top)
    }

    /// Whether an event meant for `id` may still be delivered to it.
    pub(crate) fn can_receive(&self, id: NodeId) -> bool {
        self.tree.is_usable(id)
            && self
                .modal_overlay(false)
                .is_none_or(|m| !self.behind(id, m))
    }

    /// Ends the pointer's hold on the node that captured it and forgets the
    /// press, so that no click follows. `None` means every pointer.
    pub(crate) fn cancel_pointer(&mut self, pointer: Option<PointerId>) {
        let matches = |id: PointerId| pointer.is_none_or(|p| p == id);
        if self.input.press.is_some_and(|p| matches(p.pointer)) {
            self.input.press = None;
            self.release_active();
        }
        if let Some(capture) = self.input.capture.filter(|c| matches(c.pointer)) {
            self.input.capture = None;
            self.notify_cancel(capture.node);
        }
    }

    /// Tells a node that captured the pointer that no release will follow.
    pub(crate) fn notify_cancel(&mut self, node: NodeId) {
        let mut event = Event {
            position: self.input.pointer.unwrap_or_default(),
            modifiers: self.modifiers,
            ..Event::default()
        };
        self.dispatch(node, EventKind::PointerCancel, &mut event);
    }

    pub(crate) fn release_active(&mut self) {
        for node in std::mem::take(&mut self.input.active) {
            self.set_flag(node, |f| f.active = false);
        }
    }

    /// Lets go of nodes that stopped being able to take input since it was
    /// given to them. Returns whether anything changed.
    pub(crate) fn revalidate_input(&mut self) -> bool {
        let mut changed = false;
        if let Some(focus) = self.input.focus
            && (!self.tree.is_usable(focus)
                || self
                    .modal_overlay(true)
                    .is_some_and(|m| self.behind(focus, m)))
        {
            self.set_focus(None, false);
            changed = true;
        }
        if let Some(capture) = self.input.capture
            && !self.tree.is_usable(capture.node)
        {
            self.cancel_pointer(Some(capture.pointer));
            changed = true;
        }
        if let Some(press) = self.input.press
            && !self.tree.is_usable(press.node)
        {
            self.input.press = None;
            self.release_active();
            changed = true;
        }
        if self
            .dragging
            .is_some_and(|(_, node)| !self.tree.is_present(node))
        {
            self.scrollbar_release(None);
            changed = true;
        }
        changed
    }
}
