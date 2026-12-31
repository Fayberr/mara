//! Lengths, alignment and grid placement: the small values styles are made of.

use std::sync::Arc;
use taffy::style as ts;
use taffy::style_helpers::{FromFr, FromLength, FromPercent, TaffyAuto, TaffyGridLine};

/// A length. A plain `f32` converts to logical pixels.
///
/// ```
/// use mara_ui::{Length, pct};
/// assert_eq!(Length::from(12.0), Length::Px(12.0));
/// assert_eq!(pct(50.0), Length::Pct(50.0));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Length {
    /// Logical pixels.
    Px(f32),
    /// Percent of the containing block, 0 to 100.
    Pct(f32),
    /// Decided by layout.
    #[default]
    Auto,
    /// A share of the free space in grid tracks. Elsewhere it behaves like `Auto`.
    Fr(f32),
}

impl From<f32> for Length {
    fn from(px: f32) -> Self {
        Self::Px(px)
    }
}

/// Logical pixels: `px(20.0)`.
pub const fn px(pixels: f32) -> Length {
    Length::Px(pixels)
}

/// A percentage of the containing block: `width(pct(50.0))`.
pub const fn pct(percent: f32) -> Length {
    Length::Pct(percent)
}

/// Let layout decide.
pub const fn auto() -> Length {
    Length::Auto
}

/// A share of free grid space: `grid_columns([fr(1.0), fr(2.0)])`.
pub const fn fr(share: f32) -> Length {
    Length::Fr(share)
}

impl Length {
    pub(crate) fn dimension(self) -> ts::Dimension {
        match self {
            Self::Px(v) => ts::Dimension::length(v),
            Self::Pct(v) => ts::Dimension::percent(v / 100.0),
            Self::Auto | Self::Fr(_) => ts::Dimension::AUTO,
        }
    }

    pub(crate) fn lpa(self) -> ts::LengthPercentageAuto {
        match self {
            Self::Px(v) => ts::LengthPercentageAuto::length(v),
            Self::Pct(v) => ts::LengthPercentageAuto::percent(v / 100.0),
            Self::Auto | Self::Fr(_) => ts::LengthPercentageAuto::AUTO,
        }
    }

    /// For properties that have no `auto`, such as padding and gap.
    pub(crate) fn lp(self) -> ts::LengthPercentage {
        match self {
            Self::Px(v) => ts::LengthPercentage::length(v),
            Self::Pct(v) => ts::LengthPercentage::percent(v / 100.0),
            Self::Auto | Self::Fr(_) => ts::LengthPercentage::length(0.0),
        }
    }
}

/// Four lengths, for padding, margin, inset and border widths.
///
/// ```
/// use mara_ui::{Edges, Length};
/// let e = Edges::from((8.0, 12.0)); // vertical, horizontal
/// assert_eq!((e.top, e.left), (Length::Px(8.0), Length::Px(12.0)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
}

impl Edges {
    pub(crate) fn all(value: Length) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }
}

impl From<f32> for Edges {
    fn from(all: f32) -> Self {
        Self::all(all.into())
    }
}

impl From<Length> for Edges {
    fn from(all: Length) -> Self {
        Self::all(all)
    }
}

impl From<(f32, f32)> for Edges {
    /// Vertical, then horizontal, as in CSS.
    fn from((v, h): (f32, f32)) -> Self {
        Self {
            top: v.into(),
            right: h.into(),
            bottom: v.into(),
            left: h.into(),
        }
    }
}

impl From<(f32, f32, f32, f32)> for Edges {
    /// Top, right, bottom, left, as in CSS.
    fn from((t, r, b, l): (f32, f32, f32, f32)) -> Self {
        Self {
            top: t.into(),
            right: r.into(),
            bottom: b.into(),
            left: l.into(),
        }
    }
}

/// Position of items across the cross axis (`align`) or inside a grid area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

impl Align {
    pub(crate) fn taffy(self) -> ts::AlignItems {
        match self {
            Self::Start => ts::AlignItems::START,
            Self::Center => ts::AlignItems::CENTER,
            Self::End => ts::AlignItems::END,
            Self::Stretch => ts::AlignItems::STRETCH,
            Self::Baseline => ts::AlignItems::BASELINE,
        }
    }
}

/// Distribution of items along the main axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
    Stretch,
}

impl Justify {
    pub(crate) fn taffy(self) -> ts::JustifyContent {
        match self {
            Self::Start => ts::JustifyContent::START,
            Self::Center => ts::JustifyContent::CENTER,
            Self::End => ts::JustifyContent::END,
            Self::SpaceBetween => ts::JustifyContent::SPACE_BETWEEN,
            Self::SpaceAround => ts::JustifyContent::SPACE_AROUND,
            Self::SpaceEvenly => ts::JustifyContent::SPACE_EVENLY,
            Self::Stretch => ts::JustifyContent::STRETCH,
        }
    }
}

/// What happens to content that does not fit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overflow {
    #[default]
    Visible,
    /// Cut off at the padding box.
    Hidden,
    /// Cut off and scrollable with the wheel.
    Scroll,
}

impl Overflow {
    pub(crate) fn taffy(self) -> ts::Overflow {
        match self {
            Self::Visible => ts::Overflow::Visible,
            Self::Hidden => ts::Overflow::Hidden,
            Self::Scroll => ts::Overflow::Scroll,
        }
    }
}

/// How an element is placed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    /// In the flow of its parent. Insets shift it without moving its siblings.
    #[default]
    Relative,
    /// Out of flow, placed by insets against its parent.
    Absolute,
}

impl Position {
    pub(crate) fn taffy(self) -> ts::Position {
        match self {
            Self::Relative => ts::Position::Relative,
            Self::Absolute => ts::Position::Absolute,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Track {
    One(Length),
    /// Not smaller than the first, and up to the second where there is room.
    Between(Length, Length),
    /// As the content needs, up to this length.
    UpTo(Length),
    /// Repeat columns of at least this many pixels as often as they fit.
    Repeat {
        min: f32,
        fit: bool,
    },
}

/// Grid track sizes.
///
/// ```
/// use mara_ui::{Tracks, fr, pct};
/// let three_equal = Tracks::from(3);
/// let sidebar = Tracks::from([200.0.into(), fr(1.0)]);
/// let cards = Tracks::auto_fill(240.0);
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracks(Vec<Track>);

impl Tracks {
    /// As many columns of at least `min` pixels as fit, sharing the rest.
    /// Empty columns are kept.
    pub fn auto_fill(min: f32) -> Self {
        Self(vec![Track::Repeat { min, fit: false }])
    }

    /// Like [`Tracks::auto_fill`], but empty columns collapse.
    pub fn auto_fit(min: f32) -> Self {
        Self(vec![Track::Repeat { min, fit: true }])
    }

    fn sizing(length: Length) -> ts::TrackSizingFunction {
        match length {
            Length::Px(v) => ts::TrackSizingFunction::from_length(v),
            Length::Pct(v) => ts::TrackSizingFunction::from_percent(v / 100.0),
            Length::Auto => ts::TrackSizingFunction::AUTO,
            Length::Fr(v) => ts::TrackSizingFunction::from_fr(v),
        }
    }

    fn least(length: Length) -> ts::MinTrackSizingFunction {
        match length {
            Length::Px(v) => ts::MinTrackSizingFunction::length(v),
            Length::Pct(v) => ts::MinTrackSizingFunction::percent(v / 100.0),
            Length::Auto | Length::Fr(_) => ts::MinTrackSizingFunction::auto(),
        }
    }

    fn most(length: Length) -> ts::MaxTrackSizingFunction {
        match length {
            Length::Px(v) => ts::MaxTrackSizingFunction::length(v),
            Length::Pct(v) => ts::MaxTrackSizingFunction::percent(v / 100.0),
            Length::Auto => ts::MaxTrackSizingFunction::auto(),
            Length::Fr(v) => ts::MaxTrackSizingFunction::fr(v),
        }
    }

    /// `None` for repeated tracks.
    fn track(track: Track) -> Option<ts::TrackSizingFunction> {
        let (least, most) = match track {
            Track::One(length) => return Some(Self::sizing(length)),
            Track::Between(min, max) => (Self::least(min), Self::most(max)),
            Track::UpTo(length) => {
                let most = match length {
                    Length::Px(v) => ts::MaxTrackSizingFunction::fit_content_px(v),
                    Length::Pct(v) => ts::MaxTrackSizingFunction::fit_content_percent(v / 100.0),
                    Length::Auto | Length::Fr(_) => Self::most(length),
                };
                (ts::MinTrackSizingFunction::auto(), most)
            }
            Track::Repeat { .. } => return None,
        };
        Some(taffy::style_helpers::minmax(least, most))
    }

    pub(crate) fn template(&self) -> Vec<ts::GridTemplateComponent<String>> {
        self.0
            .iter()
            .map(|track| match *track {
                Track::Repeat { min, fit } => {
                    let count = if fit { "auto-fit" } else { "auto-fill" };
                    let track: ts::TrackSizingFunction = taffy::style_helpers::minmax(
                        ts::MinTrackSizingFunction::length(min),
                        ts::MaxTrackSizingFunction::fr(1.0),
                    );
                    taffy::style_helpers::repeat(count, vec![track])
                }
                track => ts::GridTemplateComponent::Single(
                    Self::track(track).unwrap_or(ts::TrackSizingFunction::AUTO),
                ),
            })
            .collect()
    }

    pub(crate) fn implicit(&self) -> Vec<ts::TrackSizingFunction> {
        self.0
            .iter()
            .filter_map(|track| Self::track(*track))
            .collect()
    }
}

impl From<u16> for Tracks {
    /// That many equal columns.
    fn from(count: u16) -> Self {
        Self(vec![Track::One(Length::Fr(1.0)); usize::from(count)])
    }
}

impl<const N: usize> From<[Length; N]> for Tracks {
    fn from(lengths: [Length; N]) -> Self {
        Self(lengths.into_iter().map(Track::One).collect())
    }
}

impl<const N: usize> From<[f32; N]> for Tracks {
    fn from(lengths: [f32; N]) -> Self {
        Self(lengths.into_iter().map(|v| Track::One(v.into())).collect())
    }
}

impl From<Vec<Length>> for Tracks {
    fn from(lengths: Vec<Length>) -> Self {
        Self(lengths.into_iter().map(Track::One).collect())
    }
}

/// The size of one column or row of a grid or table that has a limit, from [`track_between`] or
/// [`track_up_to`]. In a list with one of them, plain lengths need `.into()`.
///
/// ```
/// use mara_ui::prelude::*;
/// let form = grid().grid_columns([
///     track_up_to(160.0),           // as wide as its content, at most 160
///     track_between(80.0, fr(1.0)), // the rest, but never under 80
///     px(24.0).into(),
/// ]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackSize(Track);

/// Not smaller than `min`, and up to `max` where there is room. With `auto()` as `min` it is
/// never smaller than its content allows.
pub fn track_between(min: impl Into<Length>, max: impl Into<Length>) -> TrackSize {
    TrackSize(Track::Between(min.into(), max.into()))
}

/// As large as its content needs, but not larger than `max` unless the content cannot be
/// smaller.
pub fn track_up_to(max: impl Into<Length>) -> TrackSize {
    TrackSize(Track::UpTo(max.into()))
}

impl From<Length> for TrackSize {
    fn from(length: Length) -> Self {
        Self(Track::One(length))
    }
}

impl<const N: usize> From<[TrackSize; N]> for Tracks {
    fn from(sizes: [TrackSize; N]) -> Self {
        Self(sizes.into_iter().map(|size| size.0).collect())
    }
}

/// Where a grid item sits on one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridSpan {
    start: Option<i16>,
    end: Option<i16>,
    span: Option<u16>,
}

/// Span this many tracks from wherever auto placement puts the item.
pub const fn grid_span(tracks: u16) -> GridSpan {
    GridSpan {
        start: None,
        end: None,
        span: Some(tracks),
    }
}

impl From<i16> for GridSpan {
    /// Start at this grid line. Lines count from 1.
    fn from(line: i16) -> Self {
        Self {
            start: Some(line),
            end: None,
            span: None,
        }
    }
}

impl From<(i16, i16)> for GridSpan {
    /// From one grid line to another.
    fn from((start, end): (i16, i16)) -> Self {
        Self {
            start: Some(start),
            end: Some(end),
            span: None,
        }
    }
}

impl GridSpan {
    pub(crate) fn taffy(self) -> taffy::geometry::Line<ts::GridPlacement> {
        let line = |v: Option<i16>| match v {
            Some(v) => ts::GridPlacement::from_line_index(v),
            None => ts::GridPlacement::AUTO,
        };
        let end = match self.span {
            Some(span) => ts::GridPlacement::Span(span),
            None => line(self.end),
        };
        taffy::geometry::Line {
            start: line(self.start),
            end,
        }
    }
}

/// The named places of a grid, see [`grid_areas`](crate::Styled::grid_areas): one text for each
/// row, one word for each column.
///
/// Rows that are too short end with empty places. A name whose places are no rectangle gets the
/// rectangle around all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAreas(Option<Arc<ts::GridTemplateAreas<String>>>);

impl GridAreas {
    fn new<'a>(rows: impl IntoIterator<Item = &'a str>) -> Self {
        let mut areas: Vec<ts::GridTemplateArea<String>> = Vec::new();
        let (mut row_count, mut column_count) = (0_u16, 0_u16);
        // Lines count from 1.
        for (row, words) in (1..u16::MAX).zip(rows) {
            row_count = row;
            for (column, name) in (1..u16::MAX).zip(words.split_whitespace()) {
                column_count = column_count.max(column);
                if name.chars().all(|c| c == '.') {
                    continue;
                }
                match areas.iter_mut().find(|area| area.name == name) {
                    Some(area) => {
                        area.row_end = row + 1;
                        area.column_start = area.column_start.min(column);
                        area.column_end = area.column_end.max(column + 1);
                    }
                    None => areas.push(ts::GridTemplateArea {
                        name: name.to_owned(),
                        row_start: row,
                        row_end: row + 1,
                        column_start: column,
                        column_end: column + 1,
                    }),
                }
            }
        }
        Self((row_count > 0).then(|| {
            Arc::new(ts::GridTemplateAreas {
                areas,
                row_count,
                column_count,
            })
        }))
    }

    pub(crate) fn taffy(&self) -> Option<ts::GridTemplateAreas<String>> {
        self.0.as_deref().cloned()
    }
}

impl<const N: usize> From<[&str; N]> for GridAreas {
    fn from(rows: [&str; N]) -> Self {
        Self::new(rows)
    }
}

impl From<&[&str]> for GridAreas {
    fn from(rows: &[&str]) -> Self {
        Self::new(rows.iter().copied())
    }
}

/// From the start to the end of the place with this name.
pub(crate) fn named_area(name: &str) -> taffy::geometry::Line<ts::GridPlacement> {
    let line = || ts::GridPlacement::NamedLine(name.to_owned(), 0);
    taffy::geometry::Line {
        start: line(),
        end: line(),
    }
}
