// Surfaces of model files: with a normal map, pictures of roughness, metal, occlusion and glow,
// and colors of vertices. Stands after `light.wgsl`, `still.wgsl` or `skinned.wgsl`, and before
// `solid.wgsl` or `cut.wgsl`.

// Tilt in red and green, rough in blue. Where it is see-through by half, no soft light arrives.
@group(0) @binding(2) var relief: texture_2d<f32>;
// Glow. Where it is see-through by half, there is no metal.
@group(0) @binding(3) var lamps: texture_2d<f32>;

struct Seen {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) @interpolate(flat) surface: vec4<f32>,
    @location(6) @interpolate(flat) glow: vec3<f32>,
}

const RELIEF: u32 = 4u;
const SHINE: u32 = 8u;
const PAINTED: u32 = 16u;
const WHOLE: u32 = 32u;
// What the byte for "not tilted" reads as.
const LEVEL: f32 = 0.50288645;

fn seen(corner: Corner, x: vec4<f32>, y: vec4<f32>, z: vec4<f32>) -> Seen {
    let p = vec4<f32>(corner.at, 1.0);
    let at = vec3<f32>(dot(x, p), dot(y, p), dot(z, p));
    let a = vec3<f32>(x.x, y.x, z.x);
    let b = vec3<f32>(x.y, y.y, z.y);
    let c = vec3<f32>(x.z, y.z, z.z);
    let n = corner.normal;
    let t = corner.tangent.xyz;
    // As in `scene.wgsl`.
    let side = select(1.0, -1.0, dot(a, cross(b, c)) < 0.0);
    var out: Seen;
    out.position = all.view * vec4<f32>(at, 1.0);
    out.at = at;
    out.normal = (cross(b, c) * n.x + cross(c, a) * n.y + cross(a, b) * n.z) * side;
    out.uv = corner.uv;
    out.tangent = vec4<f32>(a * t.x + b * t.y + c * t.z, corner.tangent.w * side);
    let painted = (u32(corner.surface.z + 0.5) & PAINTED) != 0u;
    out.color = corner.color * select(vec4<f32>(1.0), corner.paint, painted);
    out.surface = corner.surface;
    out.glow = corner.glow.rgb;
    return out;
}

fn unit(v: vec3<f32>) -> vec3<f32> {
    return v / max(length(v), 1e-20);
}

// The finished color of a place, given what was read of the three pictures there.
fn look(in: Seen, texel: vec4<f32>, bumps: vec4<f32>, lamp: vec4<f32>) -> vec4<f32> {
    let flags = u32(in.surface.z + 0.5);
    let cover = select(texel.a * in.color.a, 1.0, (flags & WHOLE) != 0u);
    let color = in.color.rgb * texel.rgb / max(texel.a, 0.0001);
    var glow = in.glow;
    var metal = in.surface.x;
    var rough = in.surface.y;
    var occlusion = 1.0;
    if (flags & SHINE) != 0u {
        glow *= lamp.rgb / max(lamp.a, 0.25);
        metal *= clamp(lamp.a * 2.0 - 1.0, 0.0, 1.0);
    }
    if (flags & UNLIT) != 0u {
        return vec4<f32>(encode(color + glow) * cover, cover);
    }
    var view = all.eye.xyz;
    if all.eye.w != 0.0 {
        view = normalize(all.eye.xyz - in.at);
    }
    var normal = unit(in.normal);
    let behind = (flags & TWO_SIDED) != 0u && dot(normal, view) < 0.0;
    if (flags & RELIEF) != 0u {
        let read = bumps.rgb / max(bumps.a, 0.25);
        rough *= read.b;
        occlusion = clamp(bumps.a * 2.0 - 1.0, 0.0, 1.0);
        let tilt = (read.rg - LEVEL) * 2.0;
        let along = unit(in.tangent.xyz - normal * dot(normal, in.tangent.xyz));
        let across = cross(normal, along) * in.tangent.w;
        let up = sqrt(max(1.0 - dot(tilt, tilt), 0.0001));
        normal = unit(along * tilt.x + across * tilt.y + normal * up);
    }
    if behind {
        normal = -normal;
    }
    return surface(in.at, normal, view, color, cover, metal, rough, occlusion, glow);
}
