//! An outer shadow under the opaque box that casts it.

use mara_scene::{Brush, GradientStop, Op, ShadowOp, Shape};
use mara_types::{Affine, Corners, Insets};

/// Whether the operations `after` an outer shadow paint the box that casts it
/// opaquely, with nothing but that box's other outer shadows in between.
pub(crate) fn under_box(shadow: &ShadowOp, after: &[Op]) -> bool {
    let same = |shape, transform| shape == shadow.shape && transform == shadow.transform;
    let mut after = after.iter().skip_while(
        |op| matches!(op, Op::Shadow(next) if !next.inset && same(next.shape, next.transform)),
    );
    let Some(Op::Rect(fill)) = after.next() else {
        return false;
    };
    // A fill under an opaque rim may stop halfway across the border.
    let whole = same(fill.shape, fill.transform)
        || matches!(after.next(), Some(Op::Border(border))
            if same(border.shape, border.transform)
                && crate::border::shares_box(fill, border));
    !shadow.inset && whole && opaque(&fill.brush)
}

fn opaque(brush: &Brush) -> bool {
    let all = |stops: &[GradientStop]| stops.iter().all(|stop| stop.color.a >= 1.0);
    match brush {
        Brush::Solid(color) => color.a >= 1.0,
        Brush::Linear(gradient) => all(&gradient.stops),
        Brush::Radial(gradient) => all(&gradient.stops) && gradient.fills(),
        Brush::Conic(gradient) => all(&gradient.stops),
        Brush::Image(_) => false,
    }
}

/// How much of a pixel the box cuts out of its outer shadow. Cutting along the
/// edge of an opaque box would blend that edge twice and let a light fringe
/// through at curves, so under such a box only whole pixels are cut out.
#[inline]
pub(crate) fn cut(cover: f32, covered: bool) -> f32 {
    if covered && cover < 1.0 { 0.0 } else { cover }
}

/// The same for the graphics card, which gets a cut shape: one device pixel
/// inside the box edge, where the box hides it.
pub(crate) fn occluder(shape: Shape, transform: Affine, covered: bool) -> Shape {
    let [a, b, c, d, _, _] = transform.0;
    let pixel = (a * d - b * c).abs().sqrt().recip();
    let side = shape.rect.width.min(shape.rect.height);
    if !covered || side.is_nan() || side <= 2.0 * pixel {
        return shape;
    }
    let radii = shape.normalized_radii();
    let less = |radius: f32| (radius - pixel).max(0.0);
    Shape::new(
        shape.rect.inset(Insets::new(pixel, pixel, pixel, pixel)),
        Corners::new(
            less(radii.top_left),
            less(radii.top_right),
            less(radii.bottom_right),
            less(radii.bottom_left),
        ),
        shape.smoothing,
    )
}
