// The corners of a mesh that bones bend, for `rich.wgsl`.

struct Corner {
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
    @location(4) paint: vec4<f32>,
    @location(5) joints: vec4<f32>,
    @location(6) weights: vec4<f32>,
    // As in `scene.wgsl`. The place is not used: bones know where they are.
    @location(7) x: vec4<f32>,
    @location(8) y: vec4<f32>,
    @location(9) z: vec4<f32>,
    @location(10) color: vec4<f32>,
    @location(11) surface: vec4<f32>,
    // The first bone of the mesh is in w.
    @location(12) glow: vec4<f32>,
}

fn bent(corner: Corner, row: u32) -> vec4<f32> {
    let first = vec4<u32>(corner.joints + corner.glow.w + 0.5) * 3u + row;
    return all.bones[first.x] * corner.weights.x + all.bones[first.y] * corner.weights.y
        + all.bones[first.z] * corner.weights.z + all.bones[first.w] * corner.weights.w;
}

@vertex
fn vs_main(corner: Corner) -> Seen {
    return seen(corner, bent(corner, 0u), bent(corner, 1u), bent(corner, 2u));
}

@vertex
fn vs_depth(corner: Corner) -> @builtin(position) vec4<f32> {
    let p = vec4<f32>(corner.at, 1.0);
    let at = vec3<f32>(
        dot(bent(corner, 0u), p), dot(bent(corner, 1u), p), dot(bent(corner, 2u), p));
    return all.view * vec4<f32>(at, 1.0);
}
