//! Widths, heights and their limits: a length, a sum of lengths, or the size of
//! the content.

use crate::units::Length;
use std::ops::{Add, Sub};
use taffy::style as ts;
use taffy::style::{CalcHandle, CompactLength};

/// A width or height, or the lower or upper bound of one: a [`Length`], a sum of
/// lengths, or the size of the content.
///
/// Lengths can be added and subtracted, and held between two others:
///
/// ```
/// use mara_ui::prelude::*;
/// let page = column()
///     .width(pct(100.0) - 48.0)
///     .max_width((pct(50.0) + 120.0).clamp(240.0, 720.0));
/// let label = text("Never narrower than its longest word").min_width(min_content());
/// ```
///
/// Percent means the parent, as in [`pct`](crate::pct), so a height with percent
/// in it needs a parent whose height does not depend on its content. Only pixels
/// and percent can be added: `auto()`, `fr(..)` and the sizes by content stay
/// what they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizing(Form);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Length(Length),
    Sum(Sum),
    Held(Held),
    Content(Content),
}

/// Pixels plus a share of the parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sum {
    px: f32,
    /// 1 is all of the parent.
    share: f32,
}

/// A sum between two others. The lower one wins if they cross.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    min: Sum,
    value: Sum,
    max: Sum,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    /// As narrow as it goes without anything sticking out.
    Min,
    /// Without wrapping any text.
    Max,
    /// `Max`, as far as there is room, but at least `Min`.
    Fit,
}

/// As narrow as the content goes without sticking out: text wraps at every
/// chance, so its longest word decides. For heights, the height of the content.
///
/// ```
/// use mara_ui::prelude::*;
/// let tag = text("two words").width(min_content());
/// ```
pub const fn min_content() -> Sizing {
    Sizing(Form::Content(Content::Min))
}

/// As wide as the content is without wrapping, also where that is wider than the
/// parent. For heights, the height of the content.
pub const fn max_content() -> Sizing {
    Sizing(Form::Content(Content::Max))
}

/// As wide as the content is without wrapping, but not wider than there is room.
/// For heights, the height of the content.
///
/// ```
/// use mara_ui::prelude::*;
/// // In a column, which would stretch it otherwise.
/// let bubble = text("Hi!").width(fit_content()).padding(8.0);
/// ```
pub const fn fit_content() -> Sizing {
    Sizing(Form::Content(Content::Fit))
}

impl From<f32> for Sizing {
    fn from(px: f32) -> Self {
        Self(Form::Length(Length::Px(px)))
    }
}

impl From<Length> for Sizing {
    fn from(length: Length) -> Self {
        Self(Form::Length(length))
    }
}

impl Sum {
    const fn px(px: f32) -> Self {
        Self { px, share: 0.0 }
    }

    fn plus(self, other: Sum, sign: f32) -> Self {
        Self {
            px: self.px + sign * other.px,
            share: self.share + sign * other.share,
        }
    }

    pub fn resolve(self, parent: f32) -> f32 {
        // An open end of a range is infinite, and stays so in an empty parent.
        self.px + self.share * parent
    }
}

impl Held {
    pub fn resolve(self, parent: f32) -> f32 {
        self.value
            .resolve(parent)
            .min(self.max.resolve(parent))
            .max(self.min.resolve(parent))
    }
}

impl Sizing {
    /// Pixels and percent as a range that may be open at both ends.
    fn held(self) -> Option<Held> {
        let open = |value| Held {
            min: Sum::px(f32::NEG_INFINITY),
            value,
            max: Sum::px(f32::INFINITY),
        };
        match self.0 {
            Form::Length(Length::Px(px)) => Some(open(Sum::px(px))),
            Form::Length(Length::Pct(percent)) => Some(open(Sum {
                px: 0.0,
                share: percent / 100.0,
            })),
            Form::Sum(sum) => Some(open(sum)),
            Form::Held(held) => Some(held),
            Form::Length(Length::Auto | Length::Fr(_)) | Form::Content(_) => None,
        }
    }

    fn sum(sum: Sum) -> Self {
        Self(if sum.share == 0.0 {
            Form::Length(Length::Px(sum.px))
        } else {
            Form::Sum(sum)
        })
    }

    fn range(held: Held) -> Self {
        let Held { min, value, max } = held;
        if min.px == f32::NEG_INFINITY && max.px == f32::INFINITY {
            Self::sum(value)
        } else if [min, value, max].iter().all(|sum| sum.share == 0.0) {
            Self::from(held.resolve(0.0))
        } else {
            Self(Form::Held(held))
        }
    }

    fn plus(self, other: Self, sign: f32) -> Self {
        // A range can be moved by a sum. Of two ranges, only the value of the
        // second counts.
        let (Some(a), Some(b)) = (self.held(), other.held()) else {
            return if self.held().is_none() { self } else { other };
        };
        Self::range(Held {
            min: a.min.plus(b.value, sign),
            value: a.value.plus(b.value, sign),
            max: a.max.plus(b.value, sign),
        })
    }

    /// Between two lengths. The lower one wins if they cross.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let sidebar = column().width(pct(30.0).clamp(160.0, pct(100.0) - 200.0));
    /// ```
    pub fn clamp(self, min: impl Into<Sizing>, max: impl Into<Sizing>) -> Self {
        self.at_least(min).at_most(max)
    }

    /// Not less than `min`, given in pixels, percent or a sum of them.
    pub fn at_least(self, min: impl Into<Sizing>) -> Self {
        match (self.held(), min.into().held()) {
            (Some(held), Some(min)) => Self::range(Held {
                min: min.value,
                ..held
            }),
            _ => self,
        }
    }

    /// Not more than `max`, given in pixels, percent or a sum of them.
    pub fn at_most(self, max: impl Into<Sizing>) -> Self {
        match (self.held(), max.into().held()) {
            (Some(held), Some(max)) => Self::range(Held {
                max: max.value,
                ..held
            }),
            _ => self,
        }
    }
}

impl Length {
    /// Between two lengths, see [`Sizing::clamp`].
    pub fn clamp(self, min: impl Into<Sizing>, max: impl Into<Sizing>) -> Sizing {
        Sizing::from(self).clamp(min, max)
    }

    /// Not less than `min`, see [`Sizing::at_least`].
    pub fn at_least(self, min: impl Into<Sizing>) -> Sizing {
        Sizing::from(self).at_least(min)
    }

    /// Not more than `max`, see [`Sizing::at_most`].
    pub fn at_most(self, max: impl Into<Sizing>) -> Sizing {
        Sizing::from(self).at_most(max)
    }
}

impl<T: Into<Sizing>> Add<T> for Length {
    type Output = Sizing;

    fn add(self, other: T) -> Sizing {
        Sizing::from(self).plus(other.into(), 1.0)
    }
}

impl<T: Into<Sizing>> Sub<T> for Length {
    type Output = Sizing;

    fn sub(self, other: T) -> Sizing {
        Sizing::from(self).plus(other.into(), -1.0)
    }
}

impl<T: Into<Sizing>> Add<T> for Sizing {
    type Output = Sizing;

    fn add(self, other: T) -> Sizing {
        self.plus(other.into(), 1.0)
    }
}

impl<T: Into<Sizing>> Sub<T> for Sizing {
    type Output = Sizing;

    fn sub(self, other: T) -> Sizing {
        self.plus(other.into(), -1.0)
    }
}

// How they travel through layout. Taffy takes a number of 61 bits for a length it
// cannot calculate itself and asks for its value once the parent is known. A sum
// fits into that number. A range does not, so the number names its property, and
// the element keeps the range (`Sized` in the layout module puts them together).

/// The two bits above taffy's own three say what the rest is.
const KIND: u64 = 0b11 << 3;
const SUM: u64 = 0;
const NAMED: u64 = 1 << 3;
const RANGE: u64 = 2 << 3;
const CONTENT: u64 = 3 << 3;

/// What layout asks for by number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Asked {
    Sum(Sum),
    /// The range an element has for this property, before it is known whose it is.
    Range,
    /// The same with its element and property.
    Named(u32, usize),
    Content(Content),
    /// A share of the parent in whole device pixels, for a border: the share and the scale.
    Whole(f32, f32),
}

impl Sum {
    pub fn handle(self) -> CalcHandle {
        // The five lowest of the 23 bits after the point go to the tags. What is
        // lost is less than a hundredth of a pixel up to 5000 pixels.
        let px = u64::from(self.px.to_bits().saturating_add(1 << 4)) & !0x1f;
        CalcHandle::from_bits(u64::from(self.share.to_bits()) << 32 | px | SUM)
    }
}

/// A share of the parent in whole pixels at this scale. It is a range with a number in it.
pub(crate) fn whole(share: f32, scale: f32) -> CalcHandle {
    let scale = u64::from(scale.to_bits().saturating_add(1 << 4)) & !0x1f;
    CalcHandle::from_bits(u64::from(share.to_bits()) << 32 | scale | RANGE)
}

pub(crate) fn named(element: u32, property: usize) -> CalcHandle {
    CalcHandle::from_bits(u64::from(element) << 32 | (property as u64) << 5 | NAMED)
}

pub(crate) fn asked(handle: CalcHandle) -> Asked {
    let bits = handle.to_bits();
    match bits & KIND {
        NAMED => Asked::Named((bits >> 32) as u32, (bits >> 5 & 0x7) as usize),
        RANGE => match bits as u32 & !0x1f {
            0 => Asked::Range,
            scale => Asked::Whole(f32::from_bits((bits >> 32) as u32), f32::from_bits(scale)),
        },
        CONTENT => Asked::Content(match bits >> 5 & 0x3 {
            0 => Content::Min,
            1 => Content::Max,
            _ => Content::Fit,
        }),
        _ => Asked::Sum(Sum {
            px: f32::from_bits(bits as u32 & !0x1f),
            share: f32::from_bits((bits >> 32) as u32),
        }),
    }
}

/// What layout asks for by number, if this length is one of those.
pub(crate) fn asks(raw: CompactLength) -> Option<Asked> {
    raw.is_plain_calc().then(|| asked(raw.calc_value()))
}

impl Sizing {
    /// Its length in a parent of this size, unless it depends on something else.
    pub(crate) fn resolved(self, parent: f32) -> Option<f32> {
        Some(self.held()?.resolve(parent))
    }

    /// The length, if it is nothing more.
    #[inline(always)]
    pub(crate) fn plain(&self) -> Option<Length> {
        match self.0 {
            Form::Length(length) => Some(length),
            _ => None,
        }
    }

    /// For a width or height, with the range to keep beside it.
    pub(crate) fn dimension(self) -> (ts::Dimension, Option<Held>) {
        match self.0 {
            Form::Length(length) => (length.dimension(), None),
            Form::Sum(sum) => (ts::Dimension::calc(sum.handle()), None),
            Form::Held(held) => (
                ts::Dimension::calc(CalcHandle::from_bits(RANGE)),
                Some(held),
            ),
            Form::Content(Content::Min) => (ts::Dimension::min_content(), None),
            Form::Content(Content::Max) => (ts::Dimension::max_content(), None),
            Form::Content(Content::Fit) => (ts::Dimension::fit_content(), None),
        }
    }

    /// For a lower or upper bound. Taffy has no bounds by content, so the element
    /// is measured for them.
    pub(crate) fn bound(self) -> (ts::LengthPercentageAuto, Option<Held>) {
        let calc = |bits| ts::LengthPercentageAuto::calc(CalcHandle::from_bits(bits));
        match self.0 {
            Form::Length(length) => (length.lpa(), None),
            Form::Sum(sum) => (ts::LengthPercentageAuto::calc(sum.handle()), None),
            Form::Held(held) => (calc(RANGE), Some(held)),
            Form::Content(content) => (calc((content as u64) << 5 | CONTENT), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{auto, pct, px};

    fn value(sizing: Sizing, parent: f32) -> Option<f32> {
        sizing.held().map(|held| held.resolve(parent))
    }

    #[test]
    fn sums_and_ranges_count_from_the_parent() {
        assert_eq!(value(pct(100.0) - 48.0, 300.0), Some(252.0));
        assert_eq!(value(pct(50.0) + pct(25.0) + 1.0, 200.0), Some(151.0));
        let range = pct(50.0).clamp(80.0, pct(100.0) - 20.0);
        assert_eq!(value(range, 100.0), Some(80.0));
        assert_eq!(value(range, 400.0), Some(200.0));
        assert_eq!(value(range + 5.0, 400.0), Some(205.0));
        assert_eq!(value(pct(100.0).clamp(90.0, 60.0), 500.0), Some(90.0));
        assert_eq!(value(pct(10.0).at_least(30.0), 100.0), Some(30.0));
        assert_eq!(value(pct(90.0).at_most(30.0), 100.0), Some(30.0));
    }

    #[test]
    fn what_needs_no_parent_stays_plain_pixels() {
        assert_eq!(px(20.0) + 4.0, Sizing::from(24.0));
        assert_eq!(px(20.0).clamp(30.0, 40.0), Sizing::from(30.0));
        assert_eq!(pct(50.0) - pct(50.0), Sizing::from(0.0));
        assert_eq!(auto() + 4.0, Sizing::from(auto()));
        assert_eq!(min_content() - 4.0, min_content());
    }

    #[test]
    fn a_sum_survives_the_way_through_layout() {
        for px in [
            -4000.3_f32,
            -48.0,
            -0.1,
            0.0,
            1.0 / 3.0,
            12.5,
            999.9,
            5000.7,
        ] {
            for share in [-1.0, 0.001, 1.0 / 3.0, 1.0] {
                let Asked::Sum(sum) = asked(Sum { px, share }.handle()) else {
                    panic!("not a sum");
                };
                assert_eq!(sum.share, share);
                assert!((sum.px - px).abs() < 0.01, "{px} came back as {}", sum.px);
            }
        }
        assert_eq!(asked(named(77, 5)), Asked::Named(77, 5));
        for content in [Content::Min, Content::Max, Content::Fit] {
            let (raw, _) = Sizing(Form::Content(content)).bound();
            assert_eq!(asks(raw.into_raw()), Some(Asked::Content(content)));
        }
    }
}
