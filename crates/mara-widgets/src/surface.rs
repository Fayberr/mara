//! What everything floating over the window shares: its look, how it appears
//! and leaves, and two invisible helpers for timing and geometry.

use crate::style::{motion, token};
use crate::theme::Theme;
use mara_reactive::{Reactive, Signal};
use mara_scene::Scene;
use mara_types::{Rect, Size};
use mara_ui::{Element, Interactive, Leaf, LeafCx, Prop, Shadow, Styled, leaf};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The soft drop shadow of floating surfaces.
pub(crate) fn floating(theme: &Theme) -> [Shadow; 2] {
    let shade = theme.colors.shadow;
    [
        Shadow::new(0.0, 12.0, 32.0, shade.with_alpha((shade.a * 2.0).min(0.6))),
        Shadow::new(0.0, 2.0, 6.0, shade),
    ]
}

/// Text and font of the theme. Overlays are outside the themed part of the
/// tree, so whatever floats has to set them itself.
pub(crate) fn themed_text(element: Element, theme: Signal<Theme>) -> Element {
    element
        .color_rx(token(theme, |t| t.colors.text))
        .font_family_rx(token(theme, |t| t.font.clone()))
        .font_size_rx(token(theme, |t| t.text.body))
}

/// A raised panel that fades in from slightly above and fades out.
pub(crate) fn surface(element: Element, theme: Signal<Theme>) -> Element {
    themed_text(element, theme)
        .border_width(1.0)
        .radius_rx(token(theme, |t| t.radius.lg))
        .bg_rx(token(theme, |t| t.colors.raised))
        .border_color_rx(token(theme, |t| t.colors.border))
        .shadow_rx(token(theme, floating))
        .transition(motion(theme, [Prop::Opacity, Prop::Transform]))
        .enter(|s| s.opacity(0.0).translate(0.0, -3.0))
        .exit(|s| s.opacity(0.0))
}

struct Probe(Rc<Cell<Option<Rect>>>);

impl Leaf for Probe {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, _out: &mut Scene) {
        let s = cx.scale;
        self.0.set(Some(Rect::new(
            rect.x / s,
            rect.y / s,
            rect.width / s,
            rect.height / s,
        )));
    }
}

/// An invisible child that records where its parent is in the window, for
/// pointer geometry that handlers cannot otherwise ask about.
pub(crate) fn probe(into: Rc<Cell<Option<Rect>>>) -> Element {
    leaf(Probe(into), || ())
        .absolute()
        .inset(0.0)
        .pointer_events(false)
}

struct Countdown {
    left: Duration,
    /// When it last painted, and whether it was running from then on.
    last: Option<(Instant, bool)>,
    paused: Box<dyn Fn() -> bool>,
    done: Option<Box<dyn FnOnce()>>,
}

impl Leaf for Countdown {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, _rect: Rect, _out: &mut Scene) {
        if let Some((then, true)) = self.last {
            self.left = self
                .left
                .saturating_sub(cx.now.saturating_duration_since(then));
        }
        let running = !(self.paused)();
        self.last = Some((cx.now, running));
        if self.left.is_zero() {
            if let Some(done) = self.done.take() {
                done();
            }
        } else if running {
            cx.wake_at(cx.now + self.left);
        }
    }
}

/// An invisible element that calls `done` once it has been on screen for
/// `time`, not counting the time `paused` is true. The app sleeps meanwhile.
pub(crate) fn countdown(
    time: Duration,
    paused: impl Reactive<bool> + Clone,
    done: impl FnOnce() + 'static,
) -> Element {
    let read = paused.clone();
    let view = Countdown {
        left: time,
        last: None,
        paused: Box::new(move || read.get()),
        done: Some(Box::new(done)),
    };
    // Painted again when pausing changes, so that the time run so far counts.
    leaf(view, move || {
        paused.get();
    })
    .absolute()
    .size(1.0)
    .pointer_events(false)
}
