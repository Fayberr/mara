//! Pointer events: hover, press, click and wheel.

use super::{Capture, LastClick, Press};
use crate::events::{Event, EventKind};
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;
use mara_scene::Cursor;
use mara_scene::host::HostRequest;
use mara_types::{
    CursorIcon, Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    WheelDelta,
};
use std::time::Duration;

/// Logical pixels per wheel line.
const LINE: f32 = 48.0;
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_SLOP: f32 = 4.0;
/// Two taps are further apart than two clicks.
const DOUBLE_TAP_SLOP: f32 = 24.0;

fn double_slop(kind: PointerType) -> f32 {
    match kind {
        PointerType::Touch => DOUBLE_TAP_SLOP,
        _ => DOUBLE_CLICK_SLOP,
    }
}

fn event_from(pointer: &PointerEvent) -> Event {
    Event {
        position: pointer.position,
        pointer_type: pointer.pointer_type,
        modifiers: pointer.modifiers,
        ..Event::default()
    }
}

impl Ui {
    /// Returns whether a handler or a default action used the event.
    pub(crate) fn pointer(&mut self, pointer: PointerEvent) -> bool {
        self.input.alt.pointer(pointer.kind);
        if pointer.pointer_type != PointerType::Mouse
            && let Some(handled) = self.finger(&pointer)
        {
            return handled;
        }
        if matches!(
            pointer.kind,
            PointerEventKind::Down(_) | PointerEventKind::Wheel(_)
        ) {
            self.stop_fling();
        }
        let id = pointer.id;
        let position = pointer.position;
        self.input.pointer_type = pointer.pointer_type;
        let captured = self
            .input
            .capture
            .filter(|c| c.pointer == id)
            .map(|c| c.node);
        match pointer.kind {
            PointerEventKind::Enter | PointerEventKind::Move => {
                self.input.pointer = Some(position);
                if self.scrollbar_drag(id, position) {
                    return true;
                }
                let hit = self.display.hit(position);
                let target = captured.or(hit);
                self.hover(target, &pointer);
                self.scrollbar_hover(hit, Some(position));
                let mut handled = false;
                if matches!(pointer.kind, PointerEventKind::Move) {
                    handled = self.select_move(id, position);
                }
                if matches!(pointer.kind, PointerEventKind::Move)
                    && let Some(target) = target
                {
                    let mut event = event_from(&pointer);
                    let done = self.dispatch(target, EventKind::PointerMove, &mut event);
                    handled |= done.ran;
                    if let Some(node) = done.capture {
                        self.capture_from_move(id, node);
                    }
                }
                self.update_cursor();
                handled
            }
            PointerEventKind::Leave => {
                self.input.pointer = None;
                self.scrollbar_hover(None, None);
                self.hover(None, &pointer);
                self.update_cursor();
                false
            }
            PointerEventKind::Down(button) => self.pointer_down(&pointer, button),
            PointerEventKind::Up(button) => {
                if button == PointerButton::Primary && self.scrollbar_release(Some(id)) {
                    return true;
                }
                if button == PointerButton::Primary {
                    self.select_release(Some(id));
                }
                self.pointer_up(&pointer, button, captured)
            }
            PointerEventKind::Cancel => {
                self.scrollbar_release(Some(id));
                self.select_release(Some(id));
                self.cancel_pointer(Some(id));
                false
            }
            PointerEventKind::Wheel(delta) => {
                let Some(target) = captured.or_else(|| self.display.hit(position)) else {
                    return false;
                };
                self.wheel(&pointer, target, delta)
            }
        }
    }

    /// A handler of a move took the pointer: what was pressed is no longer
    /// being clicked.
    fn capture_from_move(&mut self, id: PointerId, node: NodeId) {
        let held = self.input.press.is_some_and(|p| p.pointer == id);
        if !held || self.input.capture.is_some() {
            return;
        }
        self.input.capture = Some(Capture {
            pointer: id,
            node,
            button: PointerButton::Primary,
        });
        self.input.press = None;
        self.release_active();
        self.select_release(Some(id));
    }

    /// The press and release of a secondary button, as a right click sends.
    pub(crate) fn context_at(&mut self, position: Point) {
        let Some(target) = self.display.hit(position) else {
            return;
        };
        for kind in [EventKind::PointerDown, EventKind::PointerUp] {
            let mut event = Event {
                position,
                button: Some(PointerButton::Secondary),
                ..Event::default()
            };
            self.dispatch(target, kind, &mut event);
        }
    }

    fn wheel(&mut self, pointer: &PointerEvent, target: NodeId, delta: WheelDelta) -> bool {
        // Ctrl+wheel is also how Windows reports a touchpad pinch.
        if pointer.modifiers.control && self.listens(target, EventKind::Pinch) {
            let zoom = match delta {
                WheelDelta::Lines(_, y) => 1.1_f32.powf(y),
                WheelDelta::Pixels(_, y) => (y / 200.0).exp(),
            };
            let mut event = event_from(pointer);
            event.scale = zoom;
            return self.dispatch(target, EventKind::Pinch, &mut event).ran;
        }
        // Wheel notches glide. Touchpads report pixels or parts of a notch,
        // which are followed exactly, with the momentum the system gives them.
        let (smooth, delta) = match delta {
            WheelDelta::Lines(x, y) if x.fract() == 0.0 && y.fract() == 0.0 => {
                (true, Point::new(x * LINE, y * LINE))
            }
            WheelDelta::Lines(x, y) => (false, self.rail_pad(Point::new(x * LINE, y * LINE))),
            WheelDelta::Pixels(x, y) => (false, self.rail_pad(Point::new(x, y))),
        };
        let mut event = event_from(pointer);
        event.delta = delta;
        let done = self.dispatch(target, EventKind::Wheel, &mut event);
        if event.prevented || event.stopped {
            return done.ran;
        }
        self.wheel_scroll(target, delta, smooth) || done.ran
    }

    fn pointer_down(&mut self, pointer: &PointerEvent, button: PointerButton) -> bool {
        let primary = button == PointerButton::Primary;
        self.input.pointer = Some(pointer.position);
        self.input.keyboard_last = false;
        let under = self.display.hit(pointer.position);
        self.tooltip_close();
        self.overlay_press(under);
        // A release that never arrived must not count for this press.
        if self
            .input
            .capture
            .is_some_and(|c| c.pointer == pointer.id && c.button == button)
        {
            self.cancel_pointer(Some(pointer.id));
        }
        if primary {
            self.input.press = None;
            self.release_active();
            self.select_release(None);
        }
        if primary && self.scrollbar_press(pointer.id, pointer.position) {
            return true;
        }
        let Some(target) = under else {
            self.hover(None, pointer);
            if primary && !self.focus_trapped() {
                self.set_focus(None, false);
                self.clear_selection();
            }
            return false;
        };
        self.hover(Some(target), pointer);
        let path = self.tree.path_to(target);
        if primary {
            self.input.press = Some(Press {
                pointer: pointer.id,
                node: target,
                link: self.link_under(target, pointer.position),
            });
            for &node in &path {
                self.set_flag(node, |f| f.active = true);
            }
            self.input.active = path.clone();
        }
        let mut event = event_from(pointer);
        event.button = Some(button);
        if primary {
            event.click_count = self.count_press(target, pointer.position, pointer.pointer_type);
        }
        let done = self.dispatch(target, EventKind::PointerDown, &mut event);
        // The first button to capture keeps the pointer until it goes up.
        if let Some(node) = done.capture
            && self.input.capture.is_none_or(|c| c.pointer != pointer.id)
        {
            if let Some(other) = self.input.capture.take() {
                self.notify_cancel(other.node);
            }
            self.input.capture = Some(Capture {
                pointer: pointer.id,
                node,
                button,
            });
        }
        if primary && !event.prevented {
            let focus = path.iter().rev().copied().find(|&n| self.focusable(n));
            if focus.is_some() || !self.focus_trapped() {
                self.set_focus(focus, false);
            }
            // A node that takes the pointer drags something else.
            if done.capture.is_none() {
                self.select_press(pointer, target, event.click_count);
            }
        }
        done.ran
    }

    /// 1 for a press, 2 for the second of a double press and so on. Text
    /// selects words on the press, before any click has happened.
    pub(crate) fn count_press(
        &mut self,
        target: NodeId,
        position: Point,
        kind: PointerType,
    ) -> u32 {
        let now = (self.clock)();
        let slop = double_slop(kind);
        let count = match self.input.last_press {
            Some(last)
                if last.node == target
                    && now.saturating_duration_since(last.at) <= DOUBLE_CLICK
                    && (last.position.x - position.x).abs() <= slop
                    && (last.position.y - position.y).abs() <= slop =>
            {
                last.count + 1
            }
            _ => 1,
        };
        self.input.last_press = Some(LastClick {
            node: target,
            at: now,
            position,
            count,
        });
        count
    }

    fn pointer_up(
        &mut self,
        pointer: &PointerEvent,
        button: PointerButton,
        captured: Option<NodeId>,
    ) -> bool {
        let hit = self.display.hit(pointer.position);
        let mut handled = false;
        if let Some(target) = captured.or(hit) {
            let mut event = event_from(pointer);
            event.button = Some(button);
            handled = self.dispatch(target, EventKind::PointerUp, &mut event).ran;
        }
        let primary = button == PointerButton::Primary;
        let press = self
            .input
            .press
            .filter(|p| primary && p.pointer == pointer.id);
        if let Some(Press { node, link, .. }) = press {
            handled |= self.release_click(pointer, node, link, hit);
        }
        if press.is_some() {
            self.input.press = None;
            self.release_active();
        }
        if self
            .input
            .capture
            .is_some_and(|c| c.pointer == pointer.id && c.button == button)
        {
            self.input.capture = None;
        }
        self.hover(hit, pointer);
        self.update_cursor();
        handled
    }

    /// The click of a press on `pressed` released over `released`.
    pub(crate) fn release_click(
        &mut self,
        pointer: &PointerEvent,
        pressed: NodeId,
        link: Option<u64>,
        released: Option<NodeId>,
    ) -> bool {
        let Some(released) = released else {
            return false;
        };
        let mut handled = false;
        if pressed == released
            && let Some(link) = link
            && self.link_under(released, pointer.position) == Some(link)
        {
            let mut event = event_from(pointer);
            event.button = Some(PointerButton::Primary);
            event.link = Some(link);
            handled |= self.dispatch(released, EventKind::Link, &mut event).ran;
        }
        // Press and release on different children click their common parent.
        let a = self.tree.path_to(pressed);
        let b = self.tree.path_to(released);
        let common = a.iter().zip(&b).take_while(|(x, y)| x == y).last();
        if let Some((&target, _)) = common {
            handled |= self.click(target, pointer);
        }
        handled
    }

    fn click(&mut self, target: NodeId, pointer: &PointerEvent) -> bool {
        // A disabled element swallows the click.
        if self
            .tree
            .nodes
            .get(target)
            .is_none_or(|n| n.inherited.disabled)
        {
            return false;
        }
        let now = (self.clock)();
        let position = pointer.position;
        let slop = double_slop(pointer.pointer_type);
        let count = match self.input.last_click {
            Some(last)
                if last.node == target
                    && now.saturating_duration_since(last.at) <= DOUBLE_CLICK
                    && (last.position.x - position.x).abs() <= slop
                    && (last.position.y - position.y).abs() <= slop =>
            {
                last.count + 1
            }
            _ => 1,
        };
        self.input.last_click = Some(LastClick {
            node: target,
            at: now,
            position,
            count,
        });
        let mut event = event_from(pointer);
        event.button = Some(PointerButton::Primary);
        event.click_count = count;
        let mut ran = self.dispatch(target, EventKind::Click, &mut event).ran;
        if count == 2 {
            let mut event = Event {
                stopped: false,
                ..event
            };
            ran |= self
                .dispatch(target, EventKind::DoubleClick, &mut event)
                .ran;
        }
        ran
    }

    /// Moves hover to `target`, sending leave and enter. Returns whether it changed.
    pub(crate) fn hover(&mut self, target: Option<NodeId>, pointer: &PointerEvent) -> bool {
        let chain = target.map_or_else(Vec::new, |t| self.tree.path_to(t));
        if chain == self.input.hover {
            return false;
        }
        let old = std::mem::replace(&mut self.input.hover, chain.clone());
        let common = old.iter().zip(&chain).take_while(|(a, b)| a == b).count();
        let mut event = event_from(pointer);
        for &node in old[common..].iter().rev() {
            self.set_flag(node, |f| f.hovered = false);
            self.notify(node, EventKind::PointerLeave, &mut event);
        }
        for &node in &chain[common..] {
            self.set_flag(node, |f| f.hovered = true);
            self.notify(node, EventKind::PointerEnter, &mut event);
        }
        self.tooltip_over(&chain);
        true
    }

    #[cfg(feature = "effects")]
    pub(crate) fn pointer_position(&self) -> Option<Point> {
        self.input.pointer
    }

    /// Content can move under a resting pointer (scrolling, new rows).
    pub(crate) fn refresh_hover(&mut self) -> bool {
        let Some(position) = self.input.pointer else {
            return false;
        };
        if self.input.capture.is_some() {
            return false;
        }
        let pointer = PointerEvent::new(
            PointerId::MOUSE,
            PointerEventKind::Move,
            self.input.pointer_type,
            position,
            self.modifiers,
        );
        let changed = self.hover(self.display.hit(position), &pointer);
        #[cfg(feature = "effects")]
        self.point_effects();
        // Also when nothing moved: the element's cursor itself may have changed.
        self.update_cursor();
        changed
    }

    pub(crate) fn update_cursor(&mut self) {
        let node = self
            .input
            .capture
            .map(|c| c.node)
            .or_else(|| self.input.hover.last().copied());
        let over_link = node
            .zip(self.input.pointer)
            .is_some_and(|(n, at)| self.link_under(n, at).is_some());
        let cursor = if self.selection.is_dragging() {
            CursorIcon::Text.into()
        } else if over_link {
            CursorIcon::Pointer.into()
        } else {
            let data = node.and_then(|n| self.tree.nodes.get(n));
            let text =
                data.is_some_and(|n| matches!(n.kind, NodeKind::Text(_)) && n.inherited.selectable);
            match data.and_then(|n| n.inherited.cursor.clone()) {
                Some(cursor) => cursor,
                None if text && !node.is_some_and(|n| self.clickable(n)) => CursorIcon::Text.into(),
                None => Cursor::default(),
            }
        };
        if cursor != self.input.cursor {
            self.requests.push(match &cursor {
                Cursor::Icon(icon) => HostRequest::SetCursor(*icon),
                Cursor::Picture(picture) => HostRequest::SetCursorPicture(picture.clone()),
            });
            self.input.cursor = cursor;
        }
    }
}
