//! Fitting gradients and image fills to the box they paint.

use super::ramp::build_ramp;
use crate::RadialExtent;
use crate::style::{Background, Gradient, GradientGeom, GradientKind, RadialShape, RadialSize};
use crate::units::Length;
use mara_scene::{Brush, ConicGradient, ImagePattern, LinearGradient, RadialGradient};
use mara_types::{Affine, Color, Point, Rect};
use std::f32::consts::{SQRT_2, TAU};
use std::sync::Arc;

pub(crate) fn brush_for(background: &Background, rect: Rect, scale: f32) -> Brush {
    match background {
        Background::Color(color) => Brush::Solid(*color),
        Background::Gradient(gradient) => gradient_brush(gradient, rect, scale),
        Background::Image(image) => {
            if image.size.0 == 0 || image.size.1 == 0 {
                return Brush::Solid(Color::TRANSPARENT);
            }
            let (w, h) = (image.size.0 as f32, image.size.1 as f32);
            let scale = (rect.width / w).max(rect.height / h);
            let mut pattern = ImagePattern::new(image.clone());
            pattern.transform = Affine::new(
                scale,
                0.0,
                0.0,
                scale,
                rect.x + (rect.width - w * scale) * 0.5,
                rect.y + (rect.height - h * scale) * 0.5,
            );
            Brush::Image(Arc::new(pattern))
        }
    }
}

fn resolve_pos((x, y): (Length, Length), rect: Rect, scale: f32) -> Point {
    let axis = |len: Length, origin: f32, span: f32| match len {
        Length::Px(v) => origin + v * scale,
        Length::Pct(p) => origin + (p / 100.0) * span,
        Length::Auto | Length::Fr(_) => origin + 0.5 * span,
    };
    Point::new(axis(x, rect.x, rect.width), axis(y, rect.y, rect.height))
}

fn resolve_radii(
    center: Point,
    rect: Rect,
    shape: RadialShape,
    size: RadialSize,
    scale: f32,
) -> (f32, f32) {
    match size {
        RadialSize::Explicit(rx, ry) => {
            let dx = (center.x - rect.x)
                .abs()
                .max((rect.right() - center.x).abs());
            let dy = (center.y - rect.y)
                .abs()
                .max((rect.bottom() - center.y).abs());
            let far = dx.hypot(dy);
            let rx = match rx {
                Length::Px(v) => v * scale,
                Length::Pct(p) => match shape {
                    RadialShape::Circle => far * (p / 100.0),
                    RadialShape::Ellipse => rect.width * (p / 100.0),
                },
                Length::Auto | Length::Fr(_) => 0.0,
            };
            let ry = match ry {
                Length::Px(v) => v * scale,
                Length::Pct(p) => match shape {
                    RadialShape::Circle => far * (p / 100.0),
                    RadialShape::Ellipse => rect.height * (p / 100.0),
                },
                Length::Auto | Length::Fr(_) => 0.0,
            };
            match shape {
                RadialShape::Circle => (rx.max(0.0), rx.max(0.0)),
                RadialShape::Ellipse => (rx.max(0.0), ry.max(0.0)),
            }
        }
        RadialSize::Extent(extent) => {
            let dx_near = (center.x - rect.x)
                .abs()
                .min((rect.right() - center.x).abs());
            let dy_near = (center.y - rect.y)
                .abs()
                .min((rect.bottom() - center.y).abs());
            let dx_far = (center.x - rect.x)
                .abs()
                .max((rect.right() - center.x).abs());
            let dy_far = (center.y - rect.y)
                .abs()
                .max((rect.bottom() - center.y).abs());
            match (shape, extent) {
                (RadialShape::Circle, RadialExtent::ClosestSide) => {
                    let r = dx_near.min(dy_near);
                    (r, r)
                }
                (RadialShape::Circle, RadialExtent::FarthestSide) => {
                    let r = dx_far.max(dy_far);
                    (r, r)
                }
                (RadialShape::Circle, RadialExtent::ClosestCorner) => {
                    let r = dx_near.hypot(dy_near);
                    (r, r)
                }
                (RadialShape::Circle, RadialExtent::FarthestCorner) => {
                    let r = dx_far.hypot(dy_far);
                    (r, r)
                }
                (RadialShape::Ellipse, RadialExtent::ClosestSide) => (dx_near, dy_near),
                (RadialShape::Ellipse, RadialExtent::FarthestSide) => (dx_far, dy_far),
                (RadialShape::Ellipse, RadialExtent::ClosestCorner) => {
                    (dx_near * SQRT_2, dy_near * SQRT_2)
                }
                (RadialShape::Ellipse, RadialExtent::FarthestCorner) => {
                    (dx_far * SQRT_2, dy_far * SQRT_2)
                }
            }
        }
    }
}

fn gradient_brush(gradient: &Gradient, rect: Rect, scale: f32) -> Brush {
    let at = |(x, y): (f32, f32)| Point::new(rect.x + x * rect.width, rect.y + y * rect.height);
    let make_linear = |angle: f32, midpoints: &[crate::style::Midpoint]| {
        // CSS: the line runs through the center and is just long enough
        // for the corners to get the end colors.
        let (sin, cos) = angle.to_radians().sin_cos();
        let half = ((rect.width * sin).abs() + (rect.height * cos).abs()) * 0.5;
        let c = rect.center();
        let start = Point::new(c.x - sin * half, c.y + cos * half);
        let end = Point::new(c.x + sin * half, c.y - cos * half);
        let (stops, space) = build_ramp(
            &gradient.stops.0,
            midpoints,
            gradient.space,
            gradient.hue,
            2.0 * half,
            scale,
        );
        let mut linear = LinearGradient::new(start, end, stops);
        linear.space = space;
        linear.extend = gradient.extend;
        Brush::Linear(Arc::new(linear))
    };
    let make_radial = |c: Point,
                       (rx, ry): (f32, f32),
                       focus: Option<(Point, f32)>,
                       midpoints: &[crate::style::Midpoint]| {
        // From one circle to the other, for stops in pixels.
        let length = focus.map_or(rx, |(from, start)| {
            (rx - start).abs().max((c.x - from.x).hypot(c.y - from.y))
        });
        let (stops, space) = build_ramp(
            &gradient.stops.0,
            midpoints,
            gradient.space,
            gradient.hue,
            length,
            scale,
        );
        let mut radial = if rx == ry {
            RadialGradient::new(c, rx, stops)
        } else {
            RadialGradient::ellipse(c, rx, ry, stops)
        };
        radial.focus = focus;
        radial.space = space;
        radial.extend = gradient.extend;
        Brush::Radial(Arc::new(radial))
    };
    let make_conic = |c: Point, angle: f32, midpoints: &[crate::style::Midpoint]| {
        let circumference = rect.width.min(rect.height).max(0.0) * 0.5 * TAU;
        let (stops, space) = build_ramp(
            &gradient.stops.0,
            midpoints,
            gradient.space,
            gradient.hue,
            circumference,
            scale,
        );
        // CSS starts at twelve o'clock, the scene at three.
        let mut conic = ConicGradient::new(c, (angle - 90.0).to_radians(), stops);
        conic.space = space;
        conic.extend = gradient.extend;
        Brush::Conic(Arc::new(conic))
    };
    match &gradient.kind {
        GradientKind::Linear { angle } => make_linear(*angle, &[]),
        GradientKind::Radial { center, radius } => {
            let c = at(*center);
            let dx = (c.x - rect.x).max(rect.right() - c.x);
            let dy = (c.y - rect.y).max(rect.bottom() - c.y);
            let r = dx.hypot(dy) * *radius;
            make_radial(c, (r, r), None, &[])
        }
        GradientKind::Conic { center, angle } => make_conic(at(*center), *angle, &[]),
        GradientKind::Custom(detail) => match detail.geom {
            GradientGeom::Linear { angle } => make_linear(angle, &detail.midpoints),
            GradientGeom::Radial {
                center,
                shape,
                size,
                focus,
            } => {
                let c = resolve_pos(center, rect, scale);
                let radii = resolve_radii(c, rect, shape, size, scale);
                let focus = focus.map(|(from, radius)| {
                    let size = RadialSize::Explicit(radius, radius);
                    let start = resolve_radii(c, rect, RadialShape::Circle, size, scale).0;
                    (resolve_pos(from, rect, scale), start)
                });
                make_radial(c, radii, focus, &detail.midpoints)
            }
            GradientGeom::Conic { center, angle } => {
                make_conic(resolve_pos(center, rect, scale), angle, &detail.midpoints)
            }
        },
    }
}
