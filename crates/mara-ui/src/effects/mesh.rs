use crate::{Effect, EffectPixel};
use mara_scene::effect::{premultiplied, random, straight};
use mara_types::{Color, Point};

/// A background of colors that flow into each other from points anywhere in the box.
///
/// The points go from 0 to 1 across and down the element. To move them, give the parameter
/// `points` another array of as many; `colors` are changed the same way.
///
/// ```
/// use mara_ui::{effects, prelude::*};
/// let sky = row().size(200.0).bg_effect(effects::mesh_gradient([
///     ((0.0, 0.0), Color::hex(0x1e3a8a)),
///     ((1.0, 0.2), Color::hex(0xf472b6)),
///     ((0.3, 1.0), Color::hex(0xfbbf24)),
/// ]));
/// ```
pub fn mesh_gradient(points: impl IntoIterator<Item = ((f32, f32), Color)>) -> Effect {
    let (points, colors): (Vec<Point>, Vec<Color>) = points
        .into_iter()
        .map(|((x, y), color)| (Point::new(x, y), color))
        .unzip();
    Effect::new(format!(
        "fn paint(at: Place) -> vec4<f32> {{
            var sum = vec4<f32>(0.0);
            var total = 0.0;
            for (var i = 0; i < {count}; i = i + 1) {{
                let away = at.uv - params.points[i].xy;
                let near = dot(away, away) + 0.001;
                let weight = 1.0 / (near * near);
                sum = sum + premultiplied(params.colors[i]) * weight;
                total = total + weight;
            }}
            // Less than one step of a color, so that wide gradients show no bands.
            let grain = (random(at.pos * at.scale) - 0.5) / 255.0;
            let color = straight(sum / total);
            return vec4<f32>(color.xyz + vec3<f32>(grain), color.w);
        }}",
        count = points.len().max(1)
    ))
    .param("points", points)
    .param("colors", colors)
    .cpu(paint)
}

fn paint(at: &EffectPixel<'_>) -> Color {
    let (mut sum, mut total) = ([0.0; 4], 0.0);
    for i in 0..at.count("points") {
        let point = at.point_at("points", i);
        let (x, y) = (at.uv.x - point.x, at.uv.y - point.y);
        let near = x * x + y * y + 0.001;
        let weight = 1.0 / (near * near);
        for (sum, part) in sum.iter_mut().zip(premultiplied(at.color_at("colors", i))) {
            *sum += part * weight;
        }
        total += weight;
    }
    let grain = (random(at.pos.x * at.scale, at.pos.y * at.scale) - 0.5) / 255.0;
    let color = straight(sum.map(|part| part / total));
    Color::new(color.r + grain, color.g + grain, color.b + grain, color.a)
}
