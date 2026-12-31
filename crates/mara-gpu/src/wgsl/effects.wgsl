// Full-rect passes over offscreen textures: copies, the blur chain, color
// matrices and drop shadows. Each texture has its own integer coordinate space
// (device or downsampled), given by its origin.

@group(0) @binding(4) var source_tex: texture_2d<f32>;
@group(0) @binding(5) var second_tex: texture_2d<f32>;

struct Effect {
    // Rect to draw in the target's coordinates: x0, y0, x1, y1.
    bounds: vec4<f32>,
    // Coordinates covered by the source textures: x, y, width, height.
    source: vec4<f32>,
    second: vec4<f32>,
    // Mode, clamp flag, downsample step, count.
    ids: vec4<u32>,
    // Mode specific: blur axis and weights, mix, offset.
    args: vec4<f32>,
    color: vec4<f32>,
    // Color matrix rows. A free matrix has four and adds `color`.
    weights: array<vec4<f32>, 32>,
}

@group(0) @binding(6) var<uniform> params: Effect;

const COPY: u32 = 0u;
const DOWNSAMPLE: u32 = 1u;
const BLUR: u32 = 2u;
const RESTORE: u32 = 3u;
const COLOR: u32 = 4u;
const ALPHA: u32 = 5u;
const DROP_SHADOW: u32 = 6u;
const MATRIX: u32 = 7u;

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let device = mix(params.bounds.xy, params.bounds.zw, corner);
    let ndc = (device - globals.origin) / globals.size * 2.0 - vec2<f32>(1.0);
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

fn fetch_source(at: vec2<i32>, rect: vec4<f32>, clamped: bool, second: bool) -> vec4<f32> {
    let origin = vec2<i32>(rect.xy);
    let size = vec2<i32>(rect.zw);
    var i = at - origin;
    if (clamped) {
        i = clamp(i, vec2<i32>(0), size - vec2<i32>(1));
    } else if (i.x < 0 || i.y < 0 || i.x >= size.x || i.y >= size.y) {
        return vec4<f32>(0.0);
    }
    if (second) {
        return textureLoad(second_tex, i, 0);
    }
    return textureLoad(source_tex, i, 0);
}

fn bilinear(p: vec2<f32>, rect: vec4<f32>, clamped: bool, second: bool) -> vec4<f32> {
    let q = p - vec2<f32>(0.5);
    let f = floor(q);
    let uv = q - f;
    let i = vec2<i32>(f);
    let a = fetch_source(i, rect, clamped, second);
    let b = fetch_source(i + vec2<i32>(1, 0), rect, clamped, second);
    let c = fetch_source(i + vec2<i32>(0, 1), rect, clamped, second);
    let d = fetch_source(i + vec2<i32>(1, 1), rect, clamped, second);
    let top = a + (b - a) * uv.x;
    let bottom = c + (d - c) * uv.x;
    return top + (bottom - top) * uv.y;
}

fn downsample(pixel: vec2<i32>, step: u32, clamped: bool) -> vec4<f32> {
    let s = i32(step);
    let origin = pixel * s;
    var sum = vec4<u32>(0u);
    for (var y = 0; y < s; y = y + 1) {
        for (var x = 0; x < s; x = x + 1) {
            sum = sum + bytes(fetch_source(origin + vec2<i32>(x, y), params.source, clamped, false));
        }
    }
    let n = step * step;
    return to_unorm((sum + vec4<u32>(n / 2u)) / vec4<u32>(n));
}

// One fractional box: `args.z` for the center and the taps up to the radius,
// `args.w` for the two partial taps beyond it.
fn blur(pixel: vec2<i32>, clamped: bool) -> vec4<f32> {
    let axis = vec2<i32>(params.args.xy);
    var sum = fetch_source(pixel, params.source, clamped, false);
    let radius = params.ids.w;
    for (var k = 1u; k <= radius; k = k + 1u) {
        let offset = axis * i32(k);
        let a = fetch_source(pixel - offset, params.source, clamped, false);
        let b = fetch_source(pixel + offset, params.source, clamped, false);
        sum = sum + a + b;
    }
    let edge = axis * i32(radius + 1u);
    let a = fetch_source(pixel - edge, params.source, clamped, false);
    let b = fetch_source(pixel + edge, params.source, clamped, false);
    return sum * params.args.z + (a + b) * params.args.w;
}

fn color_matrices(c: vec4<f32>) -> vec4<f32> {
    var v = vec4<f32>(bytes(c));
    for (var m = 0u; m < params.ids.w; m = m + 1u) {
        let at = m * 3u;
        let a = v.w;
        let r = floor(clamp(dot(params.weights[at], v), 0.0, a) + 0.5);
        let g = floor(clamp(dot(params.weights[at + 1u], v), 0.0, a) + 0.5);
        let b = floor(clamp(dot(params.weights[at + 2u], v), 0.0, a) + 0.5);
        v = vec4<f32>(r, g, b, a);
    }
    return v / 255.0;
}

// RgbaMatrix::apply of mara-scene.
fn free_matrix(c: vec4<f32>) -> vec4<f32> {
    let p = vec4<f32>(bytes(c));
    var v = vec4<f32>(0.0);
    if (p.w > 0.0) {
        v = vec4<f32>(p.xyz / p.w, p.w / 255.0);
    }
    let m = mat4x4<f32>(params.weights[0], params.weights[1], params.weights[2], params.weights[3]);
    let mixed = clamp(v * m + params.color, vec4<f32>(0.0), vec4<f32>(1.0));
    let alpha = mixed.w * 255.0;
    return floor(vec4<f32>(mixed.xyz * alpha, alpha) + vec4<f32>(0.5)) / 255.0;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let device = position.xy + globals.origin;
    let pixel = vec2<i32>(floor(device));
    let clamped = params.ids.y != 0u;
    switch params.ids.x {
        case 1u: {
            return downsample(pixel, params.ids.z, clamped);
        }
        case 2u: {
            return to_unorm(bytes(blur(pixel, clamped)));
        }
        case 3u: {
            // Upsample the near reduction, optionally mixing in the far one.
            let step = f32(params.ids.z);
            var near: vec4<f32>;
            if (params.ids.z == 1u) {
                near = fetch_source(pixel, params.source, clamped, false);
            } else {
                near = to_unorm(bytes(bilinear(device / step, params.source, clamped, false)));
            }
            if (params.args.x == 0.0) {
                return near;
            }
            let far = bilinear(device / params.args.y, params.second, clamped, true);
            return to_unorm(pack_premul(near + (far - near) * params.args.x));
        }
        case 4u: {
            return color_matrices(fetch_source(pixel, params.source, clamped, false));
        }
        case 5u: {
            return vec4<f32>(0.0, 0.0, 0.0, fetch_source(pixel, params.source, clamped, false).w);
        }
        case 6u: {
            let content = bytes(fetch_source(pixel, params.source, false, false));
            var shadow: vec4<u32>;
            if (params.args.z != 0.0) {
                shadow = bytes(fetch_source(pixel - vec2<i32>(params.args.xy), params.second, false, true));
            } else {
                shadow = pack_premul(bilinear(device - params.args.xy, params.second, false, true));
            }
            let under = scale_px(bytes(params.color), shadow.w);
            return to_unorm(content + scale_px(under, 255u - content.w));
        }
        case 7u: {
            return free_matrix(fetch_source(pixel, params.source, clamped, false));
        }
        default: {
            return fetch_source(pixel, params.source, clamped, false);
        }
    }
}
