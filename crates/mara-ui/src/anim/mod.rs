//! Transitions, springs, keyframes, and motion on enter and exit.
//!
//! A transition never changes what a node is heading for. Each frame the node
//! shows its target style with the running values laid over it, and the usual
//! change detection decides whether that needs layout or only painting.

mod curve;
mod drive;
mod fields;
mod node;
mod track;
mod value;

pub use curve::{Ease, Spring};
pub(crate) use drive::Hub;
pub use drive::{Animatable, Animated, Keyframes, animated};
pub(crate) use node::{Motion, NodeAnim, Running, Start};

use std::time::Duration;

/// `ms(150)` is 150 milliseconds.
pub const fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

/// What a [`Transition`] animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Prop {
    /// Background color or gradient (with the same number of stops).
    Bg,
    /// Text color.
    Color,
    /// Border colors and widths.
    Border,
    /// Corner radius and smoothing.
    Radius,
    Shadow,
    Opacity,
    /// Translate, scale, rotate, 3D rotation, perspective and origin.
    Transform,
    Filter,
    /// Backdrop filters and backdrop blur.
    BackdropFilter,
    BackdropBlur,
    Glass,
    Mask,
    /// Clip shape (same kind, units, and point count interpolate; otherwise switches).
    Clip,
    Width,
    Height,
    /// Width, height, their minimums and maximums, and the flex basis.
    Size,
    Padding,
    Margin,
    Gap,
    Inset,
    Grow,
    /// Font size and letter spacing.
    Font,
    /// Glide to the new place when layout moves the element, for example when
    /// a list is reordered. Only the picture moves.
    Position,
    /// Everything above.
    All,
}

/// How long and along which curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Curve {
    Tween(Duration, Ease),
    Spring(Spring),
}

/// How a change plays out over time.
///
/// ```
/// use mara_ui::{Ease, Spring, Timing, ms};
/// let fade = Timing::from((ms(150), Ease::OUT)).delay(ms(40));
/// let bounce = Timing::from(Spring::new(300.0, 18.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub(crate) curve: Curve,
    pub(crate) delay: Duration,
}

impl Timing {
    /// What enter and exit styles use when no transition covers a property.
    pub(crate) const DEFAULT: Timing = Timing {
        curve: Curve::Tween(ms(150), Ease::OUT),
        delay: Duration::ZERO,
    };

    /// Wait before starting to move.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

impl From<(Duration, Ease)> for Timing {
    fn from((duration, ease): (Duration, Ease)) -> Self {
        Self {
            curve: Curve::Tween(duration, ease),
            delay: Duration::ZERO,
        }
    }
}

impl From<Duration> for Timing {
    /// The CSS `ease` curve over this long.
    fn from(duration: Duration) -> Self {
        (duration, Ease::DEFAULT).into()
    }
}

impl From<Spring> for Timing {
    fn from(spring: Spring) -> Self {
        Self {
            curve: Curve::Spring(spring),
            delay: Duration::ZERO,
        }
    }
}

/// Which properties of an element move smoothly, and how.
///
/// ```
/// use mara_ui::prelude::*;
///
/// let card = column()
///     .transition(Transition::new([Prop::Bg, Prop::Transform], ms(150), Ease::OUT))
///     .transition(Transition::spring([Prop::Position], Spring::new(400.0, 32.0)))
///     .hover(|s| s.scale(1.02).bg(Color::hex(0xf8fafc)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub(crate) mask: u64,
    pub(crate) timing: Timing,
}

impl Transition {
    /// Animate `props` over `duration` along `ease`.
    pub fn new(props: impl IntoIterator<Item = Prop>, duration: Duration, ease: Ease) -> Self {
        Self::timed(props, (duration, ease))
    }

    /// Animate `props` with a spring, which keeps its speed when the target changes.
    pub fn spring(props: impl IntoIterator<Item = Prop>, spring: Spring) -> Self {
        Self::timed(props, spring)
    }

    /// Animate `props` with any [`Timing`].
    pub fn timed(props: impl IntoIterator<Item = Prop>, timing: impl Into<Timing>) -> Self {
        Self {
            mask: props.into_iter().fold(0, |mask, p| mask | fields::mask(p)),
            timing: timing.into(),
        }
    }

    /// Wait before starting to move.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.timing.delay = delay;
        self
    }

    pub(crate) fn glides(&self) -> bool {
        self.mask & fields::POSITION != 0
    }
}
