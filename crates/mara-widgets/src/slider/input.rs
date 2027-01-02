//! Shared input and accessibility for single and paired handles.

use super::{Changed, Range, Thumb};
use mara_reactive::{Scope, Signal};
use mara_types::{CursorIcon, Key, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, Element, Event, FocusExt, FocusHandle, Interactive, PointerType, Role, Styled,
    TouchAction,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Input {
    range: Range,
    values: [Signal<f32>; 2],
    paired: bool,
    gap: f32,
    changed: Rc<RefCell<Option<Changed>>>,
    focus: [FocusHandle; 2],
    dragging: [Option<Signal<bool>>; 2],
}

impl Input {
    pub fn new(
        range: Range,
        from: Signal<f32>,
        to: Option<Signal<f32>>,
        gap: f32,
        changed: Option<Changed>,
        dragging: [Option<Signal<bool>>; 2],
    ) -> Self {
        let scope = Scope::current().expect("slider requires an active scope");
        let first = scope.focus_handle();
        Self {
            range,
            values: [from, to.unwrap_or(from)],
            paired: to.is_some(),
            gap: gap.min((range.max - range.min).abs()),
            changed: Rc::new(RefCell::new(changed)),
            focus: [first, to.map_or(first, |_| scope.focus_handle())],
            dragging,
        }
    }

    fn limits(&self, index: usize, read: impl Fn(Signal<f32>) -> f32) -> (f32, f32) {
        let Range { min, max, step } = self.range;
        let (low, high) = (min.min(max), min.max(max));
        if !self.paired {
            return (low, high);
        }
        let other = read(self.values[1 - index]);
        let other = if other.is_finite() {
            other.clamp(low, high)
        } else {
            low
        };
        // Round towards the allowed side so clamping keeps the handle on a step.
        let limit = if index == 0 {
            other - self.gap
        } else {
            other + self.gap
        };
        let limit = if step > 0.0 && limit > low && limit < high {
            let at = ((limit - low) / step).round();
            let nearest = low + at * step;
            if index == 0 && nearest > limit {
                low + (at - 1.0) * step
            } else if index == 1 && nearest < limit {
                low + (at + 1.0) * step
            } else {
                nearest
            }
        } else {
            limit
        }
        .clamp(low, high);
        if index == 0 {
            (low, limit)
        } else {
            (limit, high)
        }
    }

    /// The value a handle takes when asked for `next`.
    fn allowed(&self, index: usize, next: f32) -> f32 {
        let (low, high) = self.limits(index, |v| v.get_untracked());
        let next = if self.paired && next >= self.range.max {
            self.range.max
        } else {
            self.range.snap(next)
        };
        next.clamp(low, high)
    }

    fn apply(&self, index: usize, next: f32) {
        let next = self.allowed(index, next);
        let value = self.values[index];
        if next != value.get_untracked()
            && value.set(next)
            && let Some(run) = self.changed.borrow_mut().as_mut()
        {
            run(
                self.values[0].get_untracked(),
                self.values[1].get_untracked(),
            );
        }
    }

    pub fn knob(&self, index: usize, vertical: bool, element: Element) -> Element {
        let value = self.values[index];
        let details = self.clone();
        let keys = self.clone();
        let mut knob = element
            .role(Role::Slider)
            .focusable(true)
            .focus_handle(self.focus[index])
            .aria_value_rx(move || SharedStr::from(format!("{}", value.get())))
            .aria_detail_rx(move || {
                let (low, high) = details.limits(index, |v| v.get());
                let mut detail = AccessDetail::default();
                detail.min = Some(f64::from(low));
                detail.max = Some(f64::from(high));
                detail.now = Some(f64::from(value.get()));
                Arc::new(detail)
            })
            .on_key_down(move |e| keys.key(index, vertical, e));
        if self.paired {
            knob = knob.aria_label(if index == 0 {
                "Lower value"
            } else {
                "Upper value"
            });
        }
        knob
    }

    fn key(&self, index: usize, vertical: bool, e: &mut Event) {
        let Some(event) = e.key() else {
            return;
        };
        if event.modifiers.control || event.modifiers.alt || event.modifiers.super_key {
            return;
        }
        let now = self.values[index].get_untracked();
        let step = self.range.key_step() * (self.range.max - self.range.min).signum();
        let next = match crate::style::reading_key(&event.key, e.is_rtl() && !vertical) {
            Key::ArrowRight | Key::ArrowUp => now + step,
            Key::ArrowLeft | Key::ArrowDown => now - step,
            Key::PageUp => now + step * 10.0,
            Key::PageDown => now - step * 10.0,
            Key::Home => self.range.min,
            Key::End => self.range.max,
            _ => return,
        };
        e.prevent_default();
        e.stop_propagation();
        self.apply(index, next);
    }

    fn pick(&self, position: f32, radius: f32) -> Drag {
        if !self.paired {
            return Drag::Handle(0);
        }
        let [from, to] = self.values.map(|v| self.range.fraction(v.get_untracked()));
        if from == to {
            if (position - from).abs() <= radius {
                return Drag::Overlap(position);
            }
            return Drag::Handle(usize::from(position > from));
        }
        Drag::Handle(usize::from(
            (position - to).abs() <= (position - from).abs(),
        ))
    }

    fn slide(&self, drag: &Cell<Option<Drag>>, position: f32, e: &mut Event) {
        let Range { min, max, .. } = self.range;
        let next = min + position.clamp(0.0, 1.0) * (max - min);
        let index = match drag.get() {
            Some(Drag::Handle(index)) => index,
            Some(Drag::Overlap(start)) => {
                let index = usize::from(position > start);
                // Wait for a handle that can go there. A twitch against the end
                // of the track must not hold on to the one that is stuck.
                if self.allowed(index, next) == self.values[index].get_untracked() {
                    return;
                }
                index
            }
            None => return,
        };
        drag.set(Some(Drag::Handle(index)));
        if let Some(seen) = self.dragging[index] {
            seen.set(true);
        }
        e.focus(self.focus[index]);
        self.apply(index, next);
    }

    fn finish(&self, drag: &Cell<Option<Drag>>) {
        drag.set(None);
        for seen in self.dragging.into_iter().flatten() {
            seen.set(false);
        }
    }

    pub fn pointer(&self, root: Element, vertical: bool, thumb: Thumb) -> Element {
        let at = move |e: &Event| {
            let (length, along) = if vertical {
                (e.size().height, e.size().height - e.local_position().y)
            } else if e.is_rtl() {
                (e.size().width, e.size().width - e.local_position().x)
            } else {
                (e.size().width, e.local_position().x)
            };
            let thumb = mara_reactive::untrack(|| thumb.size());
            let travel = length - thumb;
            if travel <= 0.0 {
                return None;
            }
            Some(((along - thumb / 2.0) / travel, thumb / (2.0 * travel)))
        };
        let drag = Rc::new(Cell::new(None));
        let (down, moving, up, cancel) = (self.clone(), self.clone(), self.clone(), self.clone());
        let (pressed, moved, released) = (drag.clone(), drag.clone(), drag.clone());
        root.cursor(CursorIcon::Pointer)
            // Drags along the track slide; across it they can scroll the page.
            .touch_action(if vertical {
                TouchAction::PanX
            } else {
                TouchAction::PanY
            })
            .disabled_style(|s| s.opacity(0.45).cursor(CursorIcon::Default))
            .on_pointer_down(move |e| {
                if e.button() != Some(PointerButton::Primary) || pressed.get().is_some() {
                    return;
                }
                let Some((position, radius)) = at(e) else {
                    if !down.paired && e.pointer_type() == PointerType::Mouse {
                        e.focus(down.focus[0]);
                    }
                    return;
                };
                pressed.set(Some(down.pick(position, radius)));
                e.capture_pointer();
                // A finger may be about to scroll. Wait for a drag or tap.
                if e.pointer_type() == PointerType::Mouse {
                    down.slide(&pressed, position, e);
                } else if !down.paired
                    && let Some(seen) = down.dragging[0]
                {
                    seen.set(true);
                }
            })
            .on_pointer_move(move |e| {
                if moved.get().is_some()
                    && let Some((position, _)) = at(e)
                {
                    moving.slide(&moved, position, e);
                }
            })
            .on_pointer_up(move |e| {
                if e.button() != Some(PointerButton::Primary) {
                    return;
                }
                if e.pointer_type() != PointerType::Mouse
                    && let Some((position, _)) = at(e)
                {
                    up.slide(&released, position, e);
                }
                if let Some(Drag::Overlap(_)) = released.get() {
                    // A click on both handles: the keyboard gets one with room.
                    let at_end = up.values[1].get_untracked() >= up.range.max;
                    e.focus(up.focus[usize::from(!at_end)]);
                }
                up.finish(&released);
            })
            .on_pointer_cancel(move |_| cancel.finish(&drag))
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Handle(usize),
    Overlap(f32),
}
