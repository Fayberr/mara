//! Values for the lines around a box.

use super::backgrounds::BgLayer;
use super::frame::Frame;
use super::types::Background;
use crate::cells::CellLines;
use crate::paint::Contour;
use crate::units::Length;
use mara_types::{Color, Corners, Insets, Rect};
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
/// [`outline_with`](crate::Styled::outline_with).
///
/// It follows the corners of the box and lies over what is in it. Later siblings and what
/// clips the box can cover it.
///
/// ```
/// use mara_ui::prelude::*;
/// let selected = row()
///     .size(64.0)
///     .radius(12.0)
///     .outline_with(Outline::new(2.0, Color::hex(0x2563eb)).offset(3.0));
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
    /// Whether the dashes run around as one line, and how far they have moved then. Two
    /// fields, because an `Option` would make every style property larger.
    pub(crate) runs: bool,
    pub(crate) moved: f32,
}

impl Outline {
    pub fn new(width: f32, paint: impl Into<Background>) -> Self {
        Self {
            width,
            paint: paint.into(),
            offset: 0.0,
            style: BorderStyle::Solid,
            runs: false,
            moved: 0.0,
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
    pub fn dash_offset(mut self, dashes: f32) -> Self {
        (self.runs, self.moved) = (true, dashes);
        self
    }

    pub(crate) fn dashes_moved(&self) -> Option<f32> {
        self.runs.then_some(self.moved)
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

/// A line in the middle of the gaps between children, for
/// [`gap_lines`](crate::Styled::gap_lines), [`row_lines`](crate::Styled::row_lines) and
/// [`column_lines`](crate::Styled::column_lines).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapLine {
    /// Logical pixels. 0 draws nothing.
    pub width: f32,
    pub color: Color,
    pub style: BorderStyle,
}

impl GapLine {
    pub fn new(width: f32, color: Color) -> Self {
        Self {
            width,
            color,
            style: BorderStyle::Solid,
        }
    }

    pub fn style(mut self, style: impl Into<BorderStyle>) -> Self {
        self.style = style.into();
        self
    }

    pub(crate) fn shown(self) -> Option<Self> {
        (self.width > 0.0 && self.color.a > 0.0).then_some(self)
    }
}

impl From<(f32, Color)> for GapLine {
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
    pub frame: Option<Frame>,
    pub cell_lines: Option<CellLines>,
    /// Between rows, and between columns.
    pub gap_lines: [Option<GapLine>; 2],
    /// In place of the circular radii.
    pub oval: Option<OvalCorners>,
    /// How the corners bend, unless all are round.
    pub bends: Option<[f32; 4]>,
    /// Several backgrounds, or one that does not simply fill the box.
    pub layers: Option<Arc<[BgLayer]>>,
    #[cfg(feature = "effects")]
    pub effects: Option<Box<crate::effect::Effects>>,
}

/// Corners that reach a different distance across than down, for
/// [`radius_xy`](crate::Styled::radius_xy): pixels or percent of the width and the height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OvalCorners {
    /// Top left, top right, bottom right, bottom left.
    pub(crate) across: [Length; 4],
    pub(crate) down: [Length; 4],
}

impl From<(f32, f32)> for OvalCorners {
    fn from((across, down): (f32, f32)) -> Self {
        Self::from((Length::Px(across), Length::Px(down)))
    }
}

impl From<(Length, Length)> for OvalCorners {
    fn from((across, down): (Length, Length)) -> Self {
        Self {
            across: [across; 4],
            down: [down; 4],
        }
    }
}

impl From<(Corners, Corners)> for OvalCorners {
    /// The radii across, then the radii down.
    fn from((across, down): (Corners, Corners)) -> Self {
        let list =
            |c: Corners| [c.top_left, c.top_right, c.bottom_right, c.bottom_left].map(Length::Px);
        Self {
            across: list(across),
            down: list(down),
        }
    }
}

impl OvalCorners {
    /// The outline of a box given in pixels `scale` times as fine as logical ones.
    pub(crate) fn contour(&self, rect: Rect, smoothing: f32, scale: f32) -> Contour {
        let resolved = |radii: [Length; 4], side: f32| {
            radii.map(|radius| match radius {
                Length::Px(v) => v * scale,
                Length::Pct(v) => v / 100.0 * side,
                Length::Auto | Length::Fr(_) => 0.0,
            })
        };
        Contour {
            rect,
            rx: resolved(self.across, rect.width),
            ry: resolved(self.down, rect.height),
            smoothing,
            bends: [1.0; 4],
            moved: Insets::ZERO,
        }
        .fitted()
    }
}

/// What a corner looks like within its radius, for
/// [`corner_shape`](crate::Styled::corner_shape).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CornerShape {
    #[default]
    Round,
    /// Between round and square.
    Squircle,
    /// Cut off straight.
    Cut,
    /// Round toward the inside.
    Scoop,
    /// A rectangle taken out.
    Notch,
    /// Any curve between them, as `superellipse()` in CSS: 1 is round, 2 a squircle, 0 a
    /// straight cut, -1 a scoop, and far below that a notch.
    Superellipse(f32),
}

impl CornerShape {
    pub(crate) fn bend(self) -> f32 {
        match self {
            Self::Round => 1.0,
            Self::Squircle => 2.0,
            Self::Cut => 0.0,
            Self::Scoop => -1.0,
            Self::Notch => f32::NEG_INFINITY,
            Self::Superellipse(bend) if bend.is_nan() => 1.0,
            Self::Superellipse(bend) => bend,
        }
    }
}

/// The shapes of all four corners: one for all, or top left, top right, bottom right, bottom
/// left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerShapes(pub(crate) [f32; 4]);

impl From<CornerShape> for CornerShapes {
    fn from(all: CornerShape) -> Self {
        Self([all.bend(); 4])
    }
}

impl From<[CornerShape; 4]> for CornerShapes {
    fn from(each: [CornerShape; 4]) -> Self {
        Self(each.map(CornerShape::bend))
    }
}

/// The radii of the two corners on one side, the upper one first. See
/// [`radius_start`](crate::Styled::radius_start).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SideRadius(pub f32, pub f32);

impl From<f32> for SideRadius {
    fn from(both: f32) -> Self {
        Self(both, both)
    }
}

impl From<(f32, f32)> for SideRadius {
    /// Top, then bottom.
    fn from((top, bottom): (f32, f32)) -> Self {
        Self(top, bottom)
    }
}
