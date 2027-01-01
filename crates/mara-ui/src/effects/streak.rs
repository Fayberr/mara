use crate::{Effect, EffectPixel};
use mara_scene::effect::{premultiplied, straight};
use mara_types::{Color, Point};

/// Blurs the element in one direction only, as if it moved fast.
///
/// `sigma` is how strongly, the same number that [`Filter::Blur`](crate::Filter::Blur) takes,
/// and can be moved between 0 and the value given here. `angle` is the direction in degrees,
/// clockwise from the right.
pub fn streak(sigma: f32) -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            if (params.sigma <= 0.0) {
                return picture(at.pos);
            }
            let angle = radians(params.angle);
            let way = vec2<f32>(cos(angle), sin(angle)) * params.sigma * 3.0;
            let steps = i32(clamp(ceil(params.sigma * 3.0 * at.scale), 1.0, 64.0));
            var sum = vec4<f32>(0.0);
            var total = 0.0;
            for (var i = -steps; i <= steps; i = i + 1) {
                let t = f32(i) / f32(steps);
                let weight = exp(-4.5 * t * t);
                sum = sum + premultiplied(picture(at.pos + way * t)) * weight;
                total = total + weight;
            }
            return straight(sum / total);
        }",
    )
    .param("sigma", sigma)
    .param("angle", 0.0)
    .reach(sigma.max(0.0) * 3.0)
    .cpu(paint)
}

fn paint(at: &EffectPixel<'_>) -> Color {
    let (sigma, angle) = (at.number("sigma"), at.number("angle").to_radians());
    if sigma <= 0.0 {
        return at.picture(at.pos);
    }
    let way = Point::new(angle.cos() * sigma * 3.0, angle.sin() * sigma * 3.0);
    let steps = (sigma * 3.0 * at.scale).ceil().clamp(1.0, 64.0) as i32;
    let (mut sum, mut total) = ([0.0; 4], 0.0);
    for i in -steps..=steps {
        let t = i as f32 / steps as f32;
        let weight = (-4.5 * t * t).exp();
        let color = at.picture(Point::new(at.pos.x + way.x * t, at.pos.y + way.y * t));
        for (sum, part) in sum.iter_mut().zip(premultiplied(color)) {
            *sum += part * weight;
        }
        total += weight;
    }
    straight(sum.map(|part| part / total))
}
