//! What a [`Painter`](super::Painter) fills shapes, lines and letters with.

use crate::paint::brush::brush_for;
use crate::style::Background;
use mara_scene::{Brush, ExtendMode, Image, ImagePattern, Sampling};
use mara_types::{Affine, Color, Rect};
use std::sync::Arc;

/// What fills something drawn in a [`canvas`](crate::canvas): a color, a gradient, a picture
/// or a repeating [`Pattern`]. All of them convert into it, so it is rarely named.
#[derive(Clone, Debug, PartialEq)]
pub struct Fill(pub(super) Kind);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    /// Fits itself to the shape.
    Fitted(Background),
    Pattern(Pattern),
}

impl<T: Into<Background>> From<T> for Fill {
    fn from(background: T) -> Self {
        Self(Kind::Fitted(background.into()))
    }
}

impl From<Pattern> for Fill {
    fn from(pattern: Pattern) -> Self {
        Self(Kind::Pattern(pattern))
    }
}

impl Fill {
    /// The brush for a shape with these bounds, in drawing coordinates.
    #[inline]
    pub(super) fn brush(&self, bounds: Rect) -> Brush {
        match &self.0 {
            // Most marks have a plain color.
            Kind::Fitted(Background::Color(color)) => Brush::Solid(*color),
            Kind::Fitted(background) => brush_for(background, bounds, 1.0),
            Kind::Pattern(pattern) => pattern.brush(Affine::IDENTITY),
        }
    }
}

/// A picture repeated without end in both directions.
///
/// It is laid out from the origin of the drawing and not from the shape it fills, so shapes
/// next to each other continue it. One pixel of the picture is one logical pixel until
/// [`transform`](Self::transform) says otherwise, which turns, scales and moves the pattern
/// without the shape.
///
/// ```
/// use mara_ui::prelude::*;
/// use mara_ui::{Affine, Pattern};
///
/// # let tile = Image::from_premul_bgra8(1, 1, [0xff00_0000].into()).unwrap();
/// let hatched = canvas(move |p, size| {
///     let hatch = Pattern::new(tile.clone())
///         .transform(Affine::rotate(45_f32.to_radians()) * Affine::scale(0.5, 0.5));
///     p.circle(Point::new(size.width / 2.0, size.height / 2.0), 40.0, hatch);
/// });
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    image: Image,
    transform: Affine,
    sharp: bool,
}

impl Pattern {
    pub fn new(image: Image) -> Self {
        Self {
            image,
            transform: Affine::IDENTITY,
            sharp: false,
        }
    }

    /// From pixels of the picture to the drawing.
    pub fn transform(mut self, transform: Affine) -> Self {
        self.transform = transform;
        self
    }

    /// Keeps the pixels of an enlarged picture hard instead of blending them.
    pub fn sharp(mut self) -> Self {
        self.sharp = true;
        self
    }

    /// The brush for something whose coordinates `to` leads to from the drawing's.
    pub(super) fn brush(&self, to: Affine) -> Brush {
        if self.image.size.0 == 0 || self.image.size.1 == 0 {
            return Brush::Solid(Color::TRANSPARENT);
        }
        let mut pattern = ImagePattern::new(self.image.clone());
        pattern.transform = to * self.transform;
        pattern.extend_x = ExtendMode::Repeat;
        pattern.extend_y = ExtendMode::Repeat;
        pattern.quality = quality(self.sharp);
        Brush::Image(Arc::new(pattern))
    }
}

pub(super) fn quality(sharp: bool) -> Sampling {
    if sharp {
        Sampling::Nearest
    } else {
        Sampling::Linear
    }
}
