// Physically based shading of the nodes of a scene: a dull part and a mirroring part (GGX) for
// each light. Everything is computed as amounts of light and encoded as sRGB at the end.

struct Point {
    // xyz and how far it shines.
    at: vec4<f32>,
    light: vec4<f32>,
}

struct Shared {
    view: mat4x4<f32>,
    // What the sun sees, from 0 to 1 in x and y with y down, and depth.
    sun_view: mat4x4<f32>,
    // Where the viewer is, or with w = 0 the direction toward them.
    eye: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    // Toward the sun, and 1 if it throws shadows.
    sun: vec4<f32>,
    // Its light, and how many point lights follow.
    sun_light: vec4<f32>,
    // Of the shadow map: a pixel in x and y, a pixel in the scene, how far apart it is read.
    map: vec4<f32>,
    points: array<Point, 8>,
}

@group(0) @binding(0) var<uniform> all: Shared;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(4) var shadow: texture_depth_2d;
@group(0) @binding(5) var repeating: sampler;
@group(0) @binding(6) var nearer: sampler_comparison;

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

const UNLIT: u32 = 1u;
const TWO_SIDED: u32 = 2u;
const PI: f32 = 3.14159265;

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

// How much of the sun reaches a place, 0 to 1.
fn sunlit(at: vec3<f32>, normal: vec3<f32>, facing: f32) -> f32 {
    if all.sun.w == 0.0 {
        return 1.0;
    }
    // Looked up a little off the surface, more where the light grazes it, so that what is read
    // around the place does not shade it.
    let slant = sqrt(max(1.0 - facing * facing, 0.0));
    let off = all.map.z * (0.5 + (1.0 + all.map.w * 3.0) * slant);
    let p = all.sun_view * vec4<f32>(at + normal * off, 1.0);
    if any(p.xy < vec2<f32>(0.0)) || any(p.xy > vec2<f32>(1.0)) {
        return 1.0;
    }
    let depth = min(p.z, 1.0);
    var sum = 0.0;
    for (var y = -3; y <= 3; y += 1) {
        for (var x = -3; x <= 3; x += 1) {
            let weight = f32((4 - abs(x)) * (4 - abs(y)));
            let step = vec2<f32>(f32(x), f32(y)) * all.map.w * all.map.xy;
            sum += weight * textureSampleCompareLevel(shadow, nearer, p.xy + step, depth);
        }
    }
    return sum / 256.0;
}

struct Lit {
    dull: vec3<f32>,
    mirrored: vec3<f32>,
}

fn shine(
    light: vec3<f32>, toward: vec3<f32>, normal: vec3<f32>, view: vec3<f32>,
    base: vec3<f32>, f0: vec3<f32>, alpha: f32,
) -> Lit {
    let nl = clamp(dot(normal, toward), 0.0, 1.0);
    let nv = clamp(dot(normal, view), 0.0001, 1.0);
    let between = normalize(toward + view);
    let nh = clamp(dot(normal, between), 0.0, 1.0);
    let vh = clamp(dot(view, between), 0.0, 1.0);
    let a2 = alpha * alpha;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    // Strength 1 stands for PI times as much light, so PI is left out here and below.
    let spread = a2 / (d * d);
    let hidden = 0.5 / max(
        nl * sqrt(nv * nv * (1.0 - a2) + a2) + nv * sqrt(nl * nl * (1.0 - a2) + a2), 0.0001);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    return Lit(light * nl * base * (1.0 - fresnel), light * nl * spread * hidden * fresnel);
}

// The share of soft light a surface mirrors, after the curve Karis fitted for mobile devices.
fn mirrored_share(f0: vec3<f32>, rough: f32, nv: f32) -> vec3<f32> {
    let r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    return f0 * (-1.04 * a + r.z) + 1.04 * a + r.w;
}

fn encode(light: vec3<f32>) -> vec3<f32> {
    let v = clamp(light, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - 0.055, v * 12.92, v <= vec3<f32>(0.0031308));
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
    let metal = in.surface.x;
    let rough = in.surface.y;
    // Perfectly smooth would mirror a light without size as nothing at all.
    let alpha = max(rough * rough, 0.002);
    let base = color * (1.0 - metal);
    let f0 = mix(vec3<f32>(0.04), color, metal);

    let facing = clamp(dot(normal, all.sun.xyz), 0.0, 1.0);
    var lit = Lit(vec3<f32>(0.0), vec3<f32>(0.0));
    if facing > 0.0 {
        let sun = all.sun_light.rgb * sunlit(in.at, normal, facing);
        lit = shine(sun, all.sun.xyz, normal, view, base, f0, alpha);
    }
    for (var i = 0u; i < u32(all.sun_light.w); i += 1u) {
        let to = all.points[i].at.xyz - in.at;
        let far = length(to);
        let share = far / max(all.points[i].at.w, 0.0001);
        let fade = clamp(1.0 - share * share * share * share, 0.0, 1.0);
        let light = all.points[i].light.rgb * fade * fade / max(far * far, 0.0001);
        let one = shine(light, to / max(far, 0.0001), normal, view, base, f0, alpha);
        lit.dull += one.dull;
        lit.mirrored += one.mirrored;
    }

    let share = mirrored_share(f0, rough, clamp(dot(normal, view), 0.0, 1.0));
    let soft = mix(all.ground.rgb, all.sky.rgb, normal.y * 0.5 + 0.5);
    // The same surroundings in the mirror: sharper between ground and sky the smoother it is.
    let up = reflect(-view, normal).y;
    let edge = mix(0.15, 1.0, rough);
    let mirror = mix(all.ground.rgb, all.sky.rgb, smoothstep(-edge, edge, up));
    lit.dull += soft * base * (1.0 - share);
    lit.mirrored += mirror * share;

    // What is mirrored shows on glass as strongly as on anything else.
    let bright = clamp(max(lit.mirrored.r, max(lit.mirrored.g, lit.mirrored.b)), 0.0, 1.0);
    let whole = select(cover + (1.0 - cover) * bright, 1.0, cover >= 1.0);
    let light = (lit.dull + in.glow.rgb) * cover + lit.mirrored;
    return vec4<f32>(encode(light / max(whole, 0.0001)) * whole, whole);
}
