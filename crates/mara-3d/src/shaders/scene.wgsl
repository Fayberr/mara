// The nodes of a scene, after `light.wgsl`.

struct Corner {
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // The rows of the node's place.
    @location(3) x: vec4<f32>,
    @location(4) y: vec4<f32>,
    @location(5) z: vec4<f32>,
    @location(6) color: vec4<f32>,
    // Metal, rough, flags.
    @location(7) surface: vec4<f32>,
    @location(8) glow: vec4<f32>,
}

struct Seen {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) surface: vec4<f32>,
    @location(5) @interpolate(flat) glow: vec4<f32>,
}

fn placed(corner: Corner) -> vec3<f32> {
    let at = vec4<f32>(corner.at, 1.0);
    return vec3<f32>(dot(corner.x, at), dot(corner.y, at), dot(corner.z, at));
}

@vertex
fn vs_main(corner: Corner) -> Seen {
    let at = placed(corner);
    let a = vec3<f32>(corner.x.x, corner.y.x, corner.z.x);
    let b = vec3<f32>(corner.x.y, corner.y.y, corner.z.y);
    let c = vec3<f32>(corner.x.z, corner.y.z, corner.z.z);
    // Normals stay upright on a surface that is stretched, and point outward on a mirrored one.
    let n = corner.normal;
    let normal = cross(b, c) * n.x + cross(c, a) * n.y + cross(a, b) * n.z;
    let side = select(1.0, -1.0, dot(a, cross(b, c)) < 0.0);
    var out: Seen;
    out.position = all.view * vec4<f32>(at, 1.0);
    out.at = at;
    out.normal = normal * side;
    out.uv = corner.uv;
    out.color = corner.color;
    out.surface = corner.surface;
    out.glow = corner.glow;
    return out;
}

@vertex
fn vs_depth(corner: Corner) -> @builtin(position) vec4<f32> {
    let p = all.view * vec4<f32>(placed(corner), 1.0);
    return p;
}

@fragment
fn fs_main(in: Seen) -> @location(0) vec4<f32> {
    let texel = textureSample(picture, repeating, in.uv);
    let cover = texel.a * in.color.a;
    let color = in.color.rgb * texel.rgb / max(texel.a, 0.0001);
    let flags = u32(in.surface.z + 0.5);
    if (flags & UNLIT) != 0u {
        return vec4<f32>(encode(color + in.glow.rgb) * cover, cover);
    }
    var view = all.eye.xyz;
    if all.eye.w != 0.0 {
        view = normalize(all.eye.xyz - in.at);
    }
    var normal = normalize(in.normal);
    if (flags & TWO_SIDED) != 0u && dot(normal, view) < 0.0 {
        normal = -normal;
    }
    return surface(
        in.at, normal, view, color, cover, in.surface.x, in.surface.y, 1.0, in.glow.rgb);
}
