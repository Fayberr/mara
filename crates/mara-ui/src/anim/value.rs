//! Style values as lists of numbers, so that one kind of animation fits all.

use crate::style::{
    Background, ClipData, ClipShape, Gradient, GradientKind, GradientSpace, HueArc, Shadow,
    Shadows, Stops, StopsData,
};
use crate::units::{Edges, Length};
use mara_scene::{ExtendMode, FillRule, Filter, GradientStop, RgbaMatrix};
use mara_types::{Color, Corners, Point};
use std::sync::Arc;

/// The unit of one length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    Px,
    Pct,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilterKind {
    Blur,
    Brightness,
    Contrast,
    Saturate,
    HueRotate,
    Grayscale,
    Sepia,
    Invert,
    DropShadow,
    Matrix,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ClipAnim {
    Circle {
        radius: Unit,
        cx: Unit,
        cy: Unit,
    },
    Ellipse {
        rx: Unit,
        ry: Unit,
        cx: Unit,
        cy: Unit,
    },
    Inset {
        edges: [Unit; 4],
    },
    Polygon {
        units: Vec<(Unit, Unit)>,
        rule: FillRule,
    },
}

/// What the numbers of a [`Value`] mean.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    /// Plain numbers that may be anything.
    Numbers,
    /// Numbers that may not go below zero.
    Sizes,
    Opacity,
    /// Premultiplied colors, four numbers each.
    Colors,
    Lengths(Vec<Unit>),
    Gradient {
        kind: u8,
        space: GradientSpace,
        extend: ExtendMode,
        hue: HueArc,
        stops: usize,
    },
    /// Whether each shadow is inset.
    Shadows(Vec<bool>),
    Filters(Vec<FilterKind>),
    Clip(ClipAnim),
    /// The parameters of these effects.
    #[cfg(feature = "effects")]
    Effects(SameEffects),
    /// Something that cannot be blended, such as an image.
    Fixed,
}

/// Effects that are the same if only their parameters differ.
#[cfg(feature = "effects")]
#[derive(Clone, Debug)]
pub(crate) struct SameEffects(crate::effect::Effects);

#[cfg(feature = "effects")]
impl PartialEq for SameEffects {
    fn eq(&self, other: &Self) -> bool {
        self.0.same_kind(&other.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Value {
    pub shape: Shape,
    pub n: Vec<f32>,
}

pub(crate) fn premultiplied(c: Color) -> [f32; 4] {
    [c.r * c.a, c.g * c.a, c.b * c.a, c.a]
}

pub(crate) fn color_from(n: &[f32]) -> Color {
    let a = n[3].clamp(0.0, 1.0);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let channel = |v: f32| (v / n[3]).clamp(0.0, 1.0);
    Color::new(channel(n[0]), channel(n[1]), channel(n[2]), a)
}

impl Value {
    pub fn numbers(n: impl Into<Vec<f32>>) -> Self {
        Self {
            shape: Shape::Numbers,
            n: n.into(),
        }
    }

    pub fn sizes(n: impl Into<Vec<f32>>) -> Self {
        Self {
            shape: Shape::Sizes,
            n: n.into(),
        }
    }

    pub fn colors(colors: impl IntoIterator<Item = Color>) -> Self {
        Self {
            shape: Shape::Colors,
            n: colors.into_iter().flat_map(premultiplied).collect(),
        }
    }

    pub fn fixed() -> Self {
        Self {
            shape: Shape::Fixed,
            n: Vec::new(),
        }
    }

    /// Numbers clamped to what the shape allows: springs overshoot.
    pub fn clamped(&self, i: usize) -> f32 {
        let v = self.n[i];
        match &self.shape {
            Shape::Sizes => v.max(0.0),
            Shape::Opacity => v.clamp(0.0, 1.0),
            Shape::Clip(ClipAnim::Circle { .. }) if i == 0 => v.max(0.0),
            Shape::Clip(ClipAnim::Ellipse { .. }) if i < 2 => v.max(0.0),
            Shape::Clip(ClipAnim::Inset { .. }) if (4..8).contains(&i) => v.max(0.0),
            Shape::Clip(ClipAnim::Inset { .. }) if i == 8 => v.clamp(0.0, 1.0),
            _ => v,
        }
    }

    pub fn clip(clip: &ClipShape) -> Self {
        let Some(data) = clip.0.as_deref() else {
            return Self::fixed();
        };
        let len_pair = |l: Length| match l {
            Length::Px(v) => (Unit::Px, v),
            Length::Pct(v) => (Unit::Pct, v),
            Length::Auto | Length::Fr(_) => (Unit::Auto, 0.0),
        };
        match data {
            ClipData::Circle {
                radius,
                center: (cx, cy),
            } => {
                let (ru, rv) = len_pair(*radius);
                let (xu, xv) = len_pair(*cx);
                let (yu, yv) = len_pair(*cy);
                Self {
                    shape: Shape::Clip(ClipAnim::Circle {
                        radius: ru,
                        cx: xu,
                        cy: yu,
                    }),
                    n: vec![rv, xv, yv],
                }
            }
            ClipData::Ellipse {
                rx,
                ry,
                center: (cx, cy),
            } => {
                let (rxu, rxv) = len_pair(*rx);
                let (ryu, ryv) = len_pair(*ry);
                let (xu, xv) = len_pair(*cx);
                let (yu, yv) = len_pair(*cy);
                Self {
                    shape: Shape::Clip(ClipAnim::Ellipse {
                        rx: rxu,
                        ry: ryu,
                        cx: xu,
                        cy: yu,
                    }),
                    n: vec![rxv, ryv, xv, yv],
                }
            }
            ClipData::Inset {
                edges,
                radii,
                smoothing,
            } => {
                let (tu, tv) = len_pair(edges.top);
                let (ru, rv) = len_pair(edges.right);
                let (bu, bv) = len_pair(edges.bottom);
                let (lu, lv) = len_pair(edges.left);
                Self {
                    shape: Shape::Clip(ClipAnim::Inset {
                        edges: [tu, ru, bu, lu],
                    }),
                    n: vec![
                        tv,
                        rv,
                        bv,
                        lv,
                        radii.top_left,
                        radii.top_right,
                        radii.bottom_right,
                        radii.bottom_left,
                        *smoothing,
                    ],
                }
            }
            ClipData::Polygon { points, rule } => {
                let mut units = Vec::with_capacity(points.len());
                let mut n = Vec::with_capacity(points.len() * 2);
                for &(x, y) in points.iter() {
                    let (xu, xv) = len_pair(x);
                    let (yu, yv) = len_pair(y);
                    units.push((xu, yu));
                    n.push(xv);
                    n.push(yv);
                }
                Self {
                    shape: Shape::Clip(ClipAnim::Polygon { units, rule: *rule }),
                    n,
                }
            }
            ClipData::Path { .. } => Self::fixed(),
        }
    }

    pub fn to_clip(&self) -> Option<ClipShape> {
        let Shape::Clip(kind) = &self.shape else {
            return None;
        };
        let to_len = |u: Unit, v: f32| match u {
            Unit::Px => Length::Px(v),
            Unit::Pct => Length::Pct(v),
            Unit::Auto => Length::Auto,
        };
        let data = match kind {
            ClipAnim::Circle { radius, cx, cy } => ClipData::Circle {
                radius: to_len(*radius, self.clamped(0)),
                center: (to_len(*cx, self.n[1]), to_len(*cy, self.n[2])),
            },
            ClipAnim::Ellipse { rx, ry, cx, cy } => ClipData::Ellipse {
                rx: to_len(*rx, self.clamped(0)),
                ry: to_len(*ry, self.clamped(1)),
                center: (to_len(*cx, self.n[2]), to_len(*cy, self.n[3])),
            },
            ClipAnim::Inset { edges } => ClipData::Inset {
                edges: Edges {
                    top: to_len(edges[0], self.n[0]),
                    right: to_len(edges[1], self.n[1]),
                    bottom: to_len(edges[2], self.n[2]),
                    left: to_len(edges[3], self.n[3]),
                },
                radii: Corners::new(
                    self.clamped(4),
                    self.clamped(5),
                    self.clamped(6),
                    self.clamped(7),
                ),
                smoothing: self.clamped(8),
            },
            ClipAnim::Polygon { units, rule } => {
                let points = units
                    .iter()
                    .enumerate()
                    .map(|(i, &(xu, yu))| {
                        (to_len(xu, self.n[i * 2]), to_len(yu, self.n[i * 2 + 1]))
                    })
                    .collect();
                ClipData::Polygon {
                    points,
                    rule: *rule,
                }
            }
        };
        Some(ClipShape(Some(std::rc::Rc::new(data))))
    }

    #[cfg(feature = "effects")]
    pub fn effects(effects: Option<&crate::effect::Effects>) -> Self {
        let effects = effects.cloned().unwrap_or_default();
        Self {
            n: effects.values(),
            shape: Shape::Effects(SameEffects(effects)),
        }
    }

    #[cfg(feature = "effects")]
    pub fn to_effects(&self) -> Option<crate::effect::Effects> {
        let Shape::Effects(SameEffects(effects)) = &self.shape else {
            return None;
        };
        let effects = effects.with_values(&self.n);
        (effects != crate::effect::Effects::default()).then_some(effects)
    }

    pub fn background(bg: &Background) -> Self {
        match bg {
            Background::Color(c) => Self::colors([*c]),
            Background::Gradient(g) => {
                let StopsData::Normalized(stops) = &*g.stops.0 else {
                    return Self::fixed();
                };
                let (kind, mut n) = match &g.kind {
                    GradientKind::Linear { angle } => (0, vec![*angle, 0.0, 0.0, 0.0]),
                    GradientKind::Radial { center, radius } => {
                        (1, vec![center.0, center.1, *radius, 0.0])
                    }
                    GradientKind::Conic { center, angle } => {
                        (2, vec![center.0, center.1, *angle, 0.0])
                    }
                    GradientKind::Custom(_) => return Self::fixed(),
                };
                for stop in stops {
                    n.push(stop.offset);
                    n.extend(premultiplied(stop.color));
                }
                Self {
                    shape: Shape::Gradient {
                        kind,
                        space: g.space,
                        extend: g.extend,
                        hue: g.hue,
                        stops: stops.len(),
                    },
                    n,
                }
            }
            Background::Image(_) => Self::fixed(),
        }
    }

    /// The background these numbers describe, if they are one.
    pub fn to_background(&self) -> Option<Background> {
        match self.shape {
            Shape::Colors => Some(Background::Color(color_from(&self.n))),
            Shape::Gradient {
                kind,
                space,
                extend,
                hue,
                ..
            } => {
                let n = &self.n;
                let kind = match kind {
                    0 => GradientKind::Linear { angle: n[0] },
                    1 => GradientKind::Radial {
                        center: (n[0], n[1]),
                        radius: n[2].max(0.0),
                    },
                    _ => GradientKind::Conic {
                        center: (n[0], n[1]),
                        angle: n[2],
                    },
                };
                let stops = n[4..]
                    .as_chunks::<5>()
                    .0
                    .iter()
                    .map(|s| GradientStop::new(s[0].clamp(0.0, 1.0), color_from(&s[1..])))
                    .collect();
                Some(Background::Gradient(Gradient {
                    kind,
                    stops: Stops(Arc::new(StopsData::Normalized(stops))),
                    space,
                    extend,
                    hue,
                }))
            }
            _ => None,
        }
    }

    pub fn shadows(shadows: &Shadows) -> Self {
        let mut n = Vec::with_capacity(shadows.0.len() * 8);
        for s in shadows.0.iter() {
            n.extend([s.offset.x, s.offset.y, s.blur, s.spread]);
            n.extend(premultiplied(s.color));
        }
        Self {
            shape: Shape::Shadows(shadows.0.iter().map(|s| s.inset).collect()),
            n,
        }
    }

    pub fn to_shadows(&self) -> Option<Shadows> {
        let Shape::Shadows(inset) = &self.shape else {
            return None;
        };
        let list: Vec<Shadow> = self
            .n
            .as_chunks::<8>()
            .0
            .iter()
            .zip(inset)
            .map(|(n, &inset)| Shadow {
                offset: Point::new(n[0], n[1]),
                blur: n[2].max(0.0),
                spread: n[3],
                color: color_from(&n[4..]),
                inset,
            })
            .collect();
        Some(list.into())
    }

    pub fn filters(filters: &[Filter]) -> Self {
        let mut kinds = Vec::with_capacity(filters.len());
        let mut n = Vec::new();
        for filter in filters {
            let (kind, amount) = match *filter {
                Filter::Blur(v) => (FilterKind::Blur, v),
                Filter::Brightness(v) => (FilterKind::Brightness, v),
                Filter::Contrast(v) => (FilterKind::Contrast, v),
                Filter::Saturate(v) => (FilterKind::Saturate, v),
                Filter::HueRotate(v) => (FilterKind::HueRotate, v),
                Filter::Sepia(v) => (FilterKind::Sepia, v),
                Filter::Grayscale(v) => (FilterKind::Grayscale, v),
                Filter::Invert(v) => (FilterKind::Invert, v),
                Filter::DropShadow {
                    offset,
                    blur,
                    color,
                } => {
                    kinds.push(FilterKind::DropShadow);
                    n.extend([offset.x, offset.y, blur]);
                    n.extend(premultiplied(color));
                    continue;
                }
                Filter::Matrix(matrix) => {
                    kinds.push(FilterKind::Matrix);
                    n.extend(matrix.rows().as_flattened());
                    continue;
                }
            };
            kinds.push(kind);
            n.push(amount);
        }
        Self {
            shape: Shape::Filters(kinds),
            n,
        }
    }

    pub fn to_filters(&self) -> Option<Vec<Filter>> {
        let Shape::Filters(kinds) = &self.shape else {
            return None;
        };
        let mut n = self.n.iter().copied();
        let mut next = || n.next().unwrap_or(0.0);
        Some(
            kinds
                .iter()
                .map(|kind| match kind {
                    FilterKind::Blur => Filter::Blur(next().max(0.0)),
                    FilterKind::Brightness => Filter::Brightness(next().max(0.0)),
                    FilterKind::Contrast => Filter::Contrast(next().max(0.0)),
                    FilterKind::Saturate => Filter::Saturate(next().max(0.0)),
                    FilterKind::HueRotate => Filter::HueRotate(next()),
                    FilterKind::Sepia => Filter::Sepia(next().clamp(0.0, 1.0)),
                    FilterKind::Grayscale => Filter::Grayscale(next().clamp(0.0, 1.0)),
                    FilterKind::Invert => Filter::Invert(next().clamp(0.0, 1.0)),
                    FilterKind::DropShadow => {
                        let offset = Point::new(next(), next());
                        let blur = next().max(0.0);
                        let color = color_from(&[next(), next(), next(), next()]);
                        Filter::DropShadow {
                            offset,
                            blur,
                            color,
                        }
                    }
                    FilterKind::Matrix => {
                        Filter::Matrix(RgbaMatrix::new(std::array::from_fn(|_| {
                            std::array::from_fn(|_| next())
                        })))
                    }
                })
                .collect(),
        )
    }
}

/// The values of a filter that changes nothing.
fn identity(kind: FilterKind) -> &'static [f32] {
    match kind {
        FilterKind::Brightness | FilterKind::Contrast | FilterKind::Saturate => &[1.0],
        FilterKind::DropShadow => &[0.0; 7],
        FilterKind::Matrix => &[
            1.0, 0.0, 0.0, 0.0, 0.0, // Red
            0.0, 1.0, 0.0, 0.0, 0.0, // Green
            0.0, 0.0, 1.0, 0.0, 0.0, // Blue
            0.0, 0.0, 0.0, 1.0, 0.0, // Alpha
        ],
        _ => &[0.0],
    }
}

/// Brings two values to the same shape the way CSS does, padding the shorter
/// list with entries that have no effect. `false` if they cannot be blended.
pub(crate) fn align(from: &mut Value, to: &mut Value) -> bool {
    if from.shape == Shape::Fixed || to.shape == Shape::Fixed {
        return false;
    }
    if from.shape == to.shape {
        return from.n.len() == to.n.len();
    }
    match (&from.shape, &to.shape) {
        // A solid color is a gradient with one color everywhere.
        (Shape::Colors, Shape::Gradient { .. }) if from.n.len() == 4 => *from = solid(from, to),
        (Shape::Gradient { .. }, Shape::Colors) if to.n.len() == 4 => *to = solid(to, from),
        (Shape::Shadows(a), Shape::Shadows(b)) => {
            let shared = a.len().min(b.len());
            if a[..shared] != b[..shared] {
                return false;
            }
            let (short, long) = if a.len() < b.len() {
                (&mut *from, &*to)
            } else {
                (&mut *to, &*from)
            };
            short.n.resize(long.n.len(), 0.0);
            short.shape = long.shape.clone();
        }
        (Shape::Filters(a), Shape::Filters(b)) => {
            let shared = a.len().min(b.len());
            if a[..shared] != b[..shared] {
                return false;
            }
            let from_is_shorter = a.len() < b.len();
            let longer = if from_is_shorter { b } else { a }.clone();
            let short = if from_is_shorter {
                &mut *from
            } else {
                &mut *to
            };
            for &kind in &longer[shared..] {
                short.n.extend_from_slice(identity(kind));
            }
            short.shape = Shape::Filters(longer);
        }
        _ => return false,
    }
    from.shape == to.shape && from.n.len() == to.n.len()
}

fn solid(color: &Value, like: &Value) -> Value {
    let mut out = like.clone();
    for stop in out.n[4..].as_chunks_mut::<5>().0 {
        stop[1..].copy_from_slice(&color.n);
    }
    out
}
