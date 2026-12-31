//! How the text cursor of a field looks and blinks.

use mara_types::Color;
use std::time::Duration;

/// The text cursor of a field, for [`TextInput::caret`](crate::TextInput::caret) and
/// [`TextArea::caret`](crate::TextArea::caret). Without changes it is the one every field
/// has: a thin line in the theme's accent color.
///
/// ```
/// use mara_types::Color;
/// use mara_widgets::{Caret, CaretShape};
/// let terminal = Caret::new()
///     .shape(CaretShape::Block)
///     .color(Color::hex(0x16a34a))
///     .blink(None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub(super) color: Option<Color>,
    pub(super) width: f32,
    pub(super) shape: CaretShape,
    pub(super) blink: Option<Duration>,
}

/// What a [`Caret`] looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CaretShape {
    /// An upright line before the next letter.
    #[default]
    Line,
    /// A box over the next letter, which shows through in a readable color.
    Block,
    /// A line under the next letter.
    Underline,
}

/// How long the caret stays on, and off.
const BLINK: Duration = Duration::from_millis(530);
/// Faster than this is no blinking but work for every frame.
const FASTEST: Duration = Duration::from_millis(50);
/// The thickest line. The field keeps room for it at the start of the text.
const WIDEST: f32 = 8.0;

impl Default for Caret {
    fn default() -> Self {
        Self::new()
    }
}

impl Caret {
    pub const fn new() -> Self {
        Self {
            color: None,
            width: 1.5,
            shape: CaretShape::Line,
            blink: Some(BLINK),
        }
    }

    /// Instead of the theme's accent color.
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// The thickness of a line or underline in logical pixels, up to 8. At least one
    /// physical pixel is drawn. A block is as wide as its letter.
    pub const fn width(mut self, width: f32) -> Self {
        self.width = if width.is_nan() {
            1.5
        } else {
            width.clamp(0.0, WIDEST)
        };
        self
    }

    pub const fn shape(mut self, shape: CaretShape) -> Self {
        self.shape = shape;
        self
    }

    /// How long it stays on, and off, in turn; `None` for a steady one, which never wakes
    /// the program. Blinking wakes it only at each change, and rests ten seconds after the
    /// last input.
    pub fn blink(mut self, interval: Option<Duration>) -> Self {
        self.blink = interval.map(|every| every.max(FASTEST));
        self
    }

    /// How far the clip of the text has to reach past it on both sides, so that the caret of
    /// an empty field can stand beside the placeholder instead of on its first letter.
    pub(super) fn room(self) -> f32 {
        match self.shape {
            CaretShape::Line => (self.width + 1.5).max(3.0),
            _ => 3.0,
        }
    }
}
