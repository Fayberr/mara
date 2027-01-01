use crate::{Effect, EffectPixel};
use mara_types::{Color, Point};
use std::f32::consts::PI;

/// A ring that runs through the element like a wave through water.
///
/// `strength` is how far it pushes at most. Move the parameter `radius` from 0 outward, with a
/// script or a transition. `center` is where it starts, measured from the corner of the
/// element. `width` is how wide the ring is to either side; narrower than four times the
/// strength the picture begins to fold over itself.
pub fn ripple(strength: f32) -> Effect {
    Effect::new(
        "fn paint(at: Place) -> vec4<f32> {
            let away = at.pos - params.center;
            let distance = length(away);
            let x = clamp((distance - params.radius) / params.width, -1.0, 1.0);
            let push = sin(x * 3.14159265) * (1.0 - x * x) * params.strength;
            return picture(at.pos - away / max(distance, 0.001) * push);
        }",
    )
    .param("center", Point::ZERO)
    .param("radius", 0.0)
    .param("width", (strength.abs() * 4.0).max(16.0))
    .param("strength", strength)
    .reach(strength.abs())
    .cpu(paint)
}

fn paint(at: &EffectPixel<'_>) -> Color {
    let center = at.point("center");
    let (x, y) = (at.pos.x - center.x, at.pos.y - center.y);
    let distance = (x * x + y * y).sqrt();
    let ring = ((distance - at.number("radius")) / at.number("width")).clamp(-1.0, 1.0);
    let push = (ring * PI).sin() * (1.0 - ring * ring) * at.number("strength");
    let push = push / distance.max(0.001);
    at.picture(Point::new(at.pos.x - x * push, at.pos.y - y * push))
}
