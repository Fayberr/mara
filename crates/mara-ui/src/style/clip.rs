//! Geometric clipping shapes resolved against an element's border box.

use super::clip_place::keep_straight_edges;
use crate::units::{Edges, Length, pct};
use mara_scene::{FillRule, Path, Shape};
use mara_types::{Affine, Corners, Point, Rect, Size};
use std::fmt;
use std::rc::Rc;

const K_CIRCLE: f32 = 0.552_284_8;

/// A shape builder closure from an element's logical border-box size to a path.
pub(crate) struct ClipPathFn(pub(crate) Box<dyn Fn(Size) -> Path + 'static>);

impl fmt::Debug for ClipPathFn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<clip path>")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ClipData {
    Circle {
        radius: Length,
        center: (Length, Length),
    },
    Ellipse {
        rx: Length,
        ry: Length,
        center: (Length, Length),
    },
    Inset {
        edges: Edges,
        radii: Corners,
        smoothing: f32,
    },
    Polygon {
        points: Rc<[(Length, Length)]>,
        rule: FillRule,
    },
    Path {
        build: Rc<ClipPathFn>,
        rule: FillRule,
    },
}

impl PartialEq for ClipPathFn {
    fn eq(&self, _other: &Self) -> bool {
        // Callers compare the wrapping Rc with ptr_eq.
        false
    }
}

/// An element's clip geometry, resolved against its border box size.
///
/// Use [`circle`](Self::circle), [`ellipse`](Self::ellipse),
/// [`inset`](Self::inset), [`polygon`](Self::polygon), or [`path`](Self::path)
/// and pass it to [`Styled::clip`](crate::Styled::clip) or
/// [`Styled::clip_rx`](crate::Styled::clip_rx). Lengths may be logical pixels
/// or [`pct`](crate::pct); negative insets and coordinates outside the box
/// expand the clipped region beyond the element's edges.
///
/// A [`NativeView`](mara_scene::host::native::NativeView) placed under a
/// non-rectangular, non-rounded path clip cannot be masked by the host and
/// receives `placement: None` (hidden).
///
/// ```
/// use mara_ui::prelude::*;
/// let avatar = row().size(64.0).clip(ClipShape::circle(pct(50.0)));
/// let badge = row().size(80.0).clip(
///     ClipShape::polygon([
///         (pct(50.0), pct(0.0)),
///         (pct(100.0), pct(100.0)),
///         (pct(0.0), pct(100.0)),
///     ]),
/// );
/// ```
#[derive(Clone, Debug, Default)]
pub struct ClipShape(pub(crate) Option<Rc<ClipData>>);

impl PartialEq for ClipShape {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                if Rc::ptr_eq(a, b) {
                    return true;
                }
                match (&**a, &**b) {
                    (
                        ClipData::Path {
                            build: f1,
                            rule: r1,
                        },
                        ClipData::Path {
                            build: f2,
                            rule: r2,
                        },
                    ) => Rc::ptr_eq(f1, f2) && r1 == r2,
                    _ => **a == **b,
                }
            }
            _ => false,
        }
    }
}

/// The resolved clip in an element's local logical coordinates (origin `0, 0`).
#[derive(Clone, Debug)]
pub(crate) enum ResolvedClip {
    Shape(Shape),
    Path(Path, FillRule),
}

impl ClipShape {
    /// Removes any clip on the element.
    pub const fn none() -> Self {
        Self(None)
    }

    /// True when this represents no clip.
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    /// A circle centered on the box (`50%, 50%`). Percentage radii resolve
    /// against `hypot(w, h) / sqrt(2)`, matching CSS `circle()`.
    pub fn circle(radius: impl Into<Length>) -> Self {
        Self(Some(Rc::new(ClipData::Circle {
            radius: radius.into(),
            center: (pct(50.0), pct(50.0)),
        })))
    }

    /// An ellipse centered on the box (`50%, 50%`). Percentage radii resolve
    /// against the box width and height respectively.
    pub fn ellipse(rx: impl Into<Length>, ry: impl Into<Length>) -> Self {
        Self(Some(Rc::new(ClipData::Ellipse {
            rx: rx.into(),
            ry: ry.into(),
            center: (pct(50.0), pct(50.0)),
        })))
    }

    /// A rectangle inset from the box edges. Negative values cut outside the box.
    pub fn inset(edges: impl Into<Edges>) -> Self {
        Self(Some(Rc::new(ClipData::Inset {
            edges: edges.into(),
            radii: Corners::ZERO,
            smoothing: 0.0,
        })))
    }

    /// A closed polygon whose vertices are `(x, y)` lengths relative to the box.
    pub fn polygon<L1, L2>(points: impl IntoIterator<Item = (L1, L2)>) -> Self
    where
        L1: Into<Length>,
        L2: Into<Length>,
    {
        let points: Rc<[(Length, Length)]> = points
            .into_iter()
            .map(|(x, y)| (x.into(), y.into()))
            .collect();
        Self(Some(Rc::new(ClipData::Polygon {
            points,
            rule: FillRule::NonZero,
        })))
    }

    /// A free shape computed from the element's logical border-box size.
    /// Axis-aligned rectangles and rounded rectangles automatically use the fast
    /// analytic clip.
    pub fn path(build: impl Fn(Size) -> Path + 'static) -> Self {
        Self(Some(Rc::new(ClipData::Path {
            build: Rc::new(ClipPathFn(Box::new(build))),
            rule: FillRule::NonZero,
        })))
    }

    /// Moves the center of a [`circle`](Self::circle) or [`ellipse`](Self::ellipse).
    pub fn at(mut self, cx: impl Into<Length>, cy: impl Into<Length>) -> Self {
        if let Some(rc) = self.0.as_mut() {
            match Rc::make_mut(rc) {
                ClipData::Circle { center, .. } | ClipData::Ellipse { center, .. } => {
                    *center = (cx.into(), cy.into());
                }
                _ => {}
            }
        }
        self
    }

    /// Sets corner radii (in logical pixels) on an [`inset`](Self::inset) clip.
    pub fn radius(mut self, radii: impl Into<Corners>) -> Self {
        if let Some(rc) = self.0.as_mut()
            && let ClipData::Inset { radii: out, .. } = Rc::make_mut(rc)
        {
            *out = radii.into();
        }
        self
    }

    /// Sets corner smoothing (`0.0` circular, `1.0` squircle) on an [`inset`](Self::inset) clip.
    pub fn smoothing(mut self, smoothing: f32) -> Self {
        if let Some(rc) = self.0.as_mut()
            && let ClipData::Inset { smoothing: out, .. } = Rc::make_mut(rc)
        {
            *out = if smoothing.is_nan() {
                0.0
            } else {
                smoothing.clamp(0.0, 1.0)
            };
        }
        self
    }

    /// Sets the winding rule (`NonZero` or `EvenOdd`) for a [`polygon`](Self::polygon)
    /// or [`path`](Self::path) clip. Use `EvenOdd` for shapes with holes.
    pub fn fill_rule(mut self, rule: FillRule) -> Self {
        if let Some(rc) = self.0.as_mut() {
            match Rc::make_mut(rc) {
                ClipData::Polygon { rule: out, .. } | ClipData::Path { rule: out, .. } => {
                    *out = rule;
                }
                _ => {}
            }
        }
        self
    }

    /// Resolves this clip for a box painted at `size` from the origin, which
    /// layout put at `layout` in the same logical coordinates.
    ///
    /// Circles, ellipses, slants and curves follow `layout`. Insets, rounded
    /// rectangles and straight edges along an axis stay on the painted box.
    pub(crate) fn resolve_placed(&self, size: Size, layout: Rect) -> Option<ResolvedClip> {
        let data = self.0.as_deref()?;
        let whole = layout.x.abs() <= 1e-3
            && layout.y.abs() <= 1e-3
            && (layout.width - size.width).abs() <= 1e-3
            && (layout.height - size.height).abs() <= 1e-3;
        if whole || matches!(data, ClipData::Inset { .. }) {
            return self.resolve(size);
        }
        if matches!(data, ClipData::Circle { .. } | ClipData::Ellipse { .. }) {
            return Some(self.resolve(layout.size())?.moved(layout.origin()));
        }
        // Compared as outlines: an outline that only one of the two sizes turns
        // into a `Shape` would otherwise be built in another order.
        let (Some((exact, rule)), Some((snapped, _))) =
            (data.outline(layout.size()), data.outline(size))
        else {
            return self.resolve(size);
        };
        let by = Affine::translate(layout.x, layout.y);
        let exact = crate::paint::transform_path(&exact, by);
        // A circle has no straight edge to keep.
        if let Some(shape) = exact.as_shape()
            && is_circle(&shape)
        {
            return Some(ResolvedClip::Shape(shape));
        }
        // A rectangle, rounded or not, is what the background beside it is.
        if exact.as_shape().is_some()
            && let Some(shape) = snapped.as_shape()
            && !is_circle(&shape)
        {
            return Some(ResolvedClip::Shape(shape));
        }
        match keep_straight_edges(&exact, &snapped) {
            Some(path) => Some(shape_or_path(path, rule)),
            // Built differently for the two sizes: keep to the painted box.
            None => self.resolve(size),
        }
    }

    /// Resolves this clip in local logical coordinates for a box of `size`.
    /// Returns `None` only when this clip is [`none`](Self::none) (uncut).
    /// Empty or invalid (non-finite) shapes resolve to an empty rect so they
    /// hide content instead of drawing uncut.
    pub(crate) fn resolve(&self, size: Size) -> Option<ResolvedClip> {
        let data = self.0.as_deref()?;
        if !size.width.is_finite() || !size.height.is_finite() {
            return Some(empty_clip());
        }
        Some(match data {
            ClipData::Circle {
                radius,
                center: (cx, cy),
            } => {
                let ref_r = (size.width * size.width + size.height * size.height).sqrt()
                    * std::f32::consts::FRAC_1_SQRT_2;
                let r = resolve_len(*radius, ref_r);
                let x = resolve_len(*cx, size.width);
                let y = resolve_len(*cy, size.height);
                if !all_finite(&[r, x, y]) || r <= 0.0 {
                    empty_clip()
                } else {
                    ResolvedClip::Shape(Shape::rounded(
                        Rect::new(x - r, y - r, 2.0 * r, 2.0 * r),
                        r,
                    ))
                }
            }
            ClipData::Ellipse {
                rx,
                ry,
                center: (cx, cy),
            } => {
                let rx = resolve_len(*rx, size.width);
                let ry = resolve_len(*ry, size.height);
                let x = resolve_len(*cx, size.width);
                let y = resolve_len(*cy, size.height);
                if !all_finite(&[rx, ry, x, y]) || rx <= 0.0 || ry <= 0.0 {
                    empty_clip()
                } else if (rx - ry).abs() <= 1e-4 {
                    ResolvedClip::Shape(Shape::rounded(
                        Rect::new(x - rx, y - ry, 2.0 * rx, 2.0 * ry),
                        rx,
                    ))
                } else {
                    ResolvedClip::Path(ellipse_path(x, y, rx, ry), FillRule::NonZero)
                }
            }
            ClipData::Inset {
                edges,
                radii,
                smoothing,
            } => {
                let top = resolve_len(edges.top, size.height);
                let right = resolve_len(edges.right, size.width);
                let bottom = resolve_len(edges.bottom, size.height);
                let left = resolve_len(edges.left, size.width);
                let rs = [
                    radii.top_left,
                    radii.top_right,
                    radii.bottom_right,
                    radii.bottom_left,
                ];
                if !all_finite(&[top, right, bottom, left, *smoothing]) || !all_finite(&rs) {
                    return Some(empty_clip());
                }
                let w = size.width - left - right;
                let h = size.height - top - bottom;
                if !all_finite(&[w, h]) || w <= 0.0 || h <= 0.0 {
                    empty_clip()
                } else {
                    ResolvedClip::Shape(Shape::new(Rect::new(left, top, w, h), *radii, *smoothing))
                }
            }
            ClipData::Polygon { .. } | ClipData::Path { .. } => match data.outline(size) {
                Some((path, rule)) => shape_or_path(path, rule),
                None => empty_clip(),
            },
        })
    }
}

impl ClipData {
    /// The outline of a polygon or a free path for a box of `size`. `None` when
    /// there is nothing valid to draw, and for the other kinds.
    fn outline(&self, size: Size) -> Option<(Path, FillRule)> {
        match self {
            Self::Polygon { points, rule } => {
                if points.len() < 3 || !size.width.is_finite() || !size.height.is_finite() {
                    return None;
                }
                let mut path = Path::new();
                for (i, &(x, y)) in points.iter().enumerate() {
                    let px = resolve_len(x, size.width);
                    let py = resolve_len(y, size.height);
                    if !px.is_finite() || !py.is_finite() {
                        return None;
                    }
                    let p = Point::new(px, py);
                    if i == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                path.close();
                Some((path, *rule))
            }
            Self::Path { build, rule } => {
                let path = (build.0)(size);
                (!path.is_empty() && path_is_finite(&path)).then_some((path, *rule))
            }
            Self::Circle { .. } | Self::Ellipse { .. } | Self::Inset { .. } => None,
        }
    }
}

fn shape_or_path(path: Path, rule: FillRule) -> ResolvedClip {
    match path.as_shape() {
        Some(shape) => ResolvedClip::Shape(shape),
        None => ResolvedClip::Path(path, rule),
    }
}

impl ResolvedClip {
    fn moved(self, by: Point) -> Self {
        match self {
            Self::Shape(mut shape) => {
                shape.rect = shape.rect.translate(by);
                Self::Shape(shape)
            }
            Self::Path(path, rule) => Self::Path(
                crate::paint::transform_path(&path, Affine::translate(by.x, by.y)),
                rule,
            ),
        }
    }
}

fn is_circle(shape: &Shape) -> bool {
    let r = shape.radii.top_left;
    let diameter = |side: f32| (side - 2.0 * r).abs() <= 1e-3;
    r > 0.0
        && shape.radii == Corners::new(r, r, r, r)
        && diameter(shape.rect.width)
        && diameter(shape.rect.height)
}

fn empty_clip() -> ResolvedClip {
    ResolvedClip::Shape(Shape::rect(Rect::ZERO))
}

fn all_finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

fn path_is_finite(path: &Path) -> bool {
    use mara_scene::PathVerb;
    path.verbs().iter().all(|verb| match *verb {
        PathVerb::MoveTo(p) | PathVerb::LineTo(p) => p.x.is_finite() && p.y.is_finite(),
        PathVerb::QuadTo(c, p) => all_finite(&[c.x, c.y, p.x, p.y]),
        PathVerb::CubicTo(a, b, p) => all_finite(&[a.x, a.y, b.x, b.y, p.x, p.y]),
        PathVerb::Close => true,
    })
}

impl From<Option<ClipShape>> for ClipShape {
    fn from(value: Option<ClipShape>) -> Self {
        value.unwrap_or_default()
    }
}

fn resolve_len(len: Length, extent: f32) -> f32 {
    match len {
        Length::Px(v) => v,
        Length::Pct(p) => p * 0.01 * extent,
        Length::Auto | Length::Fr(_) => 0.0,
    }
}

fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    let kx = rx * K_CIRCLE;
    let ky = ry * K_CIRCLE;
    let mut path = Path::new();
    path.move_to(Point::new(cx, cy - ry))
        .cubic_to(
            Point::new(cx + kx, cy - ry),
            Point::new(cx + rx, cy - ky),
            Point::new(cx + rx, cy),
        )
        .cubic_to(
            Point::new(cx + rx, cy + ky),
            Point::new(cx + kx, cy + ry),
            Point::new(cx, cy + ry),
        )
        .cubic_to(
            Point::new(cx - kx, cy + ry),
            Point::new(cx - rx, cy + ky),
            Point::new(cx - rx, cy),
        )
        .cubic_to(
            Point::new(cx - rx, cy - ky),
            Point::new(cx - kx, cy - ry),
            Point::new(cx, cy - ry),
        )
        .close();
    path
}
