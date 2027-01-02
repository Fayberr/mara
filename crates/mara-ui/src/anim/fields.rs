//! Every animatable piece of a computed style.

use super::Prop;
use super::value::{Shape, Unit, Value, color_from};
use crate::sizing::{Asked, asks};
use crate::style::{
    Computed, Inherited, Outline, OvalCorners, PaintStyle, Paints, Shadows, TextStroke,
};
use crate::units::Length;
use mara_scene::Glass;
use mara_types::{Affine, Color, Corners, Point};
use taffy::style as ts;
use taffy::style::CompactLength;
use taffy::style_helpers::TaffyAuto;

macro_rules! fields {
    ($($name:ident),*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Field {
            $($name,)*
            #[cfg(feature = "effects")]
            Effects,
        }

        impl Field {
            pub const ALL: &[Field] = &[$(Field::$name,)* #[cfg(feature = "effects")] Field::Effects];
        }
    };
}

fields!(
    Bg,
    TextColor,
    BorderColor,
    BorderWidth,
    Radius,
    Smoothing,
    Shadow,
    Opacity,
    Translate,
    Scale,
    Rotate,
    RotateX,
    RotateY,
    Perspective,
    PerspectiveOrigin,
    Origin,
    Skew,
    Affine,
    Filter,
    BackdropFilter,
    BackdropBlur,
    Glass,
    Mask,
    Clip,
    Width,
    Height,
    MinWidth,
    MinHeight,
    MaxWidth,
    MaxHeight,
    Basis,
    Grow,
    Padding,
    Margin,
    Gap,
    Inset,
    FontSize,
    LetterSpacing,
    TextFill,
    TextStrokeWidth,
    TextStrokePaint,
    TextShadow,
    OutlineLine,
    OutlinePaint,
    BorderFill,
    BorderDash,
    Oval
);

/// The bit of [`Prop::Position`], which is not a style field.
pub(crate) const POSITION: u64 = 1 << 63;
/// The bit of [`Prop::Content`], which is not one either.
pub(crate) const CONTENT: u64 = 1 << 62;

pub(crate) fn mask(prop: Prop) -> u64 {
    use Field as F;
    let fields: &[Field] = match prop {
        Prop::Bg => &[F::Bg],
        Prop::Color => &[
            F::TextColor,
            F::TextFill,
            F::TextStrokeWidth,
            F::TextStrokePaint,
        ],
        Prop::Border => &[F::BorderColor, F::BorderWidth, F::BorderFill, F::BorderDash],
        Prop::Radius => &[F::Radius, F::Smoothing, F::Oval],
        Prop::Shadow => &[F::Shadow, F::TextShadow],
        Prop::Outline => &[F::OutlineLine, F::OutlinePaint],
        Prop::Opacity => &[F::Opacity],
        Prop::Transform => &[
            F::Translate,
            F::Scale,
            F::Rotate,
            F::RotateX,
            F::RotateY,
            F::Perspective,
            F::PerspectiveOrigin,
            F::Origin,
            F::Skew,
            F::Affine,
        ],
        Prop::Filter => &[F::Filter],
        Prop::BackdropFilter => &[F::BackdropFilter, F::BackdropBlur],
        Prop::BackdropBlur => &[F::BackdropBlur],
        Prop::Glass => &[F::Glass],
        Prop::Mask => &[F::Mask],
        #[cfg(feature = "effects")]
        Prop::Effect => &[F::Effects],
        Prop::Clip => &[F::Clip],
        Prop::Width => &[F::Width],
        Prop::Height => &[F::Height],
        Prop::Size => &[
            F::Width,
            F::Height,
            F::MinWidth,
            F::MinHeight,
            F::MaxWidth,
            F::MaxHeight,
            F::Basis,
        ],
        Prop::Padding => &[F::Padding],
        Prop::Margin => &[F::Margin],
        Prop::Gap => &[F::Gap],
        Prop::Inset => &[F::Inset],
        Prop::Grow => &[F::Grow],
        Prop::Font => &[F::FontSize, F::LetterSpacing],
        Prop::Position => return POSITION,
        Prop::Content => return CONTENT,
        Prop::All => return !CONTENT,
    };
    fields.iter().fold(0, |mask, &f| mask | f.bit())
}

fn unit(raw: CompactLength) -> (Unit, f32) {
    match raw.tag() {
        CompactLength::LENGTH_TAG => (Unit::Px, raw.value()),
        CompactLength::PERCENT_TAG => (Unit::Pct, raw.value()),
        _ => match asks(raw) {
            Some(Asked::Whole(share, _)) => (Unit::Pct, share),
            _ => (Unit::Auto, 0.0),
        },
    }
}

fn lengths<const N: usize>(raw: [CompactLength; N]) -> Value {
    let (units, n): (Vec<Unit>, Vec<f32>) = raw.into_iter().map(unit).unzip();
    Value {
        shape: Shape::Lengths(units),
        n,
    }
}

/// The unit and number of the `i`th length of a value.
fn length(value: &Value, i: usize) -> (Unit, f32) {
    let unit = match &value.shape {
        Shape::Lengths(units) => units.get(i).copied(),
        _ => None,
    };
    (
        unit.unwrap_or(Unit::Auto),
        value.n.get(i).copied().unwrap_or(0.0),
    )
}

fn dimension(value: &Value, i: usize) -> ts::Dimension {
    match length(value, i) {
        (Unit::Px, v) => ts::Dimension::length(v.max(0.0)),
        (Unit::Pct, v) => ts::Dimension::percent(v.max(0.0)),
        (Unit::Auto, _) => ts::Dimension::AUTO,
    }
}

fn lpa(value: &Value, i: usize) -> ts::LengthPercentageAuto {
    match length(value, i) {
        (Unit::Px, v) => ts::LengthPercentageAuto::length(v),
        (Unit::Pct, v) => ts::LengthPercentageAuto::percent(v),
        (Unit::Auto, _) => ts::LengthPercentageAuto::AUTO,
    }
}

/// Padding, gaps and borders, which have no `auto` and are never negative.
fn lp(value: &Value, i: usize) -> ts::LengthPercentage {
    match length(value, i) {
        (Unit::Pct, v) => ts::LengthPercentage::percent(v.max(0.0)),
        (_, v) => ts::LengthPercentage::length(v.max(0.0)),
    }
}

fn sides<T: Copy>(r: &taffy::geometry::Rect<T>) -> [T; 4] {
    [r.top, r.right, r.bottom, r.left]
}

fn rect<T>(f: impl Fn(usize) -> T) -> taffy::geometry::Rect<T> {
    taffy::geometry::Rect {
        top: f(0),
        right: f(1),
        bottom: f(2),
        left: f(3),
    }
}

#[cfg(feature = "effects")]
fn effects(p: &PaintStyle) -> Option<&crate::effect::Effects> {
    p.decor()?.effects.as_deref()
}

fn stroke_width(c: &Computed) -> Option<f32> {
    c.look.stroke.as_ref().map(|s| s.width)
}

/// The outline to animate, made if the target style has none any more.
fn stroke_of(c: &mut Computed) -> &mut TextStroke {
    c.look
        .stroke
        .get_or_insert_with(|| TextStroke::new(0.0, Color::TRANSPARENT))
}

/// The radii across, then down. Circular corners have the same both ways.
fn oval(p: &PaintStyle) -> Value {
    let r = p.radius;
    let round = [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(Length::Px);
    let (across, down) = p.oval().map_or((round, round), |o| (o.across, o.down));
    let (units, n) = across
        .into_iter()
        .chain(down)
        .map(|radius| match radius {
            Length::Pct(v) => (Unit::Pct, v),
            Length::Px(v) => (Unit::Px, v),
            Length::Auto | Length::Fr(_) => (Unit::Px, 0.0),
        })
        .unzip();
    Value {
        shape: Shape::Lengths(units),
        n,
    }
}

/// Width, distance and the way of the dashes. No outline has none of it.
fn outline_line(p: &PaintStyle) -> [f32; 3] {
    p.outline()
        .map_or([0.0; 3], |o| [o.width, o.offset, o.moved])
}

/// What an outline is drawn with while it goes away.
fn no_outline() -> Outline {
    Outline::new(0.0, Color::TRANSPARENT)
}

impl Field {
    pub fn bit(self) -> u64 {
        1 << self as u64
    }

    /// Fields that move the picture without changing its content.
    pub fn moves(self) -> bool {
        matches!(
            self,
            Self::Translate
                | Self::Scale
                | Self::Rotate
                | Self::RotateX
                | Self::RotateY
                | Self::Perspective
                | Self::Origin
        )
    }

    /// Whether this is a side whose length only layout can tell: `auto`, a sum, a
    /// range or a size by content.
    pub fn is_auto(self, c: &Computed) -> bool {
        self.side(c).is_some_and(|side| {
            !matches!(
                side.tag(),
                CompactLength::LENGTH_TAG | CompactLength::PERCENT_TAG
            )
        })
    }

    /// The length of a side that is given in pixels.
    pub fn pixels(self, c: &Computed) -> Option<f32> {
        let side = self.side(c)?;
        (side.tag() == CompactLength::LENGTH_TAG).then(|| side.value())
    }

    fn side(self, c: &Computed) -> Option<CompactLength> {
        match self {
            Self::Width => Some(c.layout.size.width.into_raw()),
            Self::Height => Some(c.layout.size.height.into_raw()),
            _ => None,
        }
    }

    /// The distance from the target below which a spring is at rest.
    pub fn rest(self) -> f32 {
        match self {
            Self::Bg | Self::TextColor | Self::BorderColor | Self::Mask => 0.002,
            Self::TextFill | Self::TextStrokePaint | Self::OutlinePaint | Self::BorderFill => 0.002,
            Self::Opacity | Self::Smoothing | Self::Origin => 0.002,
            Self::Scale => 0.001,
            Self::Perspective => 1e-6,
            Self::Grow => 0.001,
            _ => 0.05,
        }
    }

    /// Whether what was set for this field differs.
    // Asked of every field of every moving node in each frame.
    #[inline(always)]
    pub fn changed(self, a: &Computed, b: &Computed) -> bool {
        let (p, q) = (&a.paint, &b.paint);
        let (l, m) = (&a.layout, &b.layout);
        match self {
            Self::Bg => p.bg != q.bg || p.layers() != q.layers(),
            Self::TextColor => a.text.color != b.text.color,
            Self::BorderColor => p.border_colors != q.border_colors,
            Self::BorderWidth => l.border != m.border,
            Self::Radius => p.radius != q.radius,
            Self::Smoothing => p.smoothing != q.smoothing,
            Self::Oval => p.oval() != q.oval(),
            Self::Shadow => p.shadows != q.shadows,
            Self::Opacity => p.opacity != q.opacity,
            Self::Translate => p.translate != q.translate,
            Self::Scale => p.scale != q.scale,
            Self::Rotate => p.rotate != q.rotate,
            Self::RotateX => p.rotate_x != q.rotate_x,
            Self::RotateY => p.rotate_y != q.rotate_y,
            Self::Perspective => p.perspective != q.perspective,
            Self::PerspectiveOrigin => {
                p.extra_transform().perspective_origin != q.extra_transform().perspective_origin
            }
            Self::Origin => p.origin != q.origin,
            Self::Skew => p.extra_transform().skew != q.extra_transform().skew,
            Self::Affine => p.extra_transform().affine != q.extra_transform().affine,
            Self::Filter => p.filters != q.filters,
            Self::BackdropFilter => p.backdrop_filters != q.backdrop_filters,
            Self::BackdropBlur => p.backdrop_blur != q.backdrop_blur,
            Self::Glass => p.glass != q.glass,
            Self::Mask => p.mask() != q.mask(),
            Self::Clip => p.clip() != q.clip(),
            Self::Width => {
                l.size.width != m.size.width || (self.is_auto(b) && p.range(0) != q.range(0))
            }
            Self::Height => {
                l.size.height != m.size.height || (self.is_auto(b) && p.range(1) != q.range(1))
            }
            Self::MinWidth => l.min_size.width != m.min_size.width,
            Self::MinHeight => l.min_size.height != m.min_size.height,
            Self::MaxWidth => l.max_size.width != m.max_size.width,
            Self::MaxHeight => l.max_size.height != m.max_size.height,
            Self::Basis => l.flex_basis != m.flex_basis,
            Self::Grow => l.flex_grow != m.flex_grow,
            Self::Padding => l.padding != m.padding,
            Self::Margin => l.margin != m.margin,
            Self::Gap => l.gap != m.gap,
            Self::Inset => l.inset != m.inset,
            Self::FontSize => a.text.size != b.text.size,
            Self::LetterSpacing => a.text.letter_spacing != b.text.letter_spacing,
            Self::TextFill => a.look.fill != b.look.fill,
            Self::TextStrokeWidth => stroke_width(a) != stroke_width(b),
            Self::TextStrokePaint => {
                a.look.stroke.as_ref().map(|s| &s.paint) != b.look.stroke.as_ref().map(|s| &s.paint)
            }
            Self::TextShadow => a.look.shadows != b.look.shadows,
            #[cfg(feature = "effects")]
            Self::Effects => effects(p) != effects(q),
            Self::BorderFill => p.border_fill() != q.border_fill(),
            Self::BorderDash => p.dash_offset() != q.dash_offset(),
            Self::OutlineLine => outline_line(p) != outline_line(q),
            Self::OutlinePaint => p.outline().map(|o| &o.paint) != q.outline().map(|o| &o.paint),
        }
    }

    /// What a style shows for this field. Unset values resolve to what they
    /// look like: inherited text properties, or nothing.
    pub fn resolve(self, c: &Computed, parent: &Inherited) -> Value {
        let p = &c.paint;
        let l = &c.layout;
        match self {
            Self::Bg if p.layers().is_some() => Value::fixed(),
            Self::Bg => {
                p.bg.as_ref()
                    .map_or_else(|| Value::colors([Color::TRANSPARENT]), Value::background)
            }
            Self::TextColor => Value::colors([c.text.color.unwrap_or(parent.text.color)]),
            Self::BorderColor => {
                let text = c.text.color.unwrap_or(parent.text.color);
                Value::colors(p.border_colors.map(|side| side.unwrap_or(text)))
            }
            Self::BorderWidth => lengths(sides(&l.border).map(ts::LengthPercentage::into_raw)),
            Self::Radius => Value::sizes([
                p.radius.top_left,
                p.radius.top_right,
                p.radius.bottom_right,
                p.radius.bottom_left,
            ]),
            Self::Smoothing => Value::sizes([p.smoothing]),
            Self::Oval => oval(p),
            Self::Shadow => Value::shadows(&p.shadows),
            Self::Opacity => Value {
                shape: Shape::Opacity,
                n: vec![p.opacity],
            },
            Self::Translate => Value::numbers([p.translate.x, p.translate.y]),
            Self::Scale => Value::numbers([p.scale.0, p.scale.1]),
            Self::Rotate => Value::numbers([p.rotate]),
            Self::RotateX => Value::numbers([p.rotate_x]),
            Self::RotateY => Value::numbers([p.rotate_y]),
            // Blended as a strength, so that "no perspective" is zero and not
            // an impossibly close camera.
            Self::Perspective => Value::sizes([if p.perspective > 0.0 {
                p.perspective.recip()
            } else {
                0.0
            }]),
            Self::PerspectiveOrigin => {
                let (x, y) = p.perspective_origin();
                Value::numbers([x, y])
            }
            Self::Origin => Value::numbers([p.origin.0, p.origin.1]),
            Self::Skew => {
                let (x, y) = p.extra_transform().skew;
                Value::numbers([x, y])
            }
            Self::Affine => Value::numbers(p.extra_transform().affine.0),
            Self::Filter => Value::filters(&p.filters.0),
            Self::BackdropFilter => Value::filters(&p.backdrop_filters.0),
            Self::BackdropBlur => Value::sizes([p.backdrop_blur]),
            Self::Glass => {
                let g = p.glass.unwrap_or_default();
                Value::sizes([
                    g.refraction,
                    g.thickness,
                    g.dispersion,
                    g.rim_light,
                    g.noise,
                ])
            }
            Self::Mask => match p.mask().map(|mask| &mask.0) {
                None => Value::colors([Color::WHITE]),
                Some(Paints::One(mask)) => Value::background(mask),
                Some(Paints::Many(_)) => Value::fixed(),
            },
            Self::Clip => p.clip().map_or_else(Value::fixed, Value::clip),
            Self::Width => lengths([l.size.width.into_raw()]),
            Self::Height => lengths([l.size.height.into_raw()]),
            Self::MinWidth => lengths([l.min_size.width.into_raw()]),
            Self::MinHeight => lengths([l.min_size.height.into_raw()]),
            Self::MaxWidth => lengths([l.max_size.width.into_raw()]),
            Self::MaxHeight => lengths([l.max_size.height.into_raw()]),
            Self::Basis => lengths([l.flex_basis.into_raw()]),
            Self::Grow => Value::sizes([l.flex_grow]),
            Self::Padding => lengths(sides(&l.padding).map(ts::LengthPercentage::into_raw)),
            Self::Margin => lengths(sides(&l.margin).map(ts::LengthPercentageAuto::into_raw)),
            Self::Gap => lengths([l.gap.width.into_raw(), l.gap.height.into_raw()]),
            Self::Inset => lengths(sides(&l.inset).map(ts::LengthPercentageAuto::into_raw)),
            Self::FontSize => Value::sizes([c.text.size.unwrap_or(parent.text.size)]),
            Self::LetterSpacing => {
                Value::numbers([c.text.letter_spacing.unwrap_or(parent.text.letter_spacing)])
            }
            // A fill that is not there looks like the text color.
            Self::TextFill => match c.look.fill.as_ref().or_else(|| {
                (c.text.color.is_none())
                    .then_some(parent.look.fill.as_ref())
                    .flatten()
            }) {
                Some(fill) => Value::background(fill),
                None => Value::colors([c.text.color.unwrap_or(parent.text.color)]),
            },
            Self::TextStrokeWidth => Value::sizes([c
                .look
                .stroke
                .as_ref()
                .or(parent.look.stroke.as_ref())
                .map_or(0.0, |s| s.width)]),
            Self::TextStrokePaint => c
                .look
                .stroke
                .as_ref()
                .or(parent.look.stroke.as_ref())
                .map_or_else(
                    || Value::colors([Color::TRANSPARENT]),
                    |s| Value::background(&s.paint),
                ),
            Self::TextShadow => Value::shadows(
                c.look
                    .shadows
                    .as_ref()
                    .or(parent.look.shadows.as_ref())
                    .unwrap_or(&Shadows::default()),
            ),
            // A border without a fill looks like one filled with its color.
            Self::BorderFill => match p.border_fill() {
                Some(fill) => Value::background(fill),
                None => {
                    let text = c.text.color.unwrap_or(parent.text.color);
                    Value::colors([p.border_colors[0].unwrap_or(text)])
                }
            },
            #[cfg(feature = "effects")]
            Self::Effects => Value::effects(effects(p)),
            Self::BorderDash => Value::numbers([p.dash_offset().unwrap_or(0.0)]),
            Self::OutlineLine => Value::numbers(outline_line(p)),
            Self::OutlinePaint => p.outline().map_or_else(
                || Value::colors([Color::TRANSPARENT]),
                |o| Value::background(&o.paint),
            ),
        }
    }

    /// Writes a value of this field into a style.
    pub fn set(self, c: &mut Computed, v: &Value) {
        let at = |i: usize| if i < v.n.len() { v.clamped(i) } else { 0.0 };
        match self {
            Self::Bg => {
                if let Some(bg) = v.to_background() {
                    c.paint.bg = Some(bg);
                }
            }
            Self::TextColor => c.text.color = Some(color_from(&v.n)),
            Self::BorderColor => {
                for (side, n) in c.paint.border_colors.iter_mut().zip(v.n.as_chunks::<4>().0) {
                    *side = Some(color_from(n));
                }
            }
            Self::BorderWidth => c.layout.border = rect(|i| lp(v, i)),
            Self::Radius => c.paint.radius = Corners::new(at(0), at(1), at(2), at(3)),
            Self::Smoothing => c.paint.smoothing = at(0),
            Self::Oval => {
                let radius = |i: usize| match length(v, i) {
                    (Unit::Pct, v) => Length::Pct(v.max(0.0)),
                    (_, v) => Length::Px(v.max(0.0)),
                };
                let oval = OvalCorners {
                    across: std::array::from_fn(radius),
                    down: std::array::from_fn(|i| radius(i + 4)),
                };
                c.paint.set_decor(|d| d.oval = Some(oval));
            }
            Self::Shadow => {
                if let Some(shadows) = v.to_shadows() {
                    c.paint.shadows = shadows;
                }
            }
            Self::Opacity => c.paint.opacity = at(0),
            Self::Translate => c.paint.translate = Point::new(at(0), at(1)),
            Self::Scale => c.paint.scale = (at(0), at(1)),
            Self::Rotate => c.paint.rotate = at(0),
            Self::RotateX => c.paint.rotate_x = at(0),
            Self::RotateY => c.paint.rotate_y = at(0),
            Self::Perspective => {
                c.paint.perspective = if at(0) > 0.0 { at(0).recip() } else { 0.0 };
            }
            Self::PerspectiveOrigin => c.paint.set_perspective_origin((at(0), at(1))),
            Self::Origin => c.paint.origin = (at(0), at(1)),
            Self::Skew => c.paint.set_skew((at(0), at(1))),
            Self::Affine => c.paint.set_affine(Affine(std::array::from_fn(at))),
            Self::Filter => {
                if let Some(filters) = v.to_filters() {
                    c.paint.filters = filters.into();
                }
            }
            Self::BackdropFilter => {
                if let Some(filters) = v.to_filters() {
                    c.paint.backdrop_filters = filters.into();
                }
            }
            Self::BackdropBlur => c.paint.backdrop_blur = at(0),
            Self::Glass => {
                c.paint.glass = Some(Glass {
                    refraction: at(0),
                    thickness: at(1),
                    dispersion: at(2),
                    rim_light: at(3),
                    noise: at(4),
                });
            }
            Self::Mask => {
                if let Some(mask) = v.to_background() {
                    c.paint.set_mask(Some(mask.into()));
                }
            }
            Self::Clip => {
                if let Some(clip) = v.to_clip() {
                    c.paint.set_clip(Some(clip));
                }
            }
            Self::Width => c.layout.size.width = dimension(v, 0),
            Self::Height => c.layout.size.height = dimension(v, 0),
            Self::MinWidth => c.layout.min_size.width = lpa(v, 0),
            Self::MinHeight => c.layout.min_size.height = lpa(v, 0),
            Self::MaxWidth => c.layout.max_size.width = lpa(v, 0),
            Self::MaxHeight => c.layout.max_size.height = lpa(v, 0),
            Self::Basis => c.layout.flex_basis = dimension(v, 0),
            Self::Grow => c.layout.flex_grow = at(0),
            Self::Padding => c.layout.padding = rect(|i| lp(v, i)),
            Self::Margin => c.layout.margin = rect(|i| lpa(v, i)),
            Self::Gap => {
                c.layout.gap = taffy::geometry::Size {
                    width: lp(v, 0),
                    height: lp(v, 1),
                };
            }
            Self::Inset => c.layout.inset = rect(|i| lpa(v, i)),
            Self::FontSize => c.text.size = Some(at(0)),
            Self::LetterSpacing => c.text.letter_spacing = Some(at(0)),
            Self::TextFill => {
                if let Some(fill) = v.to_background() {
                    c.look.fill = Some(fill);
                }
            }
            Self::TextStrokeWidth => stroke_of(c).width = at(0),
            Self::TextStrokePaint => {
                if let Some(paint) = v.to_background() {
                    stroke_of(c).paint = paint;
                }
            }
            Self::TextShadow => {
                if let Some(shadows) = v.to_shadows() {
                    c.look.shadows = Some(shadows);
                }
            }
            Self::BorderFill => {
                if let Some(fill) = v.to_background() {
                    c.paint.set_decor(|d| d.border_fill = Some(fill));
                }
            }
            #[cfg(feature = "effects")]
            Self::Effects => {
                let effects = v.to_effects();
                c.paint.set_decor(|d| d.effects = effects.map(Box::new));
            }
            Self::BorderDash => c.paint.set_decor(|d| d.dash_offset = Some(at(0))),
            Self::OutlineLine => c.paint.set_decor(|d| {
                let outline = d.outline.get_or_insert_with(no_outline);
                (outline.width, outline.offset) = (at(0).max(0.0), at(1));
                outline.moved = at(2);
            }),
            Self::OutlinePaint => {
                if let Some(paint) = v.to_background() {
                    c.paint
                        .set_decor(|d| d.outline.get_or_insert_with(no_outline).paint = paint);
                }
            }
        }
    }
}
