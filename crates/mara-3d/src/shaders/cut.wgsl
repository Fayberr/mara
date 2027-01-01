
struct Cut {
    @location(0) color: vec4<f32>,
    @builtin(sample_mask) samples: u32,
}

// Leaves out what covers less than the surface asks for. At the edge the samples of a pixel are
// shared out, so that it is as smooth as the edge of a shape.
@fragment
fn fs_main(in: Seen) -> Cut {
    let texel = textureSample(picture, repeating, in.uv);
    let bumps = textureSample(relief, repeating, in.uv);
    let lamp = textureSample(lamps, repeating, in.uv);
    let cover = texel.a * in.color.a;
    let edge = max(fwidth(cover), 0.0001);
    let share = clamp((cover - in.surface.w) / edge + 0.5, 0.0, 1.0);
    let count = u32(share * 4.0 + 0.5);
    if count == 0u {
        discard;
    }
    return Cut(look(in, texel, bumps, lamp), (1u << count) - 1u);
}
