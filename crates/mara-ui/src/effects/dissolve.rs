use crate::{Effect, EffectPixel};
use mara_scene::effect::{blend, turbulence};
use mara_types::Color;

/// Lets the element fall apart into specks.
///
/// Move `amount` from 0, where it is whole, to 1, where it is gone. `size` is how large the
/// specks are. `edge` colors the rim of what is left, like paper that burns; its alpha says
/// how much.
pub fn dissolve() -> Effect {
    Effect::new(
        "fn speck(pos: vec2<f32>) -> f32 {
            return clamp(turbulence(pos / params.size, 3) * 1.8 - 0.4, 0.0, 1.0);
        }

        fn paint(at: Place) -> vec4<f32> {
            let here = speck(at.pos);
            let beside = speck(at.pos + vec2<f32>(1.0 / at.scale, 0.0)) - here;
            let below = speck(at.pos + vec2<f32>(0.0, 1.0 / at.scale)) - here;
            // The rim is at least a pixel wide, so that it has no steps.
            let soft = max(length(vec2<f32>(beside, below)) * 1.5, 0.1);
            let left = clamp((here - params.amount * (1.0 + soft)) / soft + 1.0, 0.0, 1.0);
            let color = picture(at.pos);
            let rim = vec4<f32>(params.edge.xyz, color.w);
            let burnt = blend(color, rim, (1.0 - left) * params.edge.w);
            return vec4<f32>(burnt.xyz, burnt.w * left);
        }",
    )
    .param("amount", 0.0)
    .param("size", 12.0)
    .param("edge", Color::TRANSPARENT)
    .cpu(paint)
}

fn paint(at: &EffectPixel<'_>) -> Color {
    let (size, pixel) = (at.number("size"), 1.0 / at.scale);
    let speck = |x: f32, y: f32| {
        let noise = turbulence((at.pos.x + x) / size, (at.pos.y + y) / size, 3);
        (noise * 1.8 - 0.4).clamp(0.0, 1.0)
    };
    let here = speck(0.0, 0.0);
    let (beside, below) = (speck(pixel, 0.0) - here, speck(0.0, pixel) - here);
    let soft = ((beside * beside + below * below).sqrt() * 1.5).max(0.1);
    let left = (here - at.number("amount") * (1.0 + soft)) / soft + 1.0;
    let left = left.clamp(0.0, 1.0);
    let (color, edge) = (at.picture(at.pos), at.color("edge"));
    let burnt = blend(color, edge.with_alpha(color.a), (1.0 - left) * edge.a);
    burnt.with_alpha(burnt.a * left)
}
