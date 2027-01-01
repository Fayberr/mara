use crate::{Effect, EffectPixel};
use mara_scene::effect::over;
use mara_types::{Color, Point};

/// Lets the silhouette of the element and its children grow by some pixels, or shrink.
///
/// Above 0 the grown silhouette lies under the element in `color`: an outline around
/// whatever shape it has, also around the letters of a text. Below 0 the element loses that
/// much at its edges, and `color` shows there instead; with a transparent one it only gets
/// thinner. `by` can be moved between minus and plus the value given here.
///
/// `round` says how far corners are rounded, from 0, where they stay square as `feMorphology`
/// leaves them in SVG, to 1, which is where it starts.
///
/// Each pixel looks at all others in its range, so what it costs grows with the square of
/// `by`. It is made for outlines, not for shapes that swell by half the window.
pub fn grow(by: f32, color: Color) -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let color = picture(at.pos);
            let across = pixel_step(vec2<f32>(1.0, 0.0));
            let down = pixel_step(vec2<f32>(0.0, 1.0));
            let pixel = sqrt(abs(across.x * down.y - across.y * down.x));
            // From here on all lengths are in pixels of the screen.
            let range = abs(params.by) / pixel;
            if (range <= 0.0) {
                return color;
            }
            // How far the range goes to the side and down where the element is turned.
            var span = max(length(across), length(down));
            if (params.round < 1.0) {
                span = max(abs(across.x) + abs(across.y), abs(down.x) + abs(down.y));
            }
            // Wider steps where it would be too many.
            let wide = max(range / 16.0, 1.0);
            let steps = i32(ceil((range + 1.0) * span / pixel / wide)) - 1;
            let shrinks = params.by < 0.0;
            var square = 0.0;
            var edge = 0.0;
            var most = 0.0;
            for (var y = -steps; y <= steps; y = y + 1) {
                for (var x = -steps; x <= steps; x = x + 1) {
                    let step = pixel_step(vec2<f32>(f32(x), f32(y)) * wide);
                    let d = step / pixel;
                    let far = mix(max(abs(d.x), abs(d.y)), length(d), params.round);
                    // The last pixel counts in part, so that it grows without steps.
                    let near = range + 1.0 - far;
                    if (near > 0.0 && square < 1.0) {
                        let alpha = picture(at.pos + step).w;
                        let there = select(alpha, 1.0 - alpha, shrinks);
                        square = max(square, min(near, 1.0) * there);
                        // A pixel at the edge is covered as far as the edge reaches into it.
                        edge = max(edge, select(0.0, near - 1.0 + there, there > 0.0));
                        // What is translucent does not grow more solid than it is.
                        most = max(most, min(near * 2.0, 1.0) * there);
                    }
                }
            }
            let found = mix(square, min(edge, most), params.round);
            // Comes in over the first pixel, or the edge would change its color at once.
            let flood = params.color.w * min(range, 1.0);
            if (shrinks) {
                let under = vec4<f32>(params.color.xyz, flood * color.w);
                return over(vec4<f32>(color.xyz, min(color.w, 1.0 - found)), under);
            }
            return over(color, vec4<f32>(params.color.xyz, flood * found));
        }",
    )
    .param("by", by)
    .param("color", color)
    .param("round", 1.0)
    .reach(by.abs() + 1.0)
    .cpu(paint)
}

fn paint(at: &EffectPixel<'_>) -> Color {
    let (color, by) = (at.picture(at.pos), at.number("by"));
    let (across, down) = (at.pixel_step(1.0, 0.0), at.pixel_step(0.0, 1.0));
    let pixel = (across.x * down.y - across.y * down.x).abs().sqrt();
    let range = by.abs() / pixel;
    if range <= 0.0 {
        return color;
    }
    let (rim, round) = (at.color("color"), at.number("round"));
    let side = |step: Point| {
        if round < 1.0 {
            step.x.abs() + step.y.abs()
        } else {
            step.x.hypot(step.y)
        }
    };
    let span = side(across).max(side(down));
    let wide = (range / 16.0).max(1.0);
    let steps = ((range + 1.0) * span / pixel / wide).ceil() as i32 - 1;
    let shrinks = by < 0.0;
    let (mut square, mut edge, mut most) = (0.0_f32, 0.0_f32, 0.0_f32);
    for y in -steps..=steps {
        for x in -steps..=steps {
            let step = at.pixel_step(x as f32 * wide, y as f32 * wide);
            let (x, y) = (step.x / pixel, step.y / pixel);
            let long = x.abs().max(y.abs());
            let far = long + ((x * x + y * y).sqrt() - long) * round;
            let near = range + 1.0 - far;
            if near > 0.0 && square < 1.0 {
                let beside = Point::new(at.pos.x + step.x, at.pos.y + step.y);
                let alpha = at.picture(beside).a;
                let there = if shrinks { 1.0 - alpha } else { alpha };
                square = square.max(near.min(1.0) * there);
                if there > 0.0 {
                    edge = edge.max(near - 1.0 + there);
                }
                most = most.max((near * 2.0).min(1.0) * there);
            }
        }
    }
    let found = square + (edge.min(most) - square) * round;
    let flood = rim.a * range.min(1.0);
    if shrinks {
        let left = color.with_alpha(color.a.min(1.0 - found));
        return over(left, rim.with_alpha(flood * color.a));
    }
    over(color, rim.with_alpha(flood * found))
}
