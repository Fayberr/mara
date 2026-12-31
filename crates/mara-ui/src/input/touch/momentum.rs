//! Momentum after a finger lets go, and axis locking for touchpads.

use super::{Gesture, SLOP, length, lock, minus, rail};
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_types::{Point, PointerEvent, PointerEventKind, PointerId, PointerType};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use taffy::style::Overflow;

/// The release speed comes from the movement of the last of this much time.
pub(super) const VELOCITY_WINDOW: Duration = Duration::from_millis(100);
/// A finger that rested this long before lifting does not fling.
const RESTED: Duration = Duration::from_millis(60);
/// Speeds in logical pixels per second.
const MIN_FLING: f32 = 50.0;
const MAX_FLING: f32 = 8000.0;
const STOP_FLING: f32 = 20.0;
/// How quickly a fling slows: its speed falls to 1/e in this many seconds.
const FLING_TAU: f32 = 0.325;
/// A gap in touchpad scrolling that ends the gesture.
const PAD_GAP: Duration = Duration::from_millis(150);

pub(super) struct Fling {
    pub target: NodeId,
    pub started: Instant,
    /// Speed of the finger at release, per axis.
    pub velocity: Point,
    /// How far it has scrolled since.
    pub applied: Point,
}

/// Touchpad scrolling locks to an axis like a finger does.
#[derive(Default)]
pub(super) struct Pad {
    last: Option<Instant>,
    total: Point,
    /// `Some(true)` locked sideways, `Some(false)` up and down.
    axis: Option<bool>,
    decided: bool,
}

impl Ui {
    pub(super) fn fling_tick(&mut self, now: Instant) {
        let Some(fling) = &mut self.touch.fling else {
            return;
        };
        let t = now.saturating_duration_since(fling.started).as_secs_f32();
        let decay = (-t / FLING_TAU).exp();
        let travel = FLING_TAU * (1.0 - decay);
        let want = Point::new(fling.velocity.x * travel, fling.velocity.y * travel);
        let delta = minus(want, fling.applied);
        fling.applied = want;
        let (target, speed) = (fling.target, length(fling.velocity) * decay);
        let ended = fling.velocity;
        let pointer = PointerEvent::new(
            PointerId::MOUSE,
            PointerEventKind::Move,
            PointerType::Touch,
            self.display
                .items
                .iter()
                .find(|i| i.node == target)
                .and_then(|i| i.inverse.inverse()?.transform_point(i.shape.rect.center()))
                .unwrap_or_default(),
            self.modifiers,
        );
        let moved = delta == Point::ZERO || self.pan(&pointer, target, delta);
        let (x, y) = self.tree.held_past_end();
        if x || y {
            // The end was reached. The content goes on with what speed is left and comes back.
            let left = Point::new(-ended.x * decay, -ended.y * decay);
            self.touch.fling = None;
            self.tree.release_pulls(left);
        } else if !moved || speed < STOP_FLING {
            self.touch.fling = None;
            self.tree.let_go();
        }
    }

    /// Lets go of the content with the speed of the finger. In a container that
    /// snaps, momentum ends on an item.
    pub(super) fn start_fling(&mut self, target: NodeId, velocity: Point, now: Instant) {
        let mut velocity = velocity;
        // Content moves against the finger's direction in offsets.
        let travel = Point::new(-velocity.x * FLING_TAU, -velocity.y * FLING_TAU);
        if let Some(id) = self.flicked(target, travel)
            && let Some(place) = self.tree.flick_place(id, travel)
        {
            let from = self.tree.scroll_target(id);
            let way = Point::new(place.x - from.x, place.y - from.y);
            let speed = Point::new(-velocity.x, -velocity.y);
            // Momentum that ends a little sooner or later feels the same. For
            // more than that it glides, at first as fast as the finger. With less
            // motion it is there at once.
            if self.tree.reduced_motion
                || length(way) > 2.0 * length(travel)
                || length(way) < 0.5 * length(travel)
            {
                self.tree.glide_onto(id, place, speed);
                return;
            }
            velocity = Point::new(-way.x / FLING_TAU, -way.y / FLING_TAU);
        }
        self.touch.fling = Some(Fling {
            target,
            started: now,
            velocity,
            applied: Point::ZERO,
        });
    }

    /// The container a flick moves, if it snaps.
    fn flicked(&self, target: NodeId, travel: Point) -> Option<NodeId> {
        let mut next = Some(target);
        while let Some(id) = next {
            let node = self.tree.nodes.get(id)?;
            let overflow = node.computed.layout.overflow;
            let at = node.scroll;
            let to = node.clamp_scroll(Point::new(at.x + travel.x, at.y + travel.y));
            if (overflow.x == Overflow::Scroll && to.x != at.x)
                || (overflow.y == Overflow::Scroll && to.y != at.y)
            {
                return node.computed.paint.scroll().snap.is_some().then_some(id);
            }
            let along = |scrolls: Overflow, by: f32| scrolls == Overflow::Scroll && by != 0.0;
            if node.computed.paint.scroll().contain
                && (along(overflow.x, travel.x) || along(overflow.y, travel.y))
            {
                return None;
            }
            next = node.parent;
        }
        None
    }

    /// Whether a hand, or momentum, still moves scrolled content.
    pub(crate) fn scroll_held(&self) -> bool {
        self.dragging.is_some()
            || self.touch.fling.is_some()
            || self.selection.is_dragging()
            || (self.touch.first.as_ref())
                .is_some_and(|finger| matches!(finger.gesture, Gesture::Panning { .. }))
    }

    /// Locks touchpad scrolling to the axis it starts along, so that a
    /// vertical swipe does not drift sideways.
    pub(crate) fn rail_pad(&mut self, delta: Point) -> Point {
        let now = (self.clock)();
        let pad = &mut self.touch.pad;
        if pad
            .last
            .is_none_or(|at| now.saturating_duration_since(at) > PAD_GAP)
        {
            *pad = Pad::default();
        }
        pad.last = Some(now);
        pad.total = Point::new(pad.total.x + delta.x.abs(), pad.total.y + delta.y.abs());
        if !pad.decided && length(pad.total) > SLOP {
            pad.decided = true;
            pad.axis = rail(pad.total);
        }
        // A clear turn breaks the lock: the two axes are then both free.
        let turned = match pad.axis {
            Some(true) => delta.y.abs() > delta.x.abs() * 2.0 && delta.y.abs() > SLOP,
            Some(false) => delta.x.abs() > delta.y.abs() * 2.0 && delta.x.abs() > SLOP,
            None => false,
        };
        if turned {
            pad.axis = None;
        }
        if pad.decided {
            lock(delta, pad.axis)
        } else {
            lock(delta, rail(delta))
        }
    }
}

/// The finger's speed when it lifted, over the last tenth of a second.
pub(super) fn release_velocity(trail: &VecDeque<(Instant, Point)>, now: Instant) -> Option<Point> {
    let &(end_at, end) = trail.back()?;
    // Where the finger last went somewhere.
    let moved_at = trail
        .iter()
        .zip(trail.iter().skip(1))
        .rev()
        .find(|((_, a), (_, b))| a != b)
        .map(|(_, &(t, _))| t)?;
    if now.saturating_duration_since(moved_at) > RESTED {
        return None;
    }
    let &(from_at, from) = trail
        .iter()
        .find(|(t, _)| end_at.saturating_duration_since(*t) <= VELOCITY_WINDOW)?;
    let seconds = end_at.saturating_duration_since(from_at).as_secs_f32();
    if seconds <= 0.001 {
        return None;
    }
    let v = Point::new((end.x - from.x) / seconds, (end.y - from.y) / seconds);
    let speed = length(v);
    if !speed.is_finite() || speed < MIN_FLING {
        return None;
    }
    let cap = (MAX_FLING / speed).min(1.0);
    Some(Point::new(v.x * cap, v.y * cap))
}
