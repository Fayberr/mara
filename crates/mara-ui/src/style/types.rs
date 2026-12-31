//! Values for visual style properties: backgrounds, shadows, filters, borders.

use crate::units::{Length, pct};
use mara_scene::{ExtendMode, Filter, GradientStop};
use mara_types::{Color, Point};
use std::sync::Arc;

/// How a radial gradient chooses its size relative to the box edges or corners.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RadialExtent {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    #[default]
    FarthestCorner,
}

/// Which direction around the hue wheel cylindrical gradients travel between stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HueArc {
    #[default]
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// Interpolation color space for a [`Gradient`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GradientSpace {
    #[default]
    Srgb,
    LinearSrgb,
    Oklab,
    Oklch,
    Hsl,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RadialShape {
    Circle,
    Ellipse,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RadialSize {
    Extent(RadialExtent),
    Explicit(Length, Length),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Midpoint {
    pub after_stop: usize,
    pub at: Length,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GradientGeom {
    Linear {
        angle: f32,
    },
    Radial {
        center: (Length, Length),
        shape: RadialShape,
        size: RadialSize,
        /// The center and radius of the circle the stops start from.
        focus: Option<((Length, Length), Length)>,
    },
    Conic {
        center: (Length, Length),
        angle: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GradientDetail {
    pub geom: GradientGeom,
    pub midpoints: Vec<Midpoint>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum StopsData {
    Normalized(Vec<GradientStop>),
    Lengths(Vec<(Length, Color)>),
}

/// Evenly spaced or explicitly placed gradient colors.
#[derive(Clone, Debug, PartialEq)]
pub struct Stops(pub(crate) Arc<StopsData>);

impl<const N: usize> From<[Color; N]> for Stops {
    fn from(colors: [Color; N]) -> Self {
        let last = N.saturating_sub(1).max(1) as f32;
        Self(Arc::new(StopsData::Normalized(
            colors
                .iter()
                .enumerate()
                .map(|(i, &color)| GradientStop::new(i as f32 / last, color))
                .collect(),
        )))
    }
}

impl<const N: usize> From<[(f32, Color); N]> for Stops {
    /// Offsets run from 0 to 1.
    fn from(stops: [(f32, Color); N]) -> Self {
        Self(Arc::new(StopsData::Normalized(
            stops
                .iter()
                .map(|&(offset, color)| GradientStop::new(offset, color))
                .collect(),
        )))
    }
}

impl From<Vec<(f32, Color)>> for Stops {
    fn from(stops: Vec<(f32, Color)>) -> Self {
        Self(Arc::new(StopsData::Normalized(
            stops
                .into_iter()
                .map(|(offset, color)| GradientStop::new(offset, color))
                .collect(),
        )))
    }
}

impl<const N: usize> From<[(Length, Color); N]> for Stops {
    /// Positions in logical pixels (`px(...)`) or percentages (`pct(...)`).
    fn from(stops: [(Length, Color); N]) -> Self {
        Self(Arc::new(StopsData::Lengths(stops.into())))
    }
}

impl From<Vec<(Length, Color)>> for Stops {
    fn from(stops: Vec<(Length, Color)>) -> Self {
        Self(Arc::new(StopsData::Lengths(stops)))
    }
}

/// The geometry of a gradient, relative to the box it paints.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GradientKind {
    /// CSS angle in degrees: 0 points up, 90 points right.
    Linear { angle: f32 },
    /// Center as fractions of the box, radius as a fraction of the distance to the farthest corner.
    Radial { center: (f32, f32), radius: f32 },
    /// Center as fractions of the box, start angle in CSS degrees.
    Conic { center: (f32, f32), angle: f32 },
    /// Extended geometry (pixel positions, ellipses, sizing keywords, midpoints).
    Custom(Arc<GradientDetail>),
}

/// A gradient that fits itself to whatever box it paints.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub(crate) kind: GradientKind,
    pub(crate) stops: Stops,
    pub(crate) space: GradientSpace,
    pub(crate) extend: ExtendMode,
    pub(crate) hue: HueArc,
}

impl Gradient {
    /// Interpolate in OKLCH, which avoids muddy middle tones.
    pub fn oklch(mut self) -> Self {
        self.space = GradientSpace::Oklch;
        self
    }

    /// Interpolate in linear-light sRGB.
    pub fn linear_srgb(mut self) -> Self {
        self.space = GradientSpace::LinearSrgb;
        self
    }

    /// Interpolate in OKLab.
    pub fn oklab(mut self) -> Self {
        self.space = GradientSpace::Oklab;
        self
    }

    /// Interpolate in HSL.
    pub fn hsl(mut self) -> Self {
        self.space = GradientSpace::Hsl;
        self
    }

    /// Set the hue arc direction for cylindrical color spaces (OKLCH, HSL).
    pub fn hue(mut self, arc: HueArc) -> Self {
        self.hue = arc;
        self
    }

    /// Repeat the stop ramp endlessly beyond its end positions.
    pub fn repeat(mut self) -> Self {
        self.extend = ExtendMode::Repeat;
        self
    }

    /// Mirror the stop ramp back and forth beyond its end positions.
    pub fn reflect(mut self) -> Self {
        self.extend = ExtendMode::Reflect;
        self
    }

    /// Set the center of a radial or conic gradient (logical pixels or `pct(...)`).
    pub fn at(mut self, x: impl Into<Length>, y: impl Into<Length>) -> Self {
        let (x, y) = (x.into(), y.into());
        match &mut self.ensure_detail().geom {
            GradientGeom::Radial { center, .. } | GradientGeom::Conic { center, .. } => {
                *center = (x, y);
            }
            GradientGeom::Linear { .. } => {}
        }
        self
    }

    /// Make a radial gradient circular.
    pub fn circle(mut self) -> Self {
        if let GradientGeom::Radial { shape, .. } = &mut self.ensure_detail().geom {
            *shape = RadialShape::Circle;
        }
        self
    }

    /// Make a radial gradient elliptical.
    pub fn ellipse(mut self) -> Self {
        if let GradientGeom::Radial { shape, .. } = &mut self.ensure_detail().geom {
            *shape = RadialShape::Ellipse;
        }
        self
    }

    /// Size a radial gradient relative to the box edges or corners.
    pub fn extent(mut self, extent: RadialExtent) -> Self {
        if let GradientGeom::Radial { size, .. } = &mut self.ensure_detail().geom {
            *size = RadialSize::Extent(extent);
        }
        self
    }

    /// Set explicit horizontal and vertical radii for an elliptical radial gradient.
    pub fn radii(mut self, rx: impl Into<Length>, ry: impl Into<Length>) -> Self {
        if let GradientGeom::Radial { shape, size, .. } = &mut self.ensure_detail().geom {
            *shape = RadialShape::Ellipse;
            *size = RadialSize::Explicit(rx.into(), ry.into());
        }
        self
    }

    /// Set an explicit radius for a circular radial gradient.
    pub fn circle_radius(mut self, r: impl Into<Length>) -> Self {
        let r = r.into();
        if let GradientGeom::Radial { shape, size, .. } = &mut self.ensure_detail().geom {
            *shape = RadialShape::Circle;
            *size = RadialSize::Explicit(r, r);
        }
        self
    }

    /// Start a radial gradient from another point than its center (logical pixels or
    /// `pct(...)`), like the light on a ball. The colors still end on the same circle.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let ball = radial_gradient([Color::WHITE, Color::hex(0x2563eb), Color::hex(0x172554)])
    ///     .circle_radius(40.0)
    ///     .focus(pct(35.0), pct(30.0));
    /// ```
    pub fn focus(self, x: impl Into<Length>, y: impl Into<Length>) -> Self {
        self.focus_circle(x, y, 0.0)
    }

    /// Start a radial gradient from a circle of its own, as SVG and canvas gradients between
    /// two circles do. The radius is measured as in [`circle_radius`](Self::circle_radius);
    /// in an ellipse it is the one across.
    ///
    /// Inside the first circle is the first color. If neither circle lies within the other,
    /// the colors run in the cone that touches both and the rest stays see-through.
    pub fn focus_circle(
        mut self,
        x: impl Into<Length>,
        y: impl Into<Length>,
        radius: impl Into<Length>,
    ) -> Self {
        let from = ((x.into(), y.into()), radius.into());
        if let GradientGeom::Radial { focus, .. } = &mut self.ensure_detail().geom {
            *focus = Some(from);
        }
        self
    }

    /// Place a color transition midpoint between stop `after_stop` and the next stop.
    /// Like CSS color hints, `at` is measured from the start of the gradient line
    /// (the same coordinate as stop positions), not between the two stops.
    pub fn midpoint(mut self, after_stop: usize, at: Length) -> Self {
        let detail = self.ensure_detail();
        if let Some(existing) = detail
            .midpoints
            .iter_mut()
            .find(|m| m.after_stop == after_stop)
        {
            existing.at = at;
        } else {
            detail.midpoints.push(Midpoint { after_stop, at });
        }
        self
    }

    fn ensure_detail(&mut self) -> &mut GradientDetail {
        if !matches!(self.kind, GradientKind::Custom(_)) {
            let geom = match &self.kind {
                GradientKind::Linear { angle } => GradientGeom::Linear { angle: *angle },
                GradientKind::Radial { center, radius } => GradientGeom::Radial {
                    center: (pct(center.0 * 100.0), pct(center.1 * 100.0)),
                    shape: RadialShape::Circle,
                    size: if *radius == 1.0 {
                        RadialSize::Extent(RadialExtent::FarthestCorner)
                    } else {
                        RadialSize::Explicit(pct(*radius * 100.0), pct(*radius * 100.0))
                    },
                    focus: None,
                },
                GradientKind::Conic { center, angle } => GradientGeom::Conic {
                    center: (pct(center.0 * 100.0), pct(center.1 * 100.0)),
                    angle: *angle,
                },
                GradientKind::Custom(_) => unreachable!(),
            };
            self.kind = GradientKind::Custom(Arc::new(GradientDetail {
                geom,
                midpoints: Vec::new(),
            }));
        }
        match &mut self.kind {
            GradientKind::Custom(detail) => Arc::make_mut(detail),
            _ => unreachable!(),
        }
    }

    fn new(kind: GradientKind, stops: impl Into<Stops>) -> Self {
        Self {
            kind,
            stops: stops.into(),
            space: GradientSpace::Srgb,
            extend: ExtendMode::Pad,
            hue: HueArc::Shorter,
        }
    }
}

/// A CSS style linear gradient. `angle` is in degrees, 90 points right.
///
/// ```
/// use mara_ui::{Color, linear_gradient};
/// let sunset = linear_gradient(90.0, [Color::hex(0xff7e5f), Color::hex(0xfeb47b)]);
/// ```
pub fn linear_gradient(angle: f32, stops: impl Into<Stops>) -> Gradient {
    Gradient::new(GradientKind::Linear { angle }, stops)
}

/// A circular gradient from the middle of the box to its farthest corner.
pub fn radial_gradient(stops: impl Into<Stops>) -> Gradient {
    Gradient::new(
        GradientKind::Radial {
            center: (0.5, 0.5),
            radius: 1.0,
        },
        stops,
    )
}

/// A gradient sweeping clockwise around the middle of the box, starting at `angle` degrees.
pub fn conic_gradient(angle: f32, stops: impl Into<Stops>) -> Gradient {
    Gradient::new(
        GradientKind::Conic {
            center: (0.5, 0.5),
            angle,
        },
        stops,
    )
}

/// What fills a box. Colors, gradients and images convert into it.
#[derive(Clone, Debug, PartialEq)]
pub enum Background {
    Color(Color),
    Gradient(Gradient),
    /// Stretched over the box, cropping to keep the aspect ratio.
    Image(mara_scene::Image),
}

impl From<Color> for Background {
    fn from(color: Color) -> Self {
        Self::Color(color)
    }
}

impl From<Gradient> for Background {
    fn from(gradient: Gradient) -> Self {
        Self::Gradient(gradient)
    }
}

impl From<mara_scene::Image> for Background {
    fn from(image: mara_scene::Image) -> Self {
        Self::Image(image)
    }
}

/// One box shadow, in CSS order: offset, blur radius, color.
///
/// ```
/// use mara_ui::{Color, Shadow};
/// let soft = Shadow::new(0.0, 4.0, 12.0, Color::rgba8(0, 0, 0, 40)).spread(-2.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub offset: Point,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
    pub inset: bool,
}

impl Shadow {
    pub const fn new(x: f32, y: f32, blur: f32, color: Color) -> Self {
        Self {
            offset: Point::new(x, y),
            blur,
            spread: 0.0,
            color,
            inset: false,
        }
    }

    /// Grow or shrink the shadow before blurring.
    pub const fn spread(mut self, spread: f32) -> Self {
        self.spread = spread;
        self
    }

    /// Draw inside the box instead of behind it.
    pub const fn inset(mut self) -> Self {
        self.inset = true;
        self
    }
}

/// An outline around the letters of text, for
/// [`text_stroke`](crate::Styled::text_stroke), like CSS `-webkit-text-stroke`.
///
/// The line is `width` wide and centered on the edge of each letter, with round joins. It is
/// painted over the fill, which eats half of it into the letter; [`behind`](Self::behind)
/// paints it under the fill. Color emoji are not outlined.
///
/// ```
/// use mara_ui::prelude::*;
/// let title = text("Aurora").font_size(48.0).text_stroke((2.0, Color::BLACK));
/// // Only the outline: see-through letters.
/// let hollow = text("Aurora")
///     .color(Color::TRANSPARENT)
///     .text_stroke(TextStroke::new(1.5, Color::hex(0x2563eb)));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct TextStroke {
    /// Logical pixels. 0 draws nothing, which takes an inherited outline away.
    pub width: f32,
    /// Fits the box of each text element, like a fill.
    pub paint: Background,
    /// Painted under the fill, as CSS `paint-order: stroke`, so letters keep their weight.
    pub behind: bool,
}

impl TextStroke {
    pub fn new(width: f32, paint: impl Into<Background>) -> Self {
        Self {
            width,
            paint: paint.into(),
            behind: false,
        }
    }

    /// Paints the outline under the fill, so only its outer half shows.
    pub fn behind(mut self) -> Self {
        self.behind = true;
        self
    }
}

impl From<(f32, Color)> for TextStroke {
    fn from((width, color): (f32, Color)) -> Self {
        Self::new(width, color)
    }
}

/// A list of shadows. The first one is on top, as in CSS. The empty list takes
/// a widget's own shadow away:
///
/// ```
/// use mara_ui::prelude::*;
/// let flat = row().shadow(Shadows::default());
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shadows(pub(crate) Arc<[Shadow]>);

impl From<Shadow> for Shadows {
    fn from(shadow: Shadow) -> Self {
        Self(Arc::from([shadow]))
    }
}

impl<const N: usize> From<[Shadow; N]> for Shadows {
    fn from(shadows: [Shadow; N]) -> Self {
        Self(Arc::from(shadows))
    }
}

impl From<Vec<Shadow>> for Shadows {
    fn from(shadows: Vec<Shadow>) -> Self {
        Self(shadows.into())
    }
}

/// A chain of filters applied in order. Blur radii are logical pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters(pub(crate) Arc<[Filter]>);

impl From<Filter> for Filters {
    fn from(filter: Filter) -> Self {
        Self(Arc::from([filter]))
    }
}

impl<const N: usize> From<[Filter; N]> for Filters {
    fn from(filters: [Filter; N]) -> Self {
        Self(Arc::from(filters))
    }
}

impl From<Vec<Filter>> for Filters {
    fn from(filters: Vec<Filter>) -> Self {
        Self(filters.into())
    }
}

/// Border colors in top, right, bottom, left order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderColors(pub [Color; 4]);

impl From<Color> for BorderColors {
    fn from(color: Color) -> Self {
        Self([color; 4])
    }
}

impl From<[Color; 4]> for BorderColors {
    fn from(colors: [Color; 4]) -> Self {
        Self(colors)
    }
}

/// How an image fills an element of a different shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFit {
    /// Fill the box, cropping the image.
    #[default]
    Cover,
    /// Show the whole image, leaving empty space.
    Contain,
    /// Stretch to the box.
    Fill,
}

/// What an element means to assistive technology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Role {
    Button,
    Checkbox,
    Switch,
    Slider,
    TextInput,
    Link,
    List,
    ListItem,
    Image,
    Heading,
    Dialog,
    Menu,
    MenuItem,
    Tab,
    TabList,
    Group,
    Radio,
    RadioGroup,
    ProgressBar,
    ComboBox,
    ListBox,
    ListOption,
    AlertDialog,
    Status,
    /// A region of links or places to go, such as a sidebar of channels.
    Navigation,
    /// The main content of the window.
    Main,
    /// The region that searches, with its field and results.
    Search,
    /// A list whose items nest; its items are [`TreeItem`](Self::TreeItem)s.
    Tree,
    /// One entry of a [`Tree`](Self::Tree).
    TreeItem,
    /// Entries that arrive over time, newest last, such as messages. What is
    /// added is read out when the reader is idle.
    Log,
    /// Rows and columns; its rows are [`Row`](Self::Row)s.
    Table,
    /// A row of a [`Table`](Self::Table).
    Row,
    /// One field of a [`Row`](Self::Row).
    Cell,
    /// The title of a column.
    ColumnHeader,
    /// A movable divider between two areas. Give it its range with
    /// [`aria_detail`](crate::Styled::aria_detail).
    Separator,
    /// A number that can be typed and stepped.
    SpinButton,
    /// A row of menus; its entries are [`MenuItem`](Self::MenuItem)s.
    MenuBar,
}

/// Which finger drags on an element the system-like gestures may take, as
/// CSS `touch-action` does. The rest belong to the element.
///
/// ```
/// use mara_ui::prelude::*;
/// // A horizontal slider: up and down still scrolls the page around it.
/// let slider = row().touch_action(TouchAction::PanY);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TouchAction {
    /// Drags scroll in any direction and two fingers pinch.
    #[default]
    Auto,
    /// Only sideways drags scroll; up and down belongs to the element.
    PanX,
    /// Only up and down scrolls; sideways belongs to the element.
    PanY,
    /// Every finger movement belongs to the element, as on a drawing canvas.
    None,
}

impl TouchAction {
    /// Whether a drag along x or y may scroll.
    pub(crate) fn allows(self, horizontal: bool) -> bool {
        match self {
            Self::Auto => true,
            Self::PanX => horizontal,
            Self::PanY => !horizontal,
            Self::None => false,
        }
    }
}

/// Common font weights for `font_weight`.
pub mod weight {
    pub const THIN: u16 = 100;
    pub const LIGHT: u16 = 300;
    pub const NORMAL: u16 = 400;
    pub const MEDIUM: u16 = 500;
    pub const SEMIBOLD: u16 = 600;
    pub const BOLD: u16 = 700;
    pub const BLACK: u16 = 900;
}
