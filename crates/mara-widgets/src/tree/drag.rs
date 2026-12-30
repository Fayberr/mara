//! Dragging a node to another place: where it would go, scrolling at the
//! edges and opening a closed node that the pointer rests on.

use super::body::Body;
use super::data::DropPlace;
use crate::cursor::run;
use crate::surface::countdown;
use mara_reactive::{Scope, Signal, effect, signal, untrack};
use mara_scene::Scene;
use mara_types::{Point, PointerButton, Rect, Size};
use mara_ui::{Element, Event, Leaf, LeafCx, PointerType, Styled, column, dynamic, leaf};
use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far the pointer travels before a press becomes a drag.
const SLOP: f32 = 5.0;
/// How near the top or bottom edge the list starts to scroll.
const EDGE: f32 = 24.0;
/// Pixels a second at the very edge.
const SPEED: f32 = 600.0;
/// How long the pointer rests on a closed node before it opens.
const REST: Duration = Duration::from_millis(700);

pub(super) struct Drag<K> {
    /// Where the press was and on which node.
    pressed: RefCell<Option<(Point, K)>>,
    /// The node that is being dragged, once it is.
    pub dragged: Signal<Option<K>>,
    pub target: Signal<Option<(K, DropPlace)>>,
    at: Cell<Point>,
    /// Pixels a second the list scrolls while the pointer is at an edge.
    speed: Signal<f32>,
    /// Pixels to scroll now.
    step: Signal<f32>,
}

impl<K: Clone + 'static> Drag<K> {
    pub fn new(cx: Scope) -> Self {
        Self {
            pressed: RefCell::new(None),
            dragged: cx.signal(None),
            target: cx.signal(None),
            at: Cell::new(Point::ZERO),
            speed: cx.signal(0.0),
            step: cx.signal(0.0),
        }
    }
}

impl<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static> Body<T, K> {
    /// Remembers a press that may become a drag. A finger scrolls instead.
    pub(super) fn drag_press(&self, e: &Event, key: &K) {
        if self.on_move.borrow().is_some()
            && e.button() == Some(PointerButton::Primary)
            && e.pointer_type() != PointerType::Touch
        {
            *self.drag.pressed.borrow_mut() = Some((e.position(), key.clone()));
        }
    }

    pub(super) fn drag_move(&self, e: &mut Event) {
        let at = e.position();
        if untrack(|| self.drag.dragged.get()).is_none() {
            let pressed = self.drag.pressed.borrow().clone();
            let Some((from, key)) = pressed else {
                return;
            };
            if (at.x - from.x).hypot(at.y - from.y) < SLOP {
                return;
            }
            e.capture_pointer();
            self.drag.dragged.set(Some(key));
        }
        self.drag.at.set(at);
        self.aim();
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        // Faster the nearer the edge, or past it.
        let near = |distance: f32| ((EDGE - distance) / EDGE).clamp(0.0, 1.0) * SPEED;
        let speed = near(bounds.y + bounds.height - at.y) - near(at.y - bounds.y);
        if untrack(|| self.drag.speed.get()) != speed {
            self.drag.speed.set(speed);
        }
    }

    pub(super) fn dragging(&self) -> bool {
        untrack(|| self.drag.dragged.get()).is_some()
    }

    /// Where the dragged node would go with the pointer where it is.
    fn place(&self) -> Option<(K, DropPlace)> {
        let source = untrack(|| self.drag.dragged.get())?;
        let bounds = self.bounds.get()?;
        let at = self.drag.at.get();
        if at.x < bounds.x || at.x > bounds.x + bounds.width {
            return None;
        }
        let offset = untrack(|| self.pick.scroll.info()).offset.y;
        let inside = (at.y - bounds.y).clamp(0.0, bounds.height - 1.0);
        let rows = (inside + offset) / self.pick.height;
        let index = rows.max(0.0) as usize;
        let fits = |target: &K, place: DropPlace| {
            !self.data.within(target, &source)
                && self
                    .can_drop
                    .as_ref()
                    .is_none_or(|ask| ask(&source, target, place))
        };
        let row = self.data.shown.with_untracked(|r| r.get(index).copied());
        let Some(row) = row else {
            // Below the last row: after the last root.
            let last = self.data.children_now(None).pop()?;
            return fits(&last, DropPlace::After).then_some((last, DropPlace::After));
        };
        if row.waiting {
            return None;
        }
        let key = self.data.key(row.slot)?;
        let part = rows.fract();
        if (0.25..=0.75).contains(&part) && fits(&key, DropPlace::Into) {
            return Some((key, DropPlace::Into));
        }
        // A node that takes nothing in splits in halves.
        let below = if fits(&key, DropPlace::Into) {
            part > 0.75
        } else {
            part >= 0.5
        };
        if !below {
            return fits(&key, DropPlace::Before).then_some((key, DropPlace::Before));
        }
        // Below an open node is above its first child.
        let child = self.data.shown.with_untracked(|r| {
            r.get(index + 1)
                .filter(|next| row.open && !next.waiting)
                .copied()
        });
        if let Some(child) = child {
            let child = self.data.key(child.slot)?;
            return fits(&child, DropPlace::Before).then_some((child, DropPlace::Before));
        }
        fits(&key, DropPlace::After).then_some((key, DropPlace::After))
    }

    fn aim(&self) {
        self.data.sync();
        let place = self.place();
        if untrack(|| self.drag.target.with(|now| *now != place)) {
            self.drag.target.set(place);
        }
    }

    pub(super) fn drag_end(&self, dropped: bool) {
        self.drag.pressed.borrow_mut().take();
        let Some(source) = untrack(|| self.drag.dragged.get()) else {
            return;
        };
        let target = untrack(|| self.drag.target.get());
        self.drag.dragged.set(None);
        self.drag.target.set(None);
        self.drag.speed.set(0.0);
        if let Some((target, place)) = target.filter(|_| dropped) {
            run(&self.on_move, (source, target, place));
        }
    }
}

struct Autoscroll {
    speed: Signal<f32>,
    step: Signal<f32>,
    last: Option<Instant>,
}

impl Leaf for Autoscroll {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, _rect: Rect, _out: &mut Scene) {
        let speed = self.speed.try_with(|&s| s).unwrap_or(0.0);
        if speed == 0.0 {
            self.last = None;
            return;
        }
        if let Some(last) = self.last {
            let seconds = cx
                .now
                .saturating_duration_since(last)
                .as_secs_f32()
                .min(0.1);
            self.step.set(speed * seconds);
        }
        self.last = Some(cx.now);
        cx.animate();
    }
}

/// The invisible helpers of a drag: scrolling at the edges and opening what
/// the pointer rests on.
pub(super) fn helpers<T, K>(body: &Rc<Body<T, K>>) -> [Element; 2]
where
    T: Clone + PartialEq + 'static,
    K: Clone + Hash + Eq + 'static,
{
    let (speed, step) = (body.drag.speed, body.drag.step);
    let scrolling = body.clone();
    effect(move || {
        let by = step.get();
        if by != 0.0 {
            untrack(|| {
                // A jump: an eased scroll would start over at every frame.
                let offset = scrolling.pick.scroll.info().offset;
                scrolling
                    .pick
                    .scroll
                    .jump_to(Point::new(offset.x, offset.y + by));
                scrolling.aim();
                step.set(0.0);
            });
        }
    });
    let scroller = Autoscroll {
        speed,
        step,
        last: None,
    };
    let scroller = leaf(scroller, move || {
        speed.get();
    })
    .absolute()
    .top(0.0)
    .left(0.0)
    .size(1.0)
    .pointer_events(false);

    // The countdown only says that the pointer rested; opening happens here,
    // outside painting.
    let rested = signal(None::<K>);
    let data = body.data;
    effect(move || {
        if let Some(key) = rested.get() {
            untrack(|| {
                data.open(&key);
                rested.set(None);
            });
        }
    });
    let target = body.drag.target;
    let resting = body.clone();
    let spring = column()
        .absolute()
        .top(0.0)
        .left(0.0)
        .child(dynamic(move |_| {
            let closed = match target.get() {
                Some((key, DropPlace::Into)) if resting.data.closed_branch(&key) => Some(key),
                _ => None,
            };
            match closed {
                Some(key) => countdown(
                    REST,
                    || false,
                    move || {
                        rested.set(Some(key));
                    },
                ),
                None => column().absolute(),
            }
        }));
    [scroller, spring]
}
