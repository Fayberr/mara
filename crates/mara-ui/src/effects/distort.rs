use crate::{Effect, EffectPixel};
use mara_scene::effect::turbulence;
use mara_types::{Color, Point};

/// Bends the element out of shape with turbulent noise, like hot air or wavy glass.
///
/// `strength` is how far it moves the picture at most, and `size` how large the bumps are. It
/// stands still; with [`timed`](Effect::timed) it flows `speed` bumps a second.
pub fn distort(strength: f32) -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let p = at.pos / params.size + vec2<f32>(0.0, at.time * params.speed);
            let x = turbulence(p, 3) * 2.0 - 1.0;
            let y = turbulence(p + vec2<f32>(53.0, 97.0), 3) * 2.0 - 1.0;
            return picture(at.pos + vec2<f32>(x, y) * params.strength);
        }",
    )
    .param("strength", strength)
    .param("size", 24.0)
    .param("speed", 1.0)
    .reach(strength.abs())
    .cpu(paint)
}

fn paint(at: &EffectPixel<'_>) -> Color {
    let (size, strength) = (at.number("size"), at.number("strength"));
    let (px, py) = (
        at.pos.x / size,
        at.pos.y / size + at.time * at.number("speed"),
    );
    let x = turbulence(px, py, 3) * 2.0 - 1.0;
    let y = turbulence(px + 53.0, py + 97.0, 3) * 2.0 - 1.0;
    at.picture(Point::new(at.pos.x + x * strength, at.pos.y + y * strength))
}
