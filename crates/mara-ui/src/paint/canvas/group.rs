//! Options of groups and pictures in a drawing.

use super::fill::Fill;
use crate::style::Filters;
use mara_scene::{BlendMode, Filter};
use mara_types::{Corners, Rect};

/// How [`Painter::group`](super::Painter::group) puts what is drawn in it on the picture.
///
/// The filters are applied first, then the mask, then the opacity, then the blend mode.
/// An opacity, a [`BlendMode`] or a [`Filter`] alone converts into it.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::DrawGroup;
///
/// let glow = canvas(|p, _| {
///     let group = DrawGroup::new().filter(Filter::Blur(6.0)).blend(BlendMode::Screen);
///     p.group(group, |p| p.circle(Point::new(40.0, 40.0), 20.0, Color::hex(0x38bdf8)));
///     p.group(0.5, |p| p.circle(Point::new(60.0, 40.0), 20.0, Color::WHITE));
/// });
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct DrawGroup {
    pub(super) opacity: f32,
    pub(super) blend: BlendMode,
    pub(super) isolated: bool,
    pub(super) filters: Filters,
    pub(super) mask: Option<(Rect, Fill)>,
}

impl Default for DrawGroup {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            blend: BlendMode::Normal,
            isolated: false,
            filters: Filters::default(),
            mask: None,
        }
    }
}

impl DrawGroup {
    pub fn new() -> Self {
        Self::default()
    }

    /// Of the group as a whole, so that what overlaps in it does not show through.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// How the group mixes with what is below it: earlier parts of the drawing, or of the
    /// group around this one, and what lies behind the canvas.
    ///
    /// The modes that cut ([`BlendMode::In`] to [`BlendMode::Keep`]) only see the group
    /// around this one, or the drawing, and leave what lies behind the canvas alone.
    pub fn blend(mut self, blend: BlendMode) -> Self {
        self.blend = blend;
        self
    }

    /// Lets what is drawn in the group mix only with each other, and not with what is below
    /// the group. Any opacity, blend mode, filter or mask of the group does so as well.
    pub fn isolate(mut self, isolate: bool) -> Self {
        self.isolated = isolate;
        self
    }

    /// Filters applied in order. Blur radii and shadow offsets are in units of the drawing
    /// and follow its turn and scale.
    pub fn filter(mut self, filters: impl Into<Filters>) -> Self {
        self.filters = filters.into();
        self
    }

    /// Keeps the group only as far as `fill`, fitted to `area`, is opaque. Nothing outside
    /// `area` is kept.
    pub fn mask(mut self, area: Rect, fill: impl Into<Fill>) -> Self {
        self.mask = Some((area, fill.into()));
        self
    }

    /// Whether it changes nothing.
    pub(super) fn is_plain(&self) -> bool {
        self.opacity >= 1.0
            && self.blend == BlendMode::Normal
            && !self.isolated
            && self.filters.0.is_empty()
            && self.mask.is_none()
    }
}

impl From<f32> for DrawGroup {
    fn from(opacity: f32) -> Self {
        Self::new().opacity(opacity)
    }
}

impl From<BlendMode> for DrawGroup {
    fn from(blend: BlendMode) -> Self {
        Self::new().blend(blend)
    }
}

impl From<Filter> for DrawGroup {
    fn from(filter: Filter) -> Self {
        Self::new().filter(filter)
    }
}

/// How [`Painter::image_with`](super::Painter::image_with) draws a picture.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::DrawImage;
///
/// # let sheet = Image::from_premul_bgra8(1, 1, [0xff00_0000].into()).unwrap();
/// let sprite = canvas(move |p, size| {
///     // The second 16 by 16 picture of a sheet, enlarged with hard pixels.
///     let look = DrawImage::new().part(Rect::new(16.0, 0.0, 16.0, 16.0)).sharp();
///     p.image_with(sheet.clone(), Rect::new(0.0, 0.0, size.width, size.height), look);
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawImage {
    pub(super) part: Option<Rect>,
    pub(super) sharp: bool,
    pub(super) opacity: f32,
    pub(super) radius: Corners,
}

impl Default for DrawImage {
    fn default() -> Self {
        Self {
            part: None,
            sharp: false,
            opacity: 1.0,
            radius: Corners::ZERO,
        }
    }
}

impl DrawImage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows only this part, in pixels of the picture. What of it lies outside the picture
    /// stays empty.
    pub fn part(mut self, part: Rect) -> Self {
        self.part = Some(part);
        self
    }

    /// Keeps the pixels of an enlarged picture hard instead of blending them.
    pub fn sharp(mut self) -> Self {
        self.sharp = true;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Round corners.
    pub fn radius(mut self, radius: impl Into<Corners>) -> Self {
        self.radius = radius.into();
        self
    }
}
