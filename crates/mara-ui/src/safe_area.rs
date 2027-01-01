//! The parts of the window that something lies over: a notch or rounded corners of the screen,
//! and the keyboard on the screen.

use crate::port::Port;
use crate::tree::NodeId;
use crate::ui::Ui;
use crate::units::Edges;
use mara_types::{Insets, Rect, Size};

/// A keyboard covers the bottom of the window when it spans at least this much of its width.
/// A smaller one floats, and there is room beside it.
const DOCKED_WIDTH: f32 = 0.6;

/// Free space between a revealed field and the keyboard.
const MARGIN: f32 = 8.0;

/// What is covered, in logical pixels of the view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Covered {
    /// By the screen's hardware and by a keyboard along the bottom.
    pub insets: Insets,
    pub keyboard: Option<Rect>,
}

/// What the host said, in logical pixels of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Told {
    pub hardware: Insets,
    pub keyboard: Option<Rect>,
}

impl Told {
    fn covers(self, view: Size, zoom: f32) -> Covered {
        let part = |v: f32| {
            if v.is_finite() {
                v.max(0.0) / zoom
            } else {
                0.0
            }
        };
        let hardware = self.hardware;
        let mut insets = Insets::new(
            part(hardware.top),
            part(hardware.right),
            part(hardware.bottom),
            part(hardware.left),
        );
        let window = Rect::new(0.0, 0.0, view.width, view.height);
        let keyboard = self
            .keyboard
            .map(|k| Rect::new(k.x / zoom, k.y / zoom, k.width / zoom, k.height / zoom))
            .and_then(|k| k.intersect(window))
            .filter(|k| k.width > 0.0 && k.height > 0.0);
        if let Some(k) = keyboard
            && k.bottom() >= view.height - 1.0
            && k.width >= view.width * DOCKED_WIDTH
        {
            insets.bottom = insets.bottom.max(view.height - k.y);
        }
        Covered { insets, keyboard }
    }
}

impl Covered {
    /// How much of the bottom a keyboard takes.
    pub fn docked(&self) -> f32 {
        self.keyboard.map_or(0.0, |_| self.insets.bottom)
    }

    /// The part of `view` above the keyboard, or all of it when nothing would be left.
    pub fn leaves(&self, view: Rect) -> Rect {
        match self.keyboard {
            Some(k)
                if k.x < view.right()
                    && k.right() > view.x
                    && k.y > view.y
                    && k.y < view.bottom()
                    && k.bottom() >= view.bottom() - 1.0 =>
            {
                Rect::new(view.x, view.y, view.width, k.y - view.y)
            }
            _ => view,
        }
    }
}

impl Ui {
    /// Takes up what the host said, or a new size or zoom of the window.
    pub(crate) fn apply_covered(&mut self) {
        let covered = self.told.covers(self.viewport, self.zoom);
        let old = std::mem::replace(&mut self.tree.covered, covered);
        if covered == old {
            return;
        }
        self.port.covered.set(covered);
        if covered.keyboard != old.keyboard {
            self.reveal_field = covered.keyboard.is_some();
        }
    }

    /// Scrolls the field that has the keyboard out from under it. Needs current sizes.
    pub(crate) fn reveal_field(&mut self) -> bool {
        if !std::mem::take(&mut self.reveal_field) {
            return false;
        }
        let Some((id, caret)) = self.field_with_caret() else {
            return false;
        };
        let Some(field) = self.tree.window_rect(id) else {
            return false;
        };
        let left = self.viewport.height - self.tree.covered.docked();
        // Of a large field, the line that is being written.
        let part = if field.height <= left / 2.0 {
            field
        } else {
            caret
        };
        let part = Rect::new(part.x, part.y, part.width, part.height + MARGIN);
        self.reveal_part(id, part);
        true
    }

    fn reveal_part(&mut self, id: NodeId, part: Rect) {
        self.reveal_rect(id, part, None, true);
    }
}

/// The edges of the window that something lies over: the screen's own notch or round corners,
/// and a keyboard on the screen along the bottom. Reactive, and zero on all sides where nothing
/// does, which is the case on most computers. Use it as padding around what has to stay visible,
/// and let backgrounds reach the edge.
///
/// A field with the keyboard is scrolled into the part that is left by itself. With this padding
/// around its scroll container there is always room for that.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::safe_area;
/// let window = column()
///     .full()
///     .bg(Color::hex(0xf4f4f5))
///     .padding_rx(safe_area)
///     .child(column().grow(1.0).basis(0.0).overflow(Overflow::Scroll));
/// ```
pub fn safe_area() -> Edges {
    let insets = covered().insets;
    (insets.top, insets.right, insets.bottom, insets.left).into()
}

/// Where the keyboard on the screen lies over the window, in logical pixels from its top left.
/// Reactive. `None` while there is none. Most programs want [`safe_area`]; this is for those that
/// put something beside a small floating keyboard.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::keyboard_area;
/// let hint = show(|| keyboard_area().is_none(), |_| text("Press F1 for help"));
/// ```
pub fn keyboard_area() -> Option<Rect> {
    covered().keyboard
}

/// How much of the bottom of the window a keyboard takes. Reactive.
pub(crate) fn docked_keyboard() -> f32 {
    covered().docked()
}

fn covered() -> Covered {
    Port::current()
        .and_then(|port| port.covered.try_get())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Size = Size::new(400.0, 300.0);

    fn covers(keyboard: Rect) -> Covered {
        let told = Told {
            keyboard: Some(keyboard),
            hardware: Insets::new(20.0, 0.0, 10.0, 0.0),
        };
        told.covers(VIEW, 1.0)
    }

    #[test]
    fn a_keyboard_along_the_bottom_is_an_inset_and_a_floating_one_is_not() {
        let docked = covers(Rect::new(-100.0, 200.0, 900.0, 400.0));
        assert_eq!(docked.keyboard, Some(Rect::new(0.0, 200.0, 400.0, 100.0)));
        assert_eq!(docked.insets, Insets::new(20.0, 0.0, 100.0, 0.0));
        assert_eq!(docked.docked(), 100.0);
        let floating = covers(Rect::new(100.0, 100.0, 150.0, 90.0));
        assert_eq!(floating.insets.bottom, 10.0);
        let small = covers(Rect::new(300.0, 200.0, 100.0, 100.0));
        assert_eq!(small.insets.bottom, 10.0, "there is room beside it");
        let elsewhere = covers(Rect::new(0.0, 900.0, 400.0, 100.0));
        assert_eq!(elsewhere.keyboard, None);
    }

    #[test]
    fn what_is_left_of_a_view_lies_above_the_keyboard() {
        let docked = covers(Rect::new(0.0, 200.0, 400.0, 100.0));
        let view = Rect::new(10.0, 50.0, 100.0, 250.0);
        assert_eq!(docked.leaves(view), Rect::new(10.0, 50.0, 100.0, 150.0));
        let above = Rect::new(10.0, 50.0, 100.0, 100.0);
        assert_eq!(docked.leaves(above), above);
        let below = Rect::new(10.0, 210.0, 100.0, 90.0);
        assert_eq!(docked.leaves(below), below, "nothing would be left");
    }

    #[test]
    fn zoom_and_nonsense() {
        let told = Told {
            hardware: Insets::new(f32::NAN, -5.0, 30.0, 0.0),
            keyboard: Some(Rect::new(0.0, 200.0, 400.0, 100.0)),
        };
        let covered = told.covers(Size::new(200.0, 150.0), 2.0);
        assert_eq!(covered.insets, Insets::new(0.0, 0.0, 50.0, 0.0));
    }
}
