//! A slider over a range of numbers.

use crate::style::{focus_ring, token};
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal};
use mara_types::{Color, CursorIcon, Key, PointerButton, SharedStr};
use mara_ui::{
    Element, Event, FocusExt, Interactive, IntoElement, PointerType, Role, Shadow, StyleParts,
    Styled, TouchAction, column, pct,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const KNOB: f32 = 16.0;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(f32)>>>>;

#[derive(Clone, Copy)]
struct Range {
    min: f32,
    max: f32,
    step: f32,
}

impl Range {
    fn snap(self, value: f32) -> f32 {
        let (low, high) = (self.min.min(self.max), self.min.max(self.max));
        if !value.is_finite() {
            return low;
        }
        let stepped = if self.step > 0.0 {
            low + ((value - low) / self.step).round() * self.step
        } else {
            value
        };
        stepped.clamp(low, high)
    }

    fn fraction(self, value: f32) -> f32 {
        let span = self.max - self.min;
        if span.abs() > f32::EPSILON && value.is_finite() {
            ((value - self.min) / span).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn key_step(self) -> f32 {
        if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min).abs() / 100.0
        }
    }
}

/// A slider. Built by [`slider`].
pub struct Slider {
    root: Element,
    value: Signal<f32>,
    range: Range,
    changed: Changed,
}

impl std::fmt::Debug for Slider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slider").finish_non_exhaustive()
    }
}

/// A slider from 0 to 1 bound to `value`. Drag it, or focus it and use the
/// arrow keys, Page Up and Down, Home and End.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::slider;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let volume = cx.signal(40.0);
/// let control = slider(volume).range(0.0, 100.0).step(5.0);
/// # });
/// ```
pub fn slider(value: Signal<f32>) -> Slider {
    Slider {
        root: column().height(20.0).min_width(120.0),
        value,
        range: Range {
            min: 0.0,
            max: 1.0,
            step: 0.0,
        },
        changed: Rc::default(),
    }
}

impl Slider {
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.range.min = min;
        self.range.max = max;
        self
    }

    /// Values snap to `min` plus a multiple of this. 0 is continuous.
    pub fn step(mut self, step: f32) -> Self {
        self.range.step = step.max(0.0);
        self
    }

    /// Runs after the user changed the value.
    pub fn on_change<R>(self, mut run: impl FnMut(f32) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

impl Styled for Slider {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Slider {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for Slider {
    fn into_element(self) -> Element {
        let Slider {
            root,
            value,
            range,
            changed,
        } = self;
        let theme = use_theme();
        let apply = Rc::new(move |next: f32| {
            let next = range.snap(next);
            if next != value.get_untracked() {
                value.set(next);
                if let Some(run) = changed.borrow_mut().as_mut() {
                    run(next);
                }
            }
        });
        let at = move |e: &Event| {
            let travel = e.size().width - KNOB;
            if travel > 0.0 {
                let t = ((e.local_position().x - KNOB / 2.0) / travel).clamp(0.0, 1.0);
                Some(range.min + t * (range.max - range.min))
            } else {
                None
            }
        };
        let knob_focus = Scope::current()
            .expect("slider requires an active scope")
            .focus_handle();
        let dragging = Rc::new(Cell::new(false));

        let place = move || pct(range.fraction(value.get()) * 100.0);
        let knob = column()
            .absolute()
            .top(-6.0)
            .size(KNOB)
            .margin_left(-KNOB / 2.0)
            .rounded_full()
            .left_rx(place)
            .role(Role::Slider)
            .focusable(true)
            .focus_handle(knob_focus)
            .aria_value_rx(move || SharedStr::from(format!("{}", value.get())))
            .bg_rx(token(theme, |t| t.colors.knob))
            .border_width(1.0)
            .border_color_rx(token(theme, |t| t.colors.border_strong))
            .shadow(Shadow::new(0.0, 1.0, 3.0, Color::rgba8(0, 0, 0, 60)));
        let accent = move || {
            column()
                .absolute()
                .top(0.0)
                .height(4.0)
                .bg_rx(token(theme, |t| t.colors.accent))
        };
        // The knob's centre travels between the margins, so it never leaves
        // the slider, while the track runs the full width.
        let travel = column()
            .height(4.0)
            .margin_x(KNOB / 2.0)
            .child(accent().left(0.0).width_rx(place))
            .child(focus_ring(knob, theme));
        let track = column()
            .height(4.0)
            .margin_top(8.0)
            .rounded_full()
            .bg_rx(token(theme, |t| t.colors.border_strong))
            .child(
                accent()
                    .left(0.0)
                    .width(KNOB / 2.0 + 1.0)
                    .radius(mara_ui::Corners::new(2.0, 0.0, 0.0, 2.0)),
            )
            .child(travel);
        let (down, drag, up, key) = (
            apply.clone(),
            apply.clone(),
            dragging.clone(),
            apply.clone(),
        );
        let tapped = apply;
        let cancelled = dragging.clone();
        let pressed = dragging.clone();
        root.cursor(CursorIcon::Pointer)
            // Sideways drags slide; up and down still scrolls the page.
            .touch_action(TouchAction::PanY)
            .disabled_style(|s| s.opacity(0.45).cursor(CursorIcon::Default))
            .on_pointer_down(move |e| {
                if e.button() != Some(PointerButton::Primary) {
                    return;
                }
                pressed.set(true);
                e.capture_pointer();
                // A finger may be about to scroll: nothing moves until it
                // goes sideways or lifts.
                if e.pointer_type() != PointerType::Mouse {
                    return;
                }
                e.focus(knob_focus);
                if let Some(next) = at(e) {
                    down(next);
                }
            })
            .on_pointer_move(move |e| {
                if dragging.get()
                    && let Some(next) = at(e)
                {
                    drag(next);
                }
            })
            .on_pointer_up(move |e| {
                if e.button() != Some(PointerButton::Primary) {
                    return;
                }
                if e.pointer_type() != PointerType::Mouse && up.get() {
                    e.focus(knob_focus);
                    if let Some(next) = at(e) {
                        tapped(next);
                    }
                }
                up.set(false);
            })
            .on_pointer_cancel(move |_| cancelled.set(false))
            .on_key_down(move |e| {
                let Some(event) = e.key() else {
                    return;
                };
                if event.modifiers.control || event.modifiers.alt || event.modifiers.super_key {
                    return;
                }
                let now = value.get_untracked();
                let step = range.key_step();
                let direction = (range.max - range.min).signum();
                let next = match event.key {
                    Key::ArrowRight | Key::ArrowUp => now + step * direction,
                    Key::ArrowLeft | Key::ArrowDown => now - step * direction,
                    Key::PageUp => now + step * 10.0 * direction,
                    Key::PageDown => now - step * 10.0 * direction,
                    Key::Home => range.min,
                    Key::End => range.max,
                    _ => return,
                };
                e.prevent_default();
                e.stop_propagation();
                key(next);
            })
            .child(track)
    }
}
