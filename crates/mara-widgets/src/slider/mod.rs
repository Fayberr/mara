//! A slider over a range of numbers.

mod parts;
mod state;

pub use state::{SliderMark, SliderState};

use crate::part::part;
use crate::style::{focus_ring, token};
use crate::theme::{Theme, use_theme};
use crate::watch::Watch;
use mara_reactive::{Scope, Signal, signal};
use mara_types::{Color, CursorIcon, Key, PointerButton, SharedStr};
use mara_ui::{
    Element, Event, FocusExt, Interactive, IntoElement, PointerType, Role, Shadow, StyleParts,
    Styled, TouchAction, column, pct,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const KNOB: f32 = 16.0;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(f32)>>>>;

#[derive(Clone, Copy, Debug)]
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
    looks: parts::Looks,
    marks: Vec<f32>,
    thumb: f32,
    vertical: bool,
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
        looks: parts::Looks::default(),
        marks: Vec::new(),
        thumb: KNOB,
        vertical: false,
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

    /// Stands the slider upright, with the smallest value at the bottom. It is
    /// then 20 wide and at least 120 high, so set sizes after this call.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self.root = self
            .root
            .width(20.0)
            .height(mara_ui::auto())
            .min_width(0.0)
            .min_height(120.0);
        self
    }

    /// Values marked along the track. Marks outside the range are left out.
    pub fn marks(mut self, values: impl IntoIterator<Item = f32>) -> Self {
        self.marks = values.into_iter().collect();
        self
    }

    /// Shows the value beside the thumb while it is dragged, hovered or has
    /// the keyboard.
    pub fn bubble(mut self) -> Self {
        self.looks.themed_bubble = true;
        self
    }

    /// The thumb's size along the track, 16 by default. The thumb's middle
    /// travels between the margins this leaves. A size that is not a number
    /// of zero or more is ignored.
    pub fn thumb_size(mut self, size: f32) -> Self {
        if size >= 0.0 && size.is_finite() {
            self.thumb = size;
        }
        self
    }

    /// Replaces the track, which spans the slider. Give it a thickness.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Color, Styled, column};
    /// use mara_widgets::slider;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let volume = cx.signal(0.5);
    /// let control = slider(volume)
    ///     .track_view(|_| column().height(2.0).bg(Color::hex(0x888888)))
    ///     .fill_view(|_| column().height(2.0).bg(Color::hex(0xff8800)))
    ///     .thumb_view(|state| {
    ///         let size = move || if state.dragging() { 14.0 } else { 10.0 };
    ///         column()
    ///             .width_rx(size)
    ///             .height_rx(size)
    ///             .rounded_full()
    ///             .bg(Color::hex(0xff8800))
    ///     });
    /// # });
    /// ```
    pub fn track_view<E: IntoElement>(mut self, view: impl Fn(SliderState) -> E + 'static) -> Self {
        self.looks.track = Some(part(view));
        self
    }

    /// Replaces the filled part, from the smallest value to the thumb. The
    /// slider sets its length; give it a thickness.
    pub fn fill_view<E: IntoElement>(mut self, view: impl Fn(SliderState) -> E + 'static) -> Self {
        self.looks.fill = Some(part(view));
        self
    }

    /// Replaces the thumb, which is placed by its middle. The slider gives it
    /// its role, focus and value.
    pub fn thumb_view<E: IntoElement>(mut self, view: impl Fn(SliderState) -> E + 'static) -> Self {
        self.looks.thumb = Some(part(view));
        self
    }

    /// Replaces a mark, which is placed by its middle.
    pub fn mark_view<E: IntoElement>(mut self, view: impl Fn(SliderMark) -> E + 'static) -> Self {
        self.looks.mark = Some(part(view));
        self
    }

    /// Replaces the value bubble, which sits above the thumb (to its right on
    /// a vertical slider). It is always there; let its state say when it shows.
    pub fn bubble_view<E: IntoElement>(
        mut self,
        view: impl Fn(SliderState) -> E + 'static,
    ) -> Self {
        self.looks.bubble = Some(part(view));
        self
    }
}

/// The themed knob, without a place.
fn knob_look(theme: Signal<Theme>) -> Element {
    column()
        .size(KNOB)
        .rounded_full()
        .bg_rx(token(theme, |t| t.colors.knob))
        .border_width(1.0)
        .border_color_rx(token(theme, |t| t.colors.border_strong))
        .shadow(Shadow::new(0.0, 1.0, 3.0, Color::rgba8(0, 0, 0, 60)))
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
            looks,
            marks,
            thumb,
            vertical,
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
            let (length, along) = if vertical {
                (e.size().height, e.size().height - e.local_position().y)
            } else {
                (e.size().width, e.local_position().x)
            };
            let travel = length - thumb;
            if travel > 0.0 {
                let t = ((along - thumb / 2.0) / travel).clamp(0.0, 1.0);
                Some(range.min + t * (range.max - range.min))
            } else {
                None
            }
        };
        let knob_focus = Scope::current()
            .expect("slider requires an active scope")
            .focus_handle();
        let layered = vertical || !marks.is_empty() || looks.any();
        let watch = layered.then(Watch::new);
        let dragging = Dragging {
            now: Rc::default(),
            seen: layered.then(|| signal(false)),
        };

        // Role, value and focus, for whichever element is the thumb.
        let take = move |knob: Element| {
            knob.role(Role::Slider)
                .focusable(true)
                .focus_handle(knob_focus)
                .aria_value_rx(move || SharedStr::from(format!("{}", value.get())))
        };
        let (root, track) = match watch {
            Some(watch) => {
                let state = SliderState::new(value, range, dragging.seen, watch, vertical);
                let knob = match &looks.thumb {
                    Some(view) => view(state),
                    None => focus_ring(knob_look(theme), theme),
                };
                let layers = parts::Layers {
                    theme,
                    state,
                    looks: &looks,
                    marks: &marks,
                    thumb,
                };
                let content = layers.build(watch.keyboard(take(knob)));
                (watch.pointer(root).children(content), None)
            }
            None => {
                let place = move || pct(range.fraction(value.get()) * 100.0);
                let knob = take(
                    knob_look(theme)
                        .absolute()
                        .top(-6.0)
                        .margin_left(-KNOB / 2.0)
                        .left_rx(place),
                );
                (root, Some(themed_track(theme, knob, place)))
            }
        };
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
            // Drags along the track slide; across it they still scroll the page.
            .touch_action(if vertical {
                TouchAction::PanX
            } else {
                TouchAction::PanY
            })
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
                if dragging.now.get()
                    && let Some(next) = at(e)
                {
                    drag(next);
                }
            })
            .on_pointer_up(move |e| {
                if e.button() != Some(PointerButton::Primary) {
                    return;
                }
                if e.pointer_type() != PointerType::Mouse && up.now.get() {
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
            .children(track)
    }
}

/// Whether the pointer is sliding, also for the parts that ask.
#[derive(Clone)]
struct Dragging {
    now: Rc<Cell<bool>>,
    seen: Option<Signal<bool>>,
}

impl Dragging {
    fn set(&self, on: bool) {
        self.now.set(on);
        if let Some(seen) = self.seen {
            seen.set(on);
        }
    }
}

/// The themed horizontal track with its knob.
fn themed_track(
    theme: Signal<Theme>,
    knob: Element,
    place: impl Fn() -> mara_ui::Length + Copy + 'static,
) -> Element {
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
    column()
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
        .child(travel)
}
