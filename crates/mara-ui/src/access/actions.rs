//! What can be done to a node, and doing it. The snapshot and the actions
//! share one judgement, so that nothing is performed that was not offered.

use super::AccessAction;
use crate::events::{Event, EventKind};
use crate::style::Role;
use crate::tree::{Node, NodeId, NodeKind};
use crate::ui::Ui;
use mara_types::{Key, KeyCode, KeyEvent, KeyState, Modifiers, Point};
use taffy::style::Overflow;

/// What a node takes from itself and everything above it.
#[derive(Clone, Copy, Default)]
pub(super) struct Context {
    /// It or an ancestor is cut off or leaving.
    cut: bool,
    pub hidden: bool,
    /// Behind a modal overlay.
    inert: bool,
    /// Inside the modal overlay or one above it.
    above_modal: bool,
    pub secret: bool,
    clicks: bool,
    keys: bool,
    /// Some ancestor can be scrolled.
    scrollable: bool,
    /// Some ancestor can be scrolled, not counting the node itself.
    below_scroll: bool,
}

fn handles(node: &Node, kind: EventKind) -> bool {
    node.handlers.iter().any(|h| h.kind == kind)
}

impl Context {
    pub(super) fn enter(mut self, ui: &Ui, id: NodeId, node: &Node, modal: Option<NodeId>) -> Self {
        self.cut |= node.suppressed || node.exiting;
        self.hidden = self.cut || !node.inherited.visible;
        if let Some(modal) = modal {
            if matches!(node.kind, NodeKind::Overlay(_)) {
                self.above_modal |= !ui.behind(id, modal);
            }
            // The anchor of an anchored modal overlay stays usable.
            self.inert = !self.above_modal && ui.behind(id, modal);
        }
        self.secret |= node.computed.meta.secret;
        self.clicks |= handles(node, EventKind::Click);
        self.keys |= handles(node, EventKind::KeyDown);
        self.below_scroll = self.scrollable;
        self.scrollable |= node.scroll_max != Point::ZERO;
        self
    }
}

impl Ui {
    pub(super) fn access_focusable(&self, node: &Node, here: Context) -> bool {
        !here.hidden
            && !node.inherited.disabled
            && node
                .computed
                .focusable
                .unwrap_or_else(|| handles(node, EventKind::Click))
    }

    pub(super) fn access_actions(&self, node: &Node, here: Context) -> Vec<AccessAction> {
        use AccessAction as A;
        let mut actions = Vec::new();
        if here.hidden || here.inert {
            return actions;
        }
        let role = node.computed.meta.role;
        if !node.inherited.disabled {
            // A widget inside something clickable, such as a checkbox beside
            // its label, is clicked through it.
            if handles(node, EventKind::Click) || (role.is_some() && here.clicks) {
                actions.push(A::Click);
            }
            if self.access_focusable(node, here) {
                actions.push(A::Focus);
            }
            if matches!(
                role,
                Some(Role::Slider | Role::Separator | Role::SpinButton)
            ) && here.keys
            {
                actions.extend([A::Increment, A::Decrement]);
            }
            if matches!(role, Some(Role::TextInput | Role::SpinButton)) && here.keys {
                actions.push(A::SetValue);
                if !here.secret {
                    actions.push(A::SetTextSelection);
                }
            }
        }
        if matches!(node.kind, NodeKind::VirtualList(_)) {
            actions.push(A::ScrollToIndex);
        }
        if here.below_scroll {
            actions.push(A::ScrollIntoView);
        }
        let overflow = node.computed.layout.overflow;
        if overflow.y == Overflow::Scroll || overflow.x == Overflow::Scroll {
            let (at, (least, most)) = (node.scroll, node.scroll_range());
            if overflow.y == Overflow::Scroll {
                actions.extend((at.y > least.y).then_some(A::ScrollUp));
                actions.extend((at.y < most.y).then_some(A::ScrollDown));
            }
            if overflow.x == Overflow::Scroll {
                actions.extend((at.x > least.x).then_some(A::ScrollLeft));
                actions.extend((at.x < most.x).then_some(A::ScrollRight));
            }
        }
        actions
    }

    /// Does what [`access_tree`](Ui::access_tree) offered for `node`, as if
    /// the user had. Returns `false`, doing nothing, if it is not on offer any
    /// more: the element is gone, hidden, disabled or behind a dialog.
    ///
    /// The result shows with the next frame.
    pub fn perform_access_action(&mut self, node: NodeId, action: AccessAction) -> bool {
        self.update(None);
        let modal = self.modal_overlay(false);
        let path = self.tree.path_to(node);
        let here = path.iter().fold(Context::default(), |above, &id| {
            match self.tree.nodes.get(id) {
                Some(n) if !matches!(n.kind, NodeKind::Fragment { .. }) => {
                    above.enter(self, id, n, modal)
                }
                _ => above,
            }
        });
        let Some(data) = self.tree.nodes.get(node) else {
            return false;
        };
        if !self.access_actions(data, here).contains(&action) {
            return false;
        }
        let (width, height) = (data.layout.size.width, data.layout.size.height);
        let offset = self.tree.scroll_target(node);
        let page = |size: f32| size * 0.8;
        let mut by_keyboard = false;
        match action {
            AccessAction::Click => {
                let mut click = Event {
                    click_count: 1,
                    ..Event::default()
                };
                self.dispatch(node, EventKind::Click, &mut click);
            }
            AccessAction::Focus => {
                self.input.keyboard_last = true;
                by_keyboard = true;
                self.set_focus(Some(node), true);
                self.reveal(node, None, true);
            }
            AccessAction::ScrollIntoView => self.reveal(node, None, true),
            AccessAction::ScrollUp => {
                let (to, step) = (
                    Point::new(offset.x, offset.y - page(height)),
                    Point::new(0.0, -page(height)),
                );
                self.tree.scroll_snapped(node, to, step, true);
            }
            AccessAction::ScrollDown => {
                let (to, step) = (
                    Point::new(offset.x, offset.y + page(height)),
                    Point::new(0.0, page(height)),
                );
                self.tree.scroll_snapped(node, to, step, true);
            }
            AccessAction::ScrollLeft => {
                let (to, step) = (
                    Point::new(offset.x - page(width), offset.y),
                    Point::new(-page(width), 0.0),
                );
                self.tree.scroll_snapped(node, to, step, true);
            }
            AccessAction::ScrollRight => {
                let (to, step) = (
                    Point::new(offset.x + page(width), offset.y),
                    Point::new(page(width), 0.0),
                );
                self.tree.scroll_snapped(node, to, step, true);
            }
            // Sliders already know their arrow keys.
            AccessAction::Increment => self.press(node, Key::ArrowUp, KeyCode::ArrowUp),
            AccessAction::Decrement => self.press(node, Key::ArrowDown, KeyCode::ArrowDown),
            AccessAction::SetValue
            | AccessAction::SetTextSelection
            | AccessAction::ScrollToIndex => {
                return false;
            }
        }
        self.finish_event(by_keyboard);
        true
    }

    /// Replaces the text value of an editable node by selecting all and typing `value`.
    pub(crate) fn set_access_value(&mut self, node: NodeId, value: &str) -> bool {
        self.update(None);
        let modal = self.modal_overlay(false);
        let path = self.tree.path_to(node);
        let here = path.iter().fold(Context::default(), |above, &id| {
            match self.tree.nodes.get(id) {
                Some(n) if !matches!(n.kind, NodeKind::Fragment { .. }) => {
                    above.enter(self, id, n, modal)
                }
                _ => above,
            }
        });
        let Some(data) = self.tree.nodes.get(node) else {
            return false;
        };
        if !self
            .access_actions(data, here)
            .contains(&AccessAction::SetValue)
        {
            return false;
        }
        self.set_focus(Some(node), true);
        let select_all = KeyEvent::new(
            Key::Character("a".into()),
            KeyCode::KeyA,
            KeyState::Pressed,
            Modifiers::CONTROL,
        );
        let mut ev = Event {
            key: Some(select_all),
            ..Event::default()
        };
        self.dispatch(node, EventKind::KeyDown, &mut ev);
        if value.is_empty() {
            let mut del = Event {
                key: Some(KeyEvent::new(
                    Key::Backspace,
                    KeyCode::Backspace,
                    KeyState::Pressed,
                    Modifiers::NONE,
                )),
                ..Event::default()
            };
            self.dispatch(node, EventKind::KeyDown, &mut del);
        } else {
            let mut typed = KeyEvent::new(
                Key::Unidentified,
                KeyCode::Unidentified,
                KeyState::Pressed,
                Modifiers::NONE,
            );
            typed.text = Some(value.to_string().into());
            let mut ev = Event {
                key: Some(typed),
                ..Event::default()
            };
            self.dispatch(node, EventKind::KeyDown, &mut ev);
        }
        self.finish_event(true);
        true
    }

    /// Moves the caret or selection of an editable control using character indices.
    pub(crate) fn set_access_selection(
        &mut self,
        node: NodeId,
        anchor: usize,
        focus: usize,
    ) -> bool {
        self.update(None);
        let modal = self.modal_overlay(false);
        let path = self.tree.path_to(node);
        let here = path.iter().fold(Context::default(), |above, &id| {
            match self.tree.nodes.get(id) {
                Some(n) if !matches!(n.kind, NodeKind::Fragment { .. }) => {
                    above.enter(self, id, n, modal)
                }
                _ => above,
            }
        });
        let Some(data) = self.tree.nodes.get(node) else {
            return false;
        };
        if here.secret
            || !self
                .access_actions(data, here)
                .contains(&AccessAction::SetTextSelection)
        {
            return false;
        }
        self.set_focus(Some(node), true);
        let mut ev = Event {
            text_selection_request: Some((anchor, focus)),
            ..Event::default()
        };
        let ran = self.dispatch(node, EventKind::SelectText, &mut ev).ran;
        self.finish_event(true);
        ran
    }

    /// Scrolls a virtual list straight to `index`, even if that row is not mounted.
    pub(crate) fn scroll_access_to_index(&mut self, node: NodeId, index: usize) -> bool {
        self.update(None);
        let Some(data) = self.tree.nodes.get(node) else {
            return false;
        };
        let NodeKind::VirtualList(state) = &data.kind else {
            return false;
        };
        if state.heights.len() == 0 {
            return false;
        }
        let clamped = index.min(state.heights.len().saturating_sub(1));
        self.tree
            .scroll_to_row(node, clamped, crate::RowAlign::Start);
        self.finish_event(false);
        true
    }

    fn press(&mut self, node: NodeId, key: Key, code: KeyCode) {
        let key = KeyEvent::new(key, code, KeyState::Pressed, Default::default());
        let mut event = Event {
            key: Some(key),
            ..Event::default()
        };
        self.dispatch(node, EventKind::KeyDown, &mut event);
    }
}
