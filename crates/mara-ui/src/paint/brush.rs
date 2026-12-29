//! Fitting gradients and image fills to the box they paint.

use crate::style::{Background, Gradient, GradientKind};
use mara_scene::{Brush, ConicGradient, ImagePattern, LinearGradient, RadialGradient};
use mara_types::{Affine, Color, Point, Rect};
use std::sync::Arc;

pub(crate) fn brush_for(background: &Background, rect: Rect) -> Brush {
    match background {
        Background::Color(color) => Brush::Solid(*color),
        Background::Gradient(gradient) => gradient_brush(gradient, rect),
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

fn gradient_brush(gradient: &Gradient, rect: Rect) -> Brush {
    let at = |(x, y): (f32, f32)| Point::new(rect.x + x * rect.width, rect.y + y * rect.height);
    let stops = gradient.stops.0.clone();
    match gradient.kind {
        GradientKind::Linear { angle } => {
            // CSS: the line runs through the center and is just long enough
            // for the corners to get the end colors.
            let (sin, cos) = angle.to_radians().sin_cos();
            let half = ((rect.width * sin).abs() + (rect.height * cos).abs()) * 0.5;
            let c = rect.center();
            let start = Point::new(c.x - sin * half, c.y + cos * half);
            let end = Point::new(c.x + sin * half, c.y - cos * half);
            let mut linear = LinearGradient::new(start, end, stops);
            linear.space = gradient.space;
            Brush::Linear(Arc::new(linear))
        }
        GradientKind::Radial { center, radius } => {
            let c = at(center);
            let dx = (c.x - rect.x).max(rect.right() - c.x);
            let dy = (c.y - rect.y).max(rect.bottom() - c.y);
            let mut radial = RadialGradient::new(c, dx.hypot(dy) * radius, stops);
            radial.space = gradient.space;
            Brush::Radial(Arc::new(radial))
        }
        GradientKind::Conic { center, angle } => {
            // CSS starts at twelve o'clock, the scene at three.
            let mut conic = ConicGradient::new(at(center), (angle - 90.0).to_radians(), stops);
            conic.space = gradient.space;
            Brush::Conic(Arc::new(conic))
        }
    }
}
