//! Fingers and pens: taps, long presses, drags that scroll with momentum, and
//! pinches. A mouse never comes through here.
//!
//! A finger presses what it lands on at once, as a mouse does. If it then
//! moves past a small slop and something under it can scroll that way, the
//! press is cancelled and the finger scrolls, unless the element that captured
//! it keeps that direction (see `TouchAction`).

mod momentum;
mod pinch;
mod reach;

use super::{Capture, Press};
use crate::events::{Event, EventKind};
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_types::{Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType};
use momentum::{Fling, Pad, release_velocity};
use pinch::Pinch;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Movement in logical pixels that turns a press into a drag.
const SLOP: f32 = 8.0;
/// How long a finger rests before it counts as a long press.
const LONG_PRESS: Duration = Duration::from_millis(500);
/// The pressed look waits this long inside something that can scroll, so that
/// scrolling does not flash what the finger lands on.
const ACTIVE_DELAY: Duration = Duration::from_millis(100);
/// This much more movement along one axis than the other locks scrolling to it.
const RAIL: f32 = 1.5;
/// Controls smaller than this are reached from just beside them.
const TARGET: f32 = 44.0;

#[derive(Default)]
pub(crate) struct TouchState {
    /// The finger or pen that taps, presses or scrolls.
    first: Option<Finger>,
    /// The other finger of a pinch.
    second: Option<Pinch>,
    fling: Option<Fling>,
    /// When the pressed look of a quick tap goes again.
    flash: Option<Instant>,
    pad: Pad,
}

impl TouchState {
    /// The view's pixels changed size by `factor`, as with UI zoom: fingers
    /// recorded in the old ones must still be where they are. Without this a
    /// pinch that zooms would fight itself.
    pub(crate) fn rescale(&mut self, factor: f32) {
        let scale = |p: &mut Point| *p = Point::new(p.x * factor, p.y * factor);
        if let Some(finger) = &mut self.first {
            scale(&mut finger.start);
            scale(&mut finger.at);
            finger.trail.iter_mut().for_each(|(_, p)| scale(p));
        }
        if let Some(pinch) = &mut self.second {
            pinch.rescale(factor);
        }
        if let Some(fling) = &mut self.fling {
            scale(&mut fling.velocity);
            scale(&mut fling.applied);
        }
    }
}

struct Finger {
    id: PointerId,
    kind: PointerType,
    start: Point,
    at: Point,
    /// Recent positions, for the speed at release.
    trail: VecDeque<(Instant, Point)>,
    gesture: Gesture,
    /// What was touched.
    target: Option<NodeId>,
    /// Went further than the slop.
    moved: bool,
    /// The pointer down handler called `prevent_default`.
    prevented: bool,
    count: u32,
    long_press_due: Option<Instant>,
    active_due: Option<Instant>,
}

#[derive(Clone, Copy)]
enum Gesture {
    /// Down and not yet decided. Moves go to the element only if it did not
    /// capture the finger while also letting drags scroll.
    Pressing {
        forward: bool,
    },
    /// Scrolling. `axis` is `Some(true)` when locked sideways.
    Panning {
        axis: Option<bool>,
        target: NodeId,
    },
    /// The finger belongs to the element under it.
    Owned,
    /// A long press was used; moves go to the capture or the selection.
    Held,
    /// Touched down on a fling and stopped it: may scroll, never clicks.
    Caught,
    Pinching,
}

fn length(p: Point) -> f32 {
    p.x.hypot(p.y)
}

fn minus(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn lock(delta: Point, axis: Option<bool>) -> Point {
    match axis {
        Some(true) => Point::new(delta.x, 0.0),
        Some(false) => Point::new(0.0, delta.y),
        None => delta,
    }
}

fn rail(d: Point) -> Option<bool> {
    let (x, y) = (d.x.abs(), d.y.abs());
    if x > y * RAIL {
        Some(true)
    } else if y > x * RAIL {
        Some(false)
    } else {
        None
    }
}

fn touch_event(pointer: &PointerEvent, position: Point) -> Event {
    Event {
        position,
        pointer_type: pointer.pointer_type,
        modifiers: pointer.modifiers,
        pressure: pointer.pressure,
        tilt: pointer.tilt,
        ..Event::default()
    }
}

impl Ui {
    /// A finger or pen event. `None` hands it to the mouse path: a pen in the
    /// air hovers as a mouse does.
    pub(crate) fn finger(&mut self, pointer: &PointerEvent) -> Option<bool> {
        let id = pointer.id;
        let in_use = self.touch.first.as_ref().is_some_and(|f| f.id == id)
            || self.touch.second.as_ref().is_some_and(|s| s.id == id);
        match pointer.kind {
            PointerEventKind::Down(PointerButton::Primary) => Some(self.finger_down(pointer)),
            // Barrel buttons and the like act as mouse buttons.
            PointerEventKind::Down(_) | PointerEventKind::Up(_) if !in_use => None,
            PointerEventKind::Move if in_use => Some(self.finger_move(pointer)),
            PointerEventKind::Move if pointer.pointer_type == PointerType::Pen => None,
            PointerEventKind::Up(PointerButton::Primary) if in_use => Some(self.finger_up(pointer)),
            PointerEventKind::Cancel => {
                if in_use {
                    self.cancel_touch();
                }
                Some(false)
            }
            PointerEventKind::Wheel(_) => None,
            PointerEventKind::Leave | PointerEventKind::Enter
                if pointer.pointer_type == PointerType::Pen =>
            {
                None
            }
            _ => Some(false),
        }
    }

    fn finger_down(&mut self, pointer: &PointerEvent) -> bool {
        let id = pointer.id;
        let at = pointer.position;
        if let Some(first) = &self.touch.first {
            if first.id == id {
                // A lift that never arrived.
                self.cancel_touch();
            } else {
                return self.second_down(pointer);
            }
        }
        // A finger leaves no mouse hover behind.
        self.input.pointer = None;
        self.scrollbar_hover(None, None);
        self.hover(None, pointer);
        self.input.keyboard_last = false;
        let now = (self.clock)();
        let mut finger = Finger {
            id,
            kind: pointer.pointer_type,
            start: at,
            at,
            trail: VecDeque::from([(now, at)]),
            gesture: Gesture::Pressing { forward: true },
            target: None,
            moved: false,
            prevented: false,
            count: 1,
            long_press_due: now.checked_add(LONG_PRESS),
            active_due: None,
        };
        // Touching a fling stops it and does nothing else.
        if self.touch.fling.take().is_some() {
            finger.gesture = Gesture::Caught;
            finger.long_press_due = None;
            finger.target = self.display.hit(at);
            self.touch.first = Some(finger);
            return true;
        }
        if self.touch.flash.take().is_some() {
            self.release_active();
        }
        // A pen is as precise as a mouse.
        let under = match pointer.pointer_type {
            PointerType::Touch => self.touch_hit(at),
            _ => self.display.hit(at),
        };
        self.tooltip_close();
        self.overlay_press(under);
        self.cancel_pointer(Some(id));
        self.input.press = None;
        self.release_active();
        self.select_release(None);
        finger.target = under;
        let Some(target) = under else {
            self.touch.first = Some(finger);
            return false;
        };
        let path = self.tree.path_to(target);
        self.input.press = Some(Press {
            pointer: id,
            node: target,
            link: self.link_under(target, at),
        });
        if path.iter().any(|&n| self.can_scroll(n)) {
            finger.active_due = now.checked_add(ACTIVE_DELAY);
        } else {
            self.press_look(target);
        }
        finger.count = self.count_press(target, at, pointer.pointer_type);
        let mut event = touch_event(pointer, at);
        event.button = Some(PointerButton::Primary);
        event.click_count = finger.count;
        let done = self.dispatch(target, EventKind::PointerDown, &mut event);
        finger.prevented = event.prevented;
        if let Some(node) = done.capture {
            self.input.capture = Some(Capture {
                pointer: id,
                node,
                button: PointerButton::Primary,
            });
            let shares = [true, false]
                .iter()
                .any(|&h| self.captured_lets_scroll(node, h));
            finger.gesture = if shares {
                Gesture::Pressing { forward: false }
            } else {
                Gesture::Owned
            };
        }
        self.touch.first = Some(finger);
        done.ran
    }

    fn finger_move(&mut self, pointer: &PointerEvent) -> bool {
        if self.touch.second.is_some() {
            return self.pinch_move(pointer);
        }
        let now = (self.clock)();
        let Some(finger) = &mut self.touch.first else {
            return false;
        };
        if finger.id != pointer.id {
            return false;
        }
        let at = pointer.position;
        let last = std::mem::replace(&mut finger.at, at);
        finger.trail.push_back((now, at));
        while finger.trail.len() > 2
            && finger
                .trail
                .front()
                .is_some_and(|&(t, _)| now.saturating_duration_since(t) > momentum::VELOCITY_WINDOW)
        {
            finger.trail.pop_front();
        }
        let d = minus(at, finger.start);
        if length(d) > SLOP && !finger.moved {
            finger.moved = true;
            finger.long_press_due = None;
        }
        let (gesture, moved, start, target) =
            (finger.gesture, finger.moved, finger.start, finger.target);
        match gesture {
            Gesture::Pressing { forward } if !moved => forward && self.forward_move(pointer),
            Gesture::Pressing { .. } | Gesture::Caught if moved => {
                let horizontal = d.x.abs() > d.y.abs();
                let captured = self.input.capture.filter(|c| c.pointer == pointer.id);
                let allowed = match captured {
                    Some(c) => self.captured_lets_scroll(c.node, horizontal),
                    None => target.is_some_and(|t| self.path_lets_scroll(t, horizontal)),
                };
                let scroller = allowed
                    .then(|| target.and_then(|t| self.pan_target(t, horizontal)))
                    .flatten();
                let Some(scroller) = scroller else {
                    if let Some(finger) = &mut self.touch.first {
                        finger.gesture = match gesture {
                            Gesture::Caught => Gesture::Caught,
                            _ => Gesture::Owned,
                        };
                    }
                    return self.forward_move(pointer);
                };
                self.cancel_pointer(Some(pointer.id));
                self.release_active();
                let axis = rail(d);
                if let Some(finger) = &mut self.touch.first {
                    finger.active_due = None;
                    finger.gesture = Gesture::Panning {
                        axis,
                        target: scroller,
                    };
                }
                // From where the slop was crossed: nothing jumps, and from
                // then on the content stays under the finger.
                let grip = SLOP / length(d);
                let from = Point::new(start.x + d.x * grip, start.y + d.y * grip);
                self.pan(pointer, scroller, lock(minus(at, from), axis));
                true
            }
            Gesture::Panning { axis, target } => {
                self.pan(pointer, target, lock(minus(at, last), axis));
                true
            }
            Gesture::Owned => self.forward_move(pointer),
            Gesture::Held => {
                let selecting = self.select_move(pointer.id, at);
                self.forward_move(pointer) || selecting
            }
            _ => false,
        }
    }

    fn forward_move(&mut self, pointer: &PointerEvent) -> bool {
        let target = self
            .input
            .capture
            .filter(|c| c.pointer == pointer.id)
            .map(|c| c.node)
            .or_else(|| self.touch.first.as_ref().and_then(|f| f.target));
        let Some(target) = target.filter(|&t| self.tree.nodes.contains_key(t)) else {
            return false;
        };
        let mut event = touch_event(pointer, pointer.position);
        self.dispatch(target, EventKind::PointerMove, &mut event)
            .ran
    }

    /// Scrolls by a finger movement. Returns whether anything moved.
    fn pan(&mut self, pointer: &PointerEvent, target: NodeId, delta: Point) -> bool {
        if delta == Point::ZERO || !self.tree.nodes.contains_key(target) {
            return false;
        }
        let mut event = touch_event(pointer, pointer.position);
        // A finger moving down brings earlier content, as a positive wheel
        // delta does.
        event.delta = delta;
        self.dispatch(target, EventKind::Wheel, &mut event);
        if event.prevented || event.stopped {
            return true;
        }
        self.wheel_scroll(target, delta, false)
    }

    fn finger_up(&mut self, pointer: &PointerEvent) -> bool {
        if self.touch.second.is_some() {
            return self.pinch_up(pointer);
        }
        let now = (self.clock)();
        let Some(mut finger) = self.touch.first.take_if(|f| f.id == pointer.id) else {
            return false;
        };
        let at = pointer.position;
        let mut handled = false;
        match finger.gesture {
            Gesture::Pressing { .. } | Gesture::Owned => {
                handled = self.tap(pointer, &finger);
            }
            Gesture::Held => {
                self.select_release(Some(pointer.id));
                let captured = self.input.capture.filter(|c| c.pointer == pointer.id);
                if let Some(capture) = captured {
                    let mut event = touch_event(pointer, at);
                    event.button = Some(PointerButton::Primary);
                    handled = self
                        .dispatch(capture.node, EventKind::PointerUp, &mut event)
                        .ran;
                    self.input.capture = None;
                }
                self.release_active();
            }
            Gesture::Panning { axis, target } => {
                finger.trail.push_back((now, at));
                let (x, y) = self.tree.held_past_end();
                if let Some(velocity) = release_velocity(&finger.trail, now) {
                    let velocity = lock(velocity, axis);
                    self.tree
                        .release_pulls(Point::new(-velocity.x, -velocity.y));
                    // What is pulled springs back, and only the rest goes on.
                    let left = Point::new(
                        if x { 0.0 } else { velocity.x },
                        if y { 0.0 } else { velocity.y },
                    );
                    self.start_fling(target, left, now);
                } else {
                    self.tree.let_go();
                }
                handled = true;
            }
            Gesture::Caught | Gesture::Pinching => {}
        }
        self.update_cursor();
        handled
    }

    /// A lift that may click.
    fn tap(&mut self, pointer: &PointerEvent, finger: &Finger) -> bool {
        let at = pointer.position;
        let captured = self.input.capture.filter(|c| c.pointer == pointer.id);
        let mut handled = false;
        let target = captured.map(|c| c.node).or_else(|| self.display.hit(at));
        if let Some(target) = target {
            let mut event = touch_event(pointer, at);
            event.button = Some(PointerButton::Primary);
            event.click_count = finger.count;
            handled = self.dispatch(target, EventKind::PointerUp, &mut event).ran;
        }
        let Some(press) = self.input.press.filter(|p| p.pointer == pointer.id) else {
            self.input.capture = None;
            return handled;
        };
        self.input.press = None;
        self.input.capture = None;
        // A finger wobbles: without leaving the slop it is still on what it
        // pressed, even where that was reached from beside.
        let released = if finger.moved {
            self.display.hit(at)
        } else {
            Some(press.node)
        };
        handled |= self.release_click(pointer, press.node, press.link, released);
        if finger.active_due.is_some() {
            // Too quick to have been seen pressed: show it for a moment.
            self.press_look(press.node);
            self.touch.flash = (self.clock)().checked_add(ACTIVE_DELAY);
        } else {
            self.release_active();
        }
        if captured.is_none() && !finger.prevented && self.tree.nodes.contains_key(press.node) {
            self.tap_focus(pointer, press.node, finger.count);
        }
        handled
    }

    /// Focus and selection follow a tap, not the touch that may scroll.
    fn tap_focus(&mut self, pointer: &PointerEvent, target: NodeId, count: u32) {
        let path = self.tree.path_to(target);
        let focus = path.iter().rev().copied().find(|&n| self.focusable(n));
        if focus.is_some() || !self.focus_trapped() {
            self.set_focus(focus, false);
        }
        self.select_press(pointer, target, count);
        self.select_release(Some(pointer.id));
    }

    /// Drops whatever fingers hold: the system took them, or the window is
    /// no longer the user's.
    pub(crate) fn cancel_touch(&mut self) {
        self.touch.second = None;
        self.touch.fling = None;
        self.tree.release_pulls(Point::ZERO);
        if let Some(finger) = self.touch.first.take() {
            self.cancel_pointer(Some(finger.id));
            self.select_release(Some(finger.id));
            self.release_active();
        }
    }

    /// Ends a fling: something else is moving the content.
    pub(crate) fn stop_fling(&mut self) {
        self.touch.fling = None;
    }

    /// Long presses, the delayed pressed look and momentum, on the frame clock.
    pub(crate) fn touch_tick(&mut self, now: Instant) {
        if let Some(finger) = &mut self.touch.first {
            if finger.active_due.is_some_and(|due| now >= due) {
                finger.active_due = None;
                if let Some(press) = self.input.press.filter(|p| p.pointer == finger.id) {
                    self.press_look(press.node);
                }
            }
            if let Some(finger) = &mut self.touch.first
                && finger.long_press_due.is_some_and(|due| now >= due)
            {
                finger.long_press_due = None;
                if matches!(finger.gesture, Gesture::Pressing { .. } | Gesture::Owned) {
                    self.long_press();
                }
            }
        }
        if self.touch.flash.is_some_and(|due| now >= due) {
            self.touch.flash = None;
            if self.input.press.is_none() {
                self.release_active();
            }
        }
        self.fling_tick(now);
    }

    fn long_press(&mut self) {
        let Some(finger) = &self.touch.first else {
            return;
        };
        let (id, at, kind, target) = (finger.id, finger.start, finger.kind, finger.target);
        let Some(target) = target.filter(|&t| self.tree.nodes.contains_key(t)) else {
            return;
        };
        let pointer = PointerEvent::new(
            id,
            PointerEventKind::Down(PointerButton::Primary),
            kind,
            at,
            self.modifiers,
        );
        let mut event = touch_event(&pointer, at);
        event.button = Some(PointerButton::Primary);
        let done = self.dispatch(target, EventKind::LongPress, &mut event);
        let mut used = done.ran;
        let mut capture = done.capture;
        if !used {
            // What a right click opens.
            let mut event = touch_event(&pointer, at);
            event.button = Some(PointerButton::Secondary);
            let done = self.dispatch(target, EventKind::PointerDown, &mut event);
            used = event.stopped || event.prevented || done.capture.is_some();
            capture = done.capture;
            if used {
                let mut up = touch_event(&pointer, at);
                up.button = Some(PointerButton::Secondary);
                self.dispatch(target, EventKind::PointerUp, &mut up);
            }
        }
        let selects = !used && self.tree.selection_region(target).is_some();
        let tip = !used && !selects && self.has_tooltip(target);
        if !(used || selects || tip) {
            return;
        }
        self.cancel_pointer(Some(id));
        self.release_active();
        if let Some(node) = capture {
            self.input.capture = Some(Capture {
                pointer: id,
                node,
                button: PointerButton::Primary,
            });
        }
        if selects {
            // The word under the finger; dragging on extends it.
            self.select_press(&pointer, target, 2);
        } else if tip {
            self.tooltip_now(target);
        }
        if let Some(finger) = &mut self.touch.first {
            finger.gesture = Gesture::Held;
            finger.active_due = None;
        }
    }

    /// When the touch state next needs a frame.
    pub(crate) fn touch_motion(&self, now: Instant) -> crate::anim::Motion {
        use crate::anim::Motion;
        if self.touch.fling.is_some() {
            return Motion::Moving;
        }
        let finger = self.touch.first.as_ref();
        [
            finger.and_then(|f| f.long_press_due),
            finger.and_then(|f| f.active_due),
            self.touch.flash,
        ]
        .into_iter()
        .flatten()
        .fold(Motion::Still, |m, at| m.and(Motion::at(at, now)))
    }

    fn press_look(&mut self, target: NodeId) {
        let path = self.tree.path_to(target);
        for &node in &path {
            self.set_flag(node, |f| f.active = true);
        }
        self.input.active = path;
    }
}
