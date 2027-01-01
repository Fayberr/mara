// The corners of a mesh that does not bend, for `rich.wgsl`.

struct Corner {
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
    @location(4) paint: vec4<f32>,
    // As in `scene.wgsl`.
    @location(5) x: vec4<f32>,
    @location(6) y: vec4<f32>,
    @location(7) z: vec4<f32>,
    @location(8) color: vec4<f32>,
    @location(9) surface: vec4<f32>,
    @location(10) glow: vec4<f32>,
}

@vertex
fn vs_main(corner: Corner) -> Seen {
    return seen(corner, corner.x, corner.y, corner.z);
}

@vertex
fn vs_depth(corner: Corner) -> @builtin(position) vec4<f32> {
    let p = vec4<f32>(corner.at, 1.0);
    return all.view * vec4<f32>(dot(corner.x, p), dot(corner.y, p), dot(corner.z, p), 1.0);
}
