//! Two fingers: a pinch where something zooms, else scrolling together.

use super::{Gesture, SLOP, length, minus, touch_event};
use crate::events::EventKind;
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_types::{Point, PointerEvent, PointerId};

pub(super) struct Pinch {
    pub id: PointerId,
    pub at: Point,
    middle: Point,
    spread: f32,
    target: Option<NodeId>,
}

impl Pinch {
    pub(super) fn rescale(&mut self, factor: f32) {
        self.at = Point::new(self.at.x * factor, self.at.y * factor);
        self.middle = Point::new(self.middle.x * factor, self.middle.y * factor);
        self.spread *= factor;
    }
}

impl Ui {
    pub(super) fn second_down(&mut self, pointer: &PointerEvent) -> bool {
        if self.touch.second.is_some() {
            return false;
        }
        let Some(first) = &self.touch.first else {
            return false;
        };
        let (first_id, first_at, gesture) = (first.id, first.at, first.gesture);
        let at = pointer.position;
        let middle = Point::new((first_at.x + at.x) / 2.0, (first_at.y + at.y) / 2.0);
        let target = self.display.hit(middle);
        // A finger that drags something keeps doing so, unless the two are
        // meant for something that zooms.
        let zooms = target.is_some_and(|t| self.listens(t, EventKind::Pinch));
        let pinches = target.is_some_and(|t| {
            self.path_lets_scroll(t, true) || self.path_lets_scroll(t, false) || zooms
        });
        if matches!(gesture, Gesture::Owned | Gesture::Held) && !zooms || !pinches {
            return false;
        }
        self.cancel_pointer(Some(first_id));
        self.select_release(Some(first_id));
        self.release_active();
        if let Some(first) = &mut self.touch.first {
            first.gesture = Gesture::Pinching;
            first.long_press_due = None;
            first.active_due = None;
        }
        self.touch.second = Some(Pinch {
            id: pointer.id,
            at,
            middle,
            spread: length(minus(at, first_at)),
            target,
        });
        true
    }

    pub(super) fn pinch_move(&mut self, pointer: &PointerEvent) -> bool {
        let (Some(first), Some(pinch)) = (&mut self.touch.first, &mut self.touch.second) else {
            return false;
        };
        if pointer.id == first.id {
            first.at = pointer.position;
        } else if pointer.id == pinch.id {
            pinch.at = pointer.position;
        } else {
            return false;
        }
        let middle = Point::new(
            (first.at.x + pinch.at.x) / 2.0,
            (first.at.y + pinch.at.y) / 2.0,
        );
        let spread = length(minus(pinch.at, first.at));
        let delta = minus(middle, pinch.middle);
        // Fingers almost on top of each other say nothing about zoom.
        let scale = if pinch.spread > SLOP && spread > SLOP {
            spread / pinch.spread
        } else {
            1.0
        };
        pinch.middle = middle;
        pinch.spread = spread;
        let Some(target) = pinch.target.filter(|&t| self.tree.nodes.contains_key(t)) else {
            return false;
        };
        let mut event = touch_event(pointer, middle);
        event.scale = scale;
        event.delta = delta;
        if self.dispatch(target, EventKind::Pinch, &mut event).ran {
            return true;
        }
        // Nothing zooms here: two fingers scroll together.
        let horizontal = delta.x.abs() > delta.y.abs();
        if !self.path_lets_scroll(target, horizontal) {
            return false;
        }
        self.pan(pointer, target, delta)
    }

    /// One finger of a pinch lifts: the other goes on scrolling.
    pub(super) fn pinch_up(&mut self, pointer: &PointerEvent) -> bool {
        let Some(pinch) = self.touch.second.take() else {
            return false;
        };
        let Some(first) = &mut self.touch.first else {
            return false;
        };
        if pointer.id == first.id {
            first.id = pinch.id;
            first.at = pinch.at;
        }
        first.start = first.at;
        first.trail.clear();
        first.moved = false;
        first.gesture = Gesture::Caught;
        first.target = pinch.target;
        true
    }
}
