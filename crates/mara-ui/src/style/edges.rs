//! Values for the lines around a box.

use super::backgrounds::BgLayer;
use super::types::Background;
use mara_types::Color;
use std::sync::Arc;

/// How a border or an outline is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BorderStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
    /// Two lines with a gap between them, each a third of the width. Thinner than three
    /// device pixels it is solid.
    Double,
    /// Carved into the surface, lit from the top left.
    Groove,
    /// Standing out of the surface: the opposite of `Groove`.
    Ridge,
    /// The whole box lies deeper than its surroundings.
    Inset,
    /// The whole box stands out of its surroundings.
    Outset,
}

impl From<mara_scene::BorderStyle> for BorderStyle {
    fn from(style: mara_scene::BorderStyle) -> Self {
        match style {
            mara_scene::BorderStyle::Solid => Self::Solid,
            mara_scene::BorderStyle::Dashed => Self::Dashed,
            mara_scene::BorderStyle::Dotted => Self::Dotted,
        }
    }
}

/// A line around the outside of a box that takes no room in the layout, for
/// [`outline`](crate::Styled::outline).
///
/// It follows the corners of the box and lies over what is in it. Later siblings and what
/// clips the box can cover it.
///
/// ```
/// use mara_ui::prelude::*;
/// let selected = row()
///     .size(64.0)
///     .radius(12.0)
///     .outline(Outline::new(2.0, Color::hex(0x2563eb)).offset(3.0));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    /// Logical pixels. 0 draws nothing.
    pub width: f32,
    /// Fitted to the box the line surrounds, itself included.
    pub paint: Background,
    /// The distance from the box in logical pixels. A negative one goes inside.
    pub offset: f32,
    pub style: BorderStyle,
    /// How far dashes or dots have moved clockwise, in logical pixels.
    pub dash_offset: Option<f32>,
}

impl Outline {
    pub fn new(width: f32, paint: impl Into<Background>) -> Self {
        Self {
            width,
            paint: paint.into(),
            offset: 0.0,
            style: BorderStyle::Solid,
            dash_offset: None,
        }
    }

    /// Keeps this distance from the box. A negative one goes inside.
    pub fn offset(mut self, distance: f32) -> Self {
        self.offset = distance;
        self
    }

    pub fn style(mut self, style: impl Into<BorderStyle>) -> Self {
        self.style = style.into();
        self
    }

    /// Moves dashes or dots clockwise, see
    /// [`border_dash_offset`](crate::Styled::border_dash_offset).
    pub fn dash_offset(mut self, distance: f32) -> Self {
        self.dash_offset = Some(distance);
        self
    }

    /// How far it reaches out of the box, in logical pixels.
    pub(crate) fn reach(&self) -> f32 {
        // A width is never drawn thinner than one device pixel.
        match self.width > 0.0 {
            true => (self.offset + self.width.max(1.0)).max(0.0),
            false => 0.0,
        }
    }
}

impl From<(f32, Color)> for Outline {
    fn from((width, color): (f32, Color)) -> Self {
        Self::new(width, color)
    }
}

/// What only few boxes have painted on or around them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Decor {
    pub outline: Option<Outline>,
    /// What the border is painted with instead of its colors.
    pub border_fill: Option<Background>,
    pub dash_offset: Option<f32>,
    /// Several backgrounds, or one that does not simply fill the box.
    pub layers: Option<Arc<[BgLayer]>>,
}
