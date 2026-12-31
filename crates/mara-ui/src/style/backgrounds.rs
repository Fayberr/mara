//! Several backgrounds on one box, each with its own size, place and repetition.

use super::types::Background;
use crate::sizing::Sizing;
use crate::units::{Length, auto, pct};
use mara_scene::BlendMode;
use std::sync::Arc;

/// How a background goes on beside its first tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Repeat {
    /// One tile and nothing beside it.
    #[default]
    Once,
    /// Again and again, cut off at the edges.
    Tile,
    /// Only whole tiles, with the room that is left spread between them.
    Space,
    /// Only whole tiles, made larger or smaller until they fit.
    Round,
}

/// The part of a box a background fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BoxArea {
    /// All of it, also behind the border.
    #[default]
    Border,
    /// Inside the border.
    Padding,
    /// Inside the padding.
    Content,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TileSize {
    Cover,
    Contain,
    /// `auto()` keeps the proportions of a picture.
    Fixed(Sizing, Sizing),
}

/// One of several backgrounds of a box, for [`bg`](crate::Styled::bg), or one of several
/// masks, for [`mask`](crate::Styled::mask).
///
/// Alone it fills the box as a plain background does. A size makes a tile of it, which
/// lies in the middle until it is placed, and can be repeated:
///
/// ```
/// use mara_ui::prelude::*;
/// let dots = radial_gradient([
///     (px(1.5), Color::hex(0x94a3b8)),
///     (px(2.0), Color::hex(0x94a3b8).with_alpha(0.0)),
/// ]);
/// let paper = column().size(200.0).bg([
///     // The first one is on top.
///     BgLayer::new(dots).size(16.0, 16.0).place(0.0, 0.0).repeat(Repeat::Tile),
///     BgLayer::new(Color::hex(0xf8fafc)),
/// ]);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct BgLayer {
    pub(crate) paint: Background,
    pub(crate) size: TileSize,
    pub(crate) place: (Sizing, Sizing),
    pub(crate) repeat: (Repeat, Repeat),
    pub(crate) area: BoxArea,
    pub(crate) sharp: bool,
    pub(crate) by_brightness: bool,
    pub(crate) blend: BlendMode,
}

impl BgLayer {
    /// A color, gradient or picture over the whole box.
    pub fn new(paint: impl Into<Background>) -> Self {
        Self {
            paint: paint.into(),
            size: TileSize::Cover,
            place: (pct(50.0).into(), pct(50.0).into()),
            repeat: (Repeat::Once, Repeat::Once),
            area: BoxArea::Border,
            sharp: false,
            by_brightness: false,
            blend: BlendMode::Normal,
        }
    }

    /// Width and height of a tile: logical pixels, percent of the area, or a sum such as
    /// `pct(100.0) - 8.0`. `auto()` for one of them keeps the proportions of a picture, and
    /// for both one pixel of it is one logical pixel; a gradient or color fills that side.
    pub fn size(mut self, width: impl Into<Sizing>, height: impl Into<Sizing>) -> Self {
        self.size = TileSize::Fixed(width.into(), height.into());
        self
    }

    /// As large as it has to be to fill the area, keeping the proportions of a picture.
    pub fn cover(mut self) -> Self {
        self.size = TileSize::Cover;
        self
    }

    /// As large as fits into the area, keeping the proportions of a picture.
    pub fn contain(mut self) -> Self {
        self.size = TileSize::Contain;
        self
    }

    /// A picture in its own size.
    pub fn natural(self) -> Self {
        self.size(auto(), auto())
    }

    /// Where the first tile lies: logical pixels from the left and top, or percent of the
    /// room beside it, so that 100 percent is at the right or bottom edge. Sums work too:
    /// `pct(100.0) - 12.0` ends 12 pixels before the edge.
    pub fn place(mut self, x: impl Into<Sizing>, y: impl Into<Sizing>) -> Self {
        self.place = (x.into(), y.into());
        self
    }

    /// Repeats it in both directions.
    pub fn repeat(self, repeat: Repeat) -> Self {
        self.repeat_xy(repeat, repeat)
    }

    /// Repeats it differently across and down.
    pub fn repeat_xy(mut self, across: Repeat, down: Repeat) -> Self {
        self.repeat = (across, down);
        self
    }

    /// The part of the box it fills. Size and place are measured in it, and nothing is
    /// painted outside it.
    pub fn area(mut self, area: BoxArea) -> Self {
        self.area = area;
        self
    }

    /// As a mask: shows the element where this is bright instead of where it is opaque. White
    /// keeps everything, black and transparent nothing. A background does not change by it.
    pub fn by_brightness(mut self) -> Self {
        self.by_brightness = true;
        self
    }

    /// How it mixes with those that come after it in the list, a color at the end included.
    /// What lies behind the element is not part of that. Between masks,
    /// [`BlendMode::In`] keeps what this one has in common with the ones after it.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// # let photo = Image::from_premul_bgra8(1, 1, [0xff00_0000].into()).unwrap();
    /// let duotone = row().size(120.0).bg([
    ///     BgLayer::new(photo).cover().blend(BlendMode::Luminosity),
    ///     BgLayer::new(Color::hex(0x7c3aed)),
    /// ]);
    /// ```
    pub fn blend(mut self, blend: BlendMode) -> Self {
        self.blend = blend;
        self
    }

    /// Keeps the pixels of an enlarged picture hard instead of blending them.
    pub fn sharp(mut self) -> Self {
        self.sharp = true;
        self
    }
}

/// What [`bg`](crate::Styled::bg) and [`mask`](crate::Styled::mask) take: a color, a gradient, a picture, a [`BgLayer`] or
/// a list of them. All of them convert into it, so it is rarely named.
#[derive(Clone, Debug, PartialEq)]
pub struct Backgrounds(pub(crate) Paints);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Paints {
    One(Background),
    /// The first one is on top.
    Many(Arc<[BgLayer]>),
}

impl<T: Into<Background>> From<T> for Backgrounds {
    fn from(paint: T) -> Self {
        Self(Paints::One(paint.into()))
    }
}

impl From<BgLayer> for Backgrounds {
    fn from(layer: BgLayer) -> Self {
        Self(Paints::Many([layer].into()))
    }
}

impl<const N: usize> From<[BgLayer; N]> for Backgrounds {
    /// The first one is on top.
    fn from(layers: [BgLayer; N]) -> Self {
        Self(Paints::Many(layers.into()))
    }
}

impl From<Vec<BgLayer>> for Backgrounds {
    /// The first one is on top.
    fn from(layers: Vec<BgLayer>) -> Self {
        Self(Paints::Many(layers.into()))
    }
}

/// Whether a length leaves its value to the picture.
pub(crate) fn is_auto(size: Sizing) -> bool {
    matches!(size.plain(), Some(Length::Auto | Length::Fr(_)))
}
