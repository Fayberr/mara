//! Keyboard events and focus.

use crate::events::{Event, EventKind};
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;
use mara_scene::host::HostRequest;
use mara_types::{Key, KeyEvent, KeyState};

impl Ui {
    /// Returns whether a handler or a default action used the event.
    pub(crate) fn key(&mut self, key: KeyEvent) -> bool {
        self.modifiers = key.modifiers;
        self.input.keyboard_last = true;
        // With nothing focused, the app's root element still gets shortcuts.
        let target = self.input.focus.or_else(|| {
            self.unfocused_key_target()
                .filter(|&t| self.tree.is_usable(t))
        });
        let kind = match key.state {
            KeyState::Pressed => EventKind::KeyDown,
            KeyState::Released => EventKind::KeyUp,
        };
        let alt_alone = self.input.alt.key(&key);
        let mut event = Event {
            modifiers: key.modifiers,
            alt_alone,
            key: Some(key.clone()),
            ..Event::default()
        };
        let requests = self.requests.len();
        let handled = target.is_some_and(|t| self.dispatch(t, kind, &mut event).ran);
        if kind != EventKind::KeyDown || event.prevented || event.stopped {
            return handled;
        }
        let command = key.modifiers.control || key.modifiers.alt || key.modifiers.super_key;
        let mut used = false;
        match &key.key {
            Key::Character(c) if (key.modifiers.control || key.modifiers.super_key) => {
                // A field that copied its own selection has the last word.
                let copied = self.requests[requests..]
                    .iter()
                    .any(|r| matches!(r, HostRequest::WriteClipboard(_)));
                if c.eq_ignore_ascii_case("c") && !copied {
                    used = self.copy_selection();
                } else if c.eq_ignore_ascii_case("a") && !self.focus_edits_text() {
                    used = self.select_all();
                }
            }
            Key::Escape if !command => {
                self.tooltip_close();
                used = self.overlay_escape();
            }
            Key::Tab if !command => {
                used = self.focus_next(key.modifiers.shift);
            }
            Key::Enter | Key::Space if !command => {
                // Held down on something clickable it clicks once and, unlike
                // elsewhere, never scrolls.
                used = self.input.focus.is_some_and(|f| self.clickable(f));
                if let Some(focus) = self.input.focus
                    && !key.repeat
                {
                    let mut click = Event {
                        modifiers: key.modifiers,
                        click_count: 1,
                        ..Event::default()
                    };
                    used |= self.dispatch(focus, EventKind::Click, &mut click).ran;
                }
            }
            _ => {}
        }
        // Whatever a key has no other use for scrolls.
        if !used {
            used = self.scroll_key(&key);
        }
        handled || used
    }

    /// Leaves such as text fields have a select all of their own.
    fn focus_edits_text(&self) -> bool {
        let focus = self.input.focus.and_then(|f| self.tree.nodes.get(f));
        focus.is_some_and(|n| matches!(n.kind, NodeKind::Leaf(_)))
    }

    /// Whether a click on `id` would reach a handler.
    pub(crate) fn clickable(&self, id: NodeId) -> bool {
        self.tree.path_to(id).iter().any(|&n| {
            self.tree
                .nodes
                .get(n)
                .is_some_and(|n| n.handlers.iter().any(|h| h.kind == EventKind::Click))
        })
    }

    pub(crate) fn focusable(&self, id: NodeId) -> bool {
        self.tree.nodes.get(id).is_some_and(|node| {
            let default = || {
                // Key handlers alone do not count: they are how containers
                // listen for shortcuts.
                node.handlers.iter().any(|h| h.kind == EventKind::Click)
            };
            node.computed.focusable.unwrap_or_else(default) && self.tree.is_usable(id)
        })
    }

    /// `visible` is true when focus moved through the keyboard.
    pub(crate) fn set_focus(&mut self, node: Option<NodeId>, visible: bool) {
        #[cfg(feature = "native-view")]
        {
            self.tree.leaf.passed_focus = None;
        }
        if self.input.focus == node {
            if let Some(id) = node {
                self.set_flag(id, |f| f.focus_visible = visible);
            }
            return;
        }
        let old = std::mem::replace(&mut self.input.focus, node);
        self.tree.access_changed.set(true);
        if let Some(id) = old {
            self.set_flag(id, |f| {
                f.focused = false;
                f.focus_visible = false;
            });
            self.notify(id, EventKind::Blur, &mut Event::default());
        }
        if visible && let Some(id) = node {
            let path = self.tree.path_to(id);
            self.tooltip_over(&path);
        } else if node.is_none() {
            self.tooltip_close();
        }
        // A blur handler may have moved focus again.
        if self.input.focus == node
            && let Some(id) = node
        {
            self.set_flag(id, |f| {
                f.focused = true;
                f.focus_visible = visible;
            });
            self.notify(id, EventKind::Focus, &mut Event::default());
        }
    }

    /// The focusable nodes below `roots`, in tree order.
    pub(crate) fn focus_order(&self, roots: &[NodeId]) -> Vec<NodeId> {
        let mut order = Vec::new();
        let mut stack: Vec<NodeId> = roots.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            if let Some(node) = self.tree.nodes.get(id) {
                stack.extend(node.layout_children.iter().rev());
            }
            let stops = self
                .tree
                .nodes
                .get(id)
                .is_some_and(|n| n.computed.tab_stop != Some(false));
            if stops && self.focusable(id) {
                order.push(id);
            }
        }
        order
    }

    /// Tab order is tree order, overlays last.
    pub(crate) fn focus_next(&mut self, backwards: bool) -> bool {
        let order = self.focus_order(&self.tab_roots());
        if order.is_empty() {
            return false;
        }
        let len = order.len();
        let current = self
            .input
            .focus
            .and_then(|f| order.iter().position(|&id| id == f));
        let next = match current {
            Some(i) if backwards => (i + len - 1) % len,
            Some(i) => (i + 1) % len,
            None if backwards => len - 1,
            None => 0,
        };
        self.set_focus(Some(order[next]), true);
        self.reveal(order[next], None, true);
        true
    }
}
