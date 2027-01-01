
@fragment
fn fs_main(in: Seen) -> @location(0) vec4<f32> {
    let texel = textureSample(picture, repeating, in.uv);
    let bumps = textureSample(relief, repeating, in.uv);
    let lamp = textureSample(lamps, repeating, in.uv);
    return look(in, texel, bumps, lamp);
}
