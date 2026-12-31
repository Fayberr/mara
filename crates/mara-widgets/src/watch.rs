//! What the state of a replaced part reads: pointer, keyboard focus and
//! whether the control is disabled. A control makes one only when a part was
//! replaced, so the themed look pays nothing for it.

use mara_reactive::{Signal, signal};
use mara_scene::Scene;
use mara_types::{Rect, Size};
use mara_ui::{Element, Interactive, Leaf, LeafCx, Styled, leaf};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Watch {
    hovered: Signal<bool>,
    pressed: Signal<bool>,
    focused: Signal<bool>,
    /// Set by the pointer, so that a click leaves no ring behind.
    pointed: Signal<bool>,
    disabled: Signal<bool>,
}

impl Watch {
    pub fn new() -> Watch {
        Watch {
            hovered: signal(false),
            pressed: signal(false),
            focused: signal(false),
            pointed: signal(false),
            disabled: signal(false),
        }
    }

    pub fn hovered(self) -> bool {
        self.hovered.get()
    }

    pub fn pressed(self) -> bool {
        self.pressed.get()
    }

    /// Whether it has the keyboard and should show it.
    pub fn focused(self) -> bool {
        self.focused.get() && !self.pointed.get()
    }

    pub fn disabled(self) -> bool {
        self.disabled.get()
    }

    /// Follows the pointer over `element`.
    pub fn pointer<T: Interactive>(self, element: T) -> T {
        element
            .on_pointer_enter(move |_| self.hovered.set(true))
            .on_pointer_leave(move |_| {
                self.hovered.set(false);
                self.pressed.set(false);
            })
            .on_pointer_down(move |_| {
                self.pressed.set(true);
                self.pointed.set(true);
            })
            .on_pointer_up(move |_| self.pressed.set(false))
            .on_pointer_cancel(move |_| self.pressed.set(false))
    }

    /// Follows the focus of `element`, the part that takes it.
    pub fn keyboard<T: Interactive>(self, element: T) -> T {
        element
            .on_focus(move || self.focused.set(true))
            .on_blur(move || {
                self.focused.set(false);
                self.pointed.set(false);
            })
            .on_key_down(move |_| self.pointed.set(false))
    }

    /// An invisible child for a container of the control's, which tells
    /// whether it or anything around it is disabled.
    pub fn probe(self) -> Element {
        leaf(Disabled(self.disabled), || ())
            .absolute()
            .inset(0.0)
            .pointer_events(false)
    }
}

struct Disabled(Signal<bool>);

impl Leaf for Disabled {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, _rect: Rect, _out: &mut Scene) {
        let disabled = cx.disabled;
        if self.0.try_with(|&seen| seen != disabled) == Some(true) {
            self.0.set(disabled);
        }
    }
}

/// An invisible child that keeps `into` at where its parent's content is and
/// how large it is, for a moving indicator.
pub(crate) fn measure(into: Signal<Rect>) -> Element {
    leaf(Measure(into), || ())
        .absolute()
        .inset(0.0)
        .pointer_events(false)
}

struct Measure(Signal<Rect>);

impl Leaf for Measure {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, _out: &mut Scene) {
        let s = cx.scale;
        let at = Rect::new(rect.x / s, rect.y / s, rect.width / s, rect.height / s);
        if self.0.try_with(|&seen| seen != at) == Some(true) {
            self.0.set(at);
        }
    }
}
