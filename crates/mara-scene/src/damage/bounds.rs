use crate::{Brush, Clip, Filter, GlyphRun, Layer, LineCap, LineJoin, Op, PathPaint, Shape};
use mara_types::{Affine, Homography, IntRect, Rect};

/// Edges stay in floating point until clipping. Input outside the viewport can
/// still contribute through a shadow, a blur, or a projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bounds {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
}

impl Bounds {
    pub(super) const EMPTY: Self = Self::new(
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    pub(super) const ALL: Self = Self::new(
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::INFINITY,
    );

    const fn new(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub(super) fn window((width, height): (u32, u32)) -> Self {
        Self::new(0.0, 0.0, f64::from(width), f64::from(height))
    }

    pub(super) fn from_rect(rect: Rect) -> Self {
        let [x, y, w, h] = [rect.x, rect.y, rect.width, rect.height].map(f64::from);
        if [x, y, w, h].iter().any(|n| !n.is_finite()) {
            Self::ALL
        } else if w < 0.0 || h < 0.0 {
            Self::EMPTY
        } else {
            Self::new(x, y, x + w, y + h)
        }
    }

    pub(super) fn from_pixels(rect: IntRect) -> Self {
        Self::new(
            f64::from(rect.x),
            f64::from(rect.y),
            f64::from(rect.right()),
            f64::from(rect.bottom()),
        )
    }

    pub(super) fn to_pixels(self) -> IntRect {
        IntRect::from_ltrb(
            self.left.floor() as i32,
            self.top.floor() as i32,
            self.right.ceil() as i32,
            self.bottom.ceil() as i32,
        )
    }

    /// Grown to the cells of a grid starting at `within`, but not past it.
    pub(super) fn to_grid(self, within: Self, cell: f64) -> Self {
        let down = |v: f64, from: f64| from + ((v - from) / cell).floor() * cell;
        let up = |v: f64, from: f64| from + ((v - from) / cell).ceil() * cell;
        Self::new(
            down(self.left, within.left),
            down(self.top, within.top),
            up(self.right, within.left),
            up(self.bottom, within.top),
        )
        .intersect(within)
    }

    /// The whole pixels entirely inside.
    pub(super) fn round_in(self) -> Self {
        Self::new(
            self.left.ceil(),
            self.top.ceil(),
            self.right.floor(),
            self.bottom.floor(),
        )
    }

    pub(super) fn round_out(self) -> Self {
        Self::new(
            self.left.floor(),
            self.top.floor(),
            self.right.ceil(),
            self.bottom.ceil(),
        )
    }

    pub(super) fn has_area(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }

    fn is_reversed(self) -> bool {
        self.left > self.right || self.top > self.bottom
    }

    pub(super) fn intersect(self, other: Self) -> Self {
        Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    pub(super) fn union(self, other: Self) -> Self {
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }

    pub(super) fn contains(self, other: Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    pub(super) fn area(self) -> f64 {
        if self.has_area() {
            (self.right - self.left) * (self.bottom - self.top)
        } else {
            0.0
        }
    }

    pub(super) fn translate(self, x: f64, y: f64) -> Self {
        if x.is_finite() && y.is_finite() {
            Self::new(self.left + x, self.top + y, self.right + x, self.bottom + y)
        } else {
            Self::ALL
        }
    }

    pub(super) fn outset(self, amount: f64) -> Self {
        Reach::uniform(amount).apply(self)
    }

    fn corners(self) -> [(f64, f64); 4] {
        [
            (self.left, self.top),
            (self.right, self.top),
            (self.right, self.bottom),
            (self.left, self.bottom),
        ]
    }

    fn enclosing(points: [(f64, f64); 4]) -> Self {
        let mut bounds = Self::EMPTY;
        for (x, y) in points {
            if !x.is_finite() || !y.is_finite() {
                return Self::ALL;
            }
            bounds = bounds.union(Self::new(x, y, x, y));
        }
        bounds
    }

    fn affine(self, transform: Affine) -> Self {
        if self.is_reversed() || transform == Affine::IDENTITY {
            return self;
        }
        let [a, b, c, d, e, f] = transform.0.map(f64::from);
        Self::enclosing(
            self.corners()
                .map(|(x, y)| (a * x + c * y + e, b * x + d * y + f)),
        )
    }

    fn project(self, transform: Homography) -> Self {
        if self.is_reversed() || transform == Homography::IDENTITY {
            return self;
        }
        let [a, b, c, d, e, f, g, h, i] = transform.0.map(f64::from);
        let corners = self.corners();
        let w = corners.map(|(x, y)| g * x + h * y + i);
        if !(w.iter().all(|w| *w > 0.0) || w.iter().all(|w| *w < 0.0)) {
            return Self::ALL;
        }
        Self::enclosing(std::array::from_fn(|index| {
            let (x, y) = corners[index];
            (
                (a * x + b * y + c) / w[index],
                (d * x + e * y + f) / w[index],
            )
        }))
    }
}

/// Directional support of a filter chain, including the original image for drop shadows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Reach {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Reach {
    fn uniform(amount: f64) -> Self {
        Self {
            left: amount,
            top: amount,
            right: amount,
            bottom: amount,
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            left: self.left + other.left,
            top: self.top + other.top,
            right: self.right + other.right,
            bottom: self.bottom + other.bottom,
        }
    }

    fn reversed(self) -> Self {
        Self {
            left: self.right,
            top: self.bottom,
            right: self.left,
            bottom: self.top,
        }
    }

    fn filters(filters: &[Filter]) -> Self {
        filters.iter().fold(Self::default(), |reach, filter| {
            let next = match *filter {
                Filter::Blur(sigma) => Self::uniform(blur_radius(sigma)),
                Filter::DropShadow { offset, blur, .. }
                    if offset.x.is_finite() && offset.y.is_finite() =>
                {
                    let radius = blur_radius(blur);
                    let (x, y) = (f64::from(offset.x), f64::from(offset.y));
                    Self {
                        left: (radius - x).ceil().max(0.0),
                        top: (radius - y).ceil().max(0.0),
                        right: (radius + x).ceil().max(0.0),
                        bottom: (radius + y).ceil().max(0.0),
                    }
                }
                Filter::DropShadow { .. } => Self::uniform(f64::INFINITY),
                _ => Self::default(),
            };
            reach.plus(next)
        })
    }

    pub(super) fn apply(self, bounds: Bounds) -> Bounds {
        if bounds.is_reversed() {
            return bounds;
        }
        Bounds::new(
            bounds.left - self.left,
            bounds.top - self.top,
            bounds.right + self.right,
            bounds.bottom + self.bottom,
        )
    }
}

fn blur_radius(sigma: f32) -> f64 {
    if sigma.is_finite() {
        (f64::from(sigma.max(0.0)) * 3.0).ceil()
    } else {
        f64::INFINITY
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct LayerBounds {
    /// Nothing inside shows outside this, in the layer's own space.
    pub(super) clip: Bounds,
    /// Pixels the layer's clip covers fully.
    pub(super) solid: Bounds,
    /// The group is only blended over what is below (opacity or nothing), so
    /// its content keeps moving with it.
    pub(super) plain: bool,
    pub(super) opaque: bool,
    pub(super) projected: bool,
    pub(super) input: Bounds,
    pub(super) output: Bounds,
    pub(super) filters: Option<Reach>,
    pub(super) group_wide: bool,
    pub(super) backdrop: Option<(Bounds, Bounds)>,
    pub(super) rim: Rim,
}

/// Where a renderer may blend the clip's edge for all draws together, which
/// rounds a little differently from blending them one by one. Whether it does
/// depends on what is drawn there, so these places are repainted as a whole.
#[derive(Clone, Copy, Debug)]
pub(super) enum Rim {
    None,
    /// The squares of the round corners of a box on whole pixels.
    Corners([Bounds; 4]),
    /// Any other edge, in tiles of 16 pixels from this corner.
    Tiles(Bounds),
}

impl Rim {
    fn of(clip: Option<&Clip>) -> Self {
        let shape = match clip {
            None => return Self::None,
            Some(Clip::Path(path, _)) => {
                return path.bounds().map_or(Self::None, |b| {
                    Self::Tiles(Bounds::from_rect(b).round_out())
                });
            }
            Some(Clip::Shape(shape)) => shape,
        };
        let rect = Bounds::from_rect(shape.rect);
        if rect != rect.round_out() {
            return Self::Tiles(rect.round_out());
        }
        let r = shape.radii;
        let radii = [r.top_left, r.top_right, r.bottom_right, r.bottom_left];
        if radii.iter().all(|&r| r <= 0.0) {
            return Self::None;
        }
        let reach = 1.0 + f64::from(shape.smoothing.clamp(0.0, 1.0));
        let [tl, tr, br, bl] = radii.map(|r| (f64::from(r.max(0.0)) * reach).ceil());
        let Bounds {
            left: x0,
            top: y0,
            right: x1,
            bottom: y1,
        } = rect;
        Self::Corners(
            [
                Bounds::new(x0, y0, x0 + tl, y0 + tl),
                Bounds::new(x1 - tr, y0, x1, y0 + tr),
                Bounds::new(x1 - br, y1 - br, x1, y1),
                Bounds::new(x0, y1 - bl, x0 + bl, y1),
            ]
            .map(|corner| corner.intersect(rect)),
        )
    }
}

impl LayerBounds {
    pub(super) fn new(layer: &Layer) -> Self {
        let bounds = Bounds::from_rect(layer.bounds).round_out();
        let reach = Reach::filters(&layer.filters);
        let backdrop = layer.backdrop.as_ref().map(|backdrop| {
            let shape = Bounds::from_rect(backdrop.shape.rect).outset(1.0);
            let glass = backdrop.glass.as_ref().map_or(0.0, |glass| {
                [glass.refraction, glass.thickness, glass.dispersion]
                    .iter()
                    .map(|n| f64::from(n.abs()))
                    .sum::<f64>()
                    + 1.0
            });
            let glass = if glass.is_finite() {
                glass.ceil()
            } else {
                f64::INFINITY
            };
            let output = shape.outset(glass).intersect(bounds);
            #[cfg(feature = "effects")]
            let halo = backdrop.effect_halo().filter(|&halo| halo != i32::MAX);
            #[cfg(not(feature = "effects"))]
            let halo: Option<i32> = None;
            let input = if let Some(halo) = halo {
                Reach::filters(&backdrop.filters)
                    .reversed()
                    .apply(shape.outset(glass + f64::from(halo)))
            } else if backdrop.shader.is_some() {
                // A custom sampler has no declared reach.
                Bounds::ALL
            } else {
                Reach::filters(&backdrop.filters)
                    .reversed()
                    .apply(shape.outset(glass))
            };
            (input.round_out(), output.round_out())
        });
        let input = reach.reversed().apply(bounds);
        let output = reach.apply(bounds);
        let output = if let Some(projection) = layer.projection {
            output.union(output.project(projection).outset(1.0))
        } else {
            output
        };
        let plain = !layer.isolated
            && layer.backdrop.is_none()
            && layer.filters.is_empty()
            && layer.mask.is_none()
            && layer.projection.is_none()
            && layer.blend == crate::BlendMode::Normal;
        let solid = match &layer.clip {
            None => Bounds::from_rect(layer.bounds).round_in(),
            Some(Clip::Shape(shape)) => solid_part(shape)
                .intersect(Bounds::from_rect(layer.bounds))
                .round_in(),
            Some(Clip::Path(..)) => Bounds::EMPTY,
        };
        Self {
            clip: Bounds::from_rect(layer.bounds).round_out(),
            solid,
            plain,
            opaque: layer.opacity >= 1.0,
            projected: layer.projection.is_some(),
            input,
            output: output.round_out(),
            filters: (!layer.filters.is_empty()).then_some(reach),
            group_wide: layer.projection.is_some() || layer.mask.is_some(),
            backdrop,
            rim: Rim::of(layer.clip.as_ref()),
        }
    }
}

/// A rectangle every pixel of which a shape covers fully: the box without the
/// corners' rows and columns.
fn solid_part(shape: &Shape) -> Bounds {
    let r = shape.radii;
    let corner = |a: f32, b: f32| f64::from(a.max(b).max(0.0));
    // A squircle's corner reaches further along its edges than a circle's.
    let reach = 1.0 + f64::from(shape.smoothing.clamp(0.0, 1.0));
    let top = corner(r.top_left, r.top_right) * reach;
    let bottom = corner(r.bottom_left, r.bottom_right) * reach;
    let rect = Bounds::from_rect(shape.rect);
    Bounds::new(rect.left, rect.top + top, rect.right, rect.bottom - bottom)
}

/// [`Bounds`] rounded out to whole pixels, at half the size, for the record
/// kept per operation. Whole numbers this small are exact, and infinities stay.
#[derive(Clone, Copy, Debug)]
pub(super) struct Packed([f32; 4]);

impl Packed {
    pub(super) fn new(b: Bounds) -> Self {
        let b = b.round_out();
        Self([b.left, b.top, b.right, b.bottom].map(|v| v as f32))
    }

    pub(super) fn get(self) -> Bounds {
        let [left, top, right, bottom] = self.0.map(f64::from);
        Bounds::new(left, top, right, bottom)
    }
}

/// What is known about the inside of a drawing, in whole pixels. A rectangle
/// can only be filled with one color and a border only be hollow, so one field
/// per operation holds either.
#[derive(Clone, Copy, Debug)]
pub(super) enum Inside {
    Unknown,
    /// Certainly one color, fully covered.
    Solid {
        area: IntRect,
        opaque: bool,
    },
    /// Certainly untouched: inside a border ring.
    Hole(IntRect),
}

impl Inside {
    pub(super) fn solid(self) -> Option<(Bounds, bool)> {
        match self {
            Self::Solid { area, opaque } => Some((Bounds::from_pixels(area), opaque)),
            _ => None,
        }
    }

    pub(super) fn hole(self) -> Bounds {
        match self {
            Self::Hole(area) => Bounds::from_pixels(area),
            _ => Bounds::EMPTY,
        }
    }
}

pub(super) fn inside(op: &Op) -> Inside {
    match op {
        Op::Rect(o) if o.transform == Affine::IDENTITY => match o.brush {
            Brush::Solid(color) => Inside::Solid {
                area: solid_part(&o.shape).round_in().to_pixels(),
                opaque: color.a >= 1.0,
            },
            _ => Inside::Unknown,
        },
        Op::Border(o) if o.transform == Affine::IDENTITY => {
            let widths = [o.widths.top, o.widths.right, o.widths.bottom, o.widths.left];
            let width = widths.into_iter().map(magnitude).fold(0.0, f64::max);
            Inside::Hole(solid_part(&o.shape).outset(-width).round_in().to_pixels())
        }
        _ => Inside::Unknown,
    }
}

pub(super) fn draw_bounds(op: &Op) -> Bounds {
    let (local, transform) = match op {
        Op::Rect(op) => (Bounds::from_rect(op.shape.rect), op.transform),
        Op::Border(op) => {
            let widths = [
                op.widths.top,
                op.widths.right,
                op.widths.bottom,
                op.widths.left,
            ];
            let border = widths.into_iter().map(magnitude).fold(0.0, f64::max);
            (
                Bounds::from_rect(op.shape.rect).outset(border),
                op.transform,
            )
        }
        Op::Shadow(op) => {
            let shape = Bounds::from_rect(op.shape.rect);
            if op.inset {
                (shape, op.transform)
            } else {
                let shadow = shape
                    .outset(magnitude(op.spread))
                    .translate(f64::from(op.offset.x), f64::from(op.offset.y));
                // Include both conventions for blur under a scale: local and device sigma.
                let radius = blur_radius(op.blur);
                return shadow
                    .outset(radius)
                    .affine(op.transform)
                    .union(shadow.affine(op.transform).outset(radius))
                    .outset(1.0)
                    .round_out();
            }
        }
        Op::Path(op) => {
            let mut bounds = op.path.bounds().map_or(Bounds::EMPTY, Bounds::from_rect);
            if let PathPaint::Stroke(stroke) = &op.paint {
                let cap = if stroke.cap == LineCap::Square {
                    2.0_f64.sqrt()
                } else {
                    1.0
                };
                let join = if stroke.join == LineJoin::Miter {
                    magnitude(stroke.miter_limit)
                } else {
                    1.0
                };
                bounds = bounds.outset(magnitude(stroke.width) * 0.5 * cap.max(join));
            }
            (bounds, op.transform)
        }
        Op::Glyphs(run) => (glyph_bounds(run), run.transform),
        Op::Image(op) => (Bounds::from_rect(op.dest.rect), op.transform),
        Op::Video(op) => (Bounds::from_rect(op.dest.rect), op.transform),
        #[cfg(feature = "3d")]
        Op::Space(op) => (Bounds::from_rect(op.dest.rect), op.transform),
        #[cfg(feature = "effects")]
        Op::Shader(op) if layer_halo(op).is_some() => return Bounds::ALL,
        Op::Shader(op) => (Bounds::from_rect(op.shape.rect), op.transform),
        Op::PushLayer(_) | Op::PopLayer => return Bounds::EMPTY,
    };
    local.affine(transform).outset(1.0).round_out()
}

fn magnitude(value: f32) -> f64 {
    if value.is_finite() {
        f64::from(value.abs())
    } else {
        f64::INFINITY
    }
}

fn glyph_bounds(run: &GlyphRun) -> Bounds {
    // The scene has no font metrics. Allow four ems on every side of each
    // baseline origin, plus the synthetic shear, rounding, bold and LCD fringe.
    let vertical = 4.0 * magnitude(run.size) + 2.0;
    let horizontal = vertical * (1.0 + magnitude(run.skew));
    let mut bounds = Bounds::EMPTY;
    for glyph in run.glyphs.iter() {
        let (x, y) = (f64::from(glyph.x), f64::from(glyph.y));
        if !x.is_finite() || !y.is_finite() {
            return Bounds::ALL;
        }
        bounds = bounds.union(Bounds::new(
            x - horizontal,
            y - vertical,
            x + horizontal,
            y + vertical,
        ));
    }
    bounds
}

/// How far an effect reads that changes the layer around it, in whole pixels.
#[cfg(feature = "effects")]
pub(super) fn layer_halo(op: &crate::ShaderOp) -> Option<i32> {
    let element = op.effect.element.as_ref()?;
    (element.input == crate::effect::EffectInput::Layer).then(|| element.halo())
}
