// The liquid glass lens: samples a filtered backdrop through the same B-spline
// bevel field as mara-cpu (lens.rs) and lights the rim.

@group(0) @binding(4) var backdrop_tex: texture_2d<f32>;
// The CPU-built distance field (R32Float).
@group(0) @binding(5) var field_tex: texture_2d<f32>;

struct GlassParams {
    bounds: vec4<f32>,
    // Device rect held by the backdrop texture: x, y, width, height.
    view: vec4<f32>,
    rect: vec4<f32>,
    rx: vec4<f32>,
    ry: vec4<f32>,
    // Field origin, step, bevel width.
    field: vec4<f32>,
    // Field width and height in samples, forced coverage flag, smoothing.
    size: vec4<f32>,
    // Refraction, dispersion, rim light, noise.
    glass: vec4<f32>,
    // Pixel rect with no optics at all: x0, y0, x1, y1.
    core: vec4<f32>,
}

@group(0) @binding(6) var<uniform> params: GlassParams;

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let device = mix(params.bounds.xy, params.bounds.zw, corner);
    let ndc = (device - globals.origin) / globals.size * 2.0 - vec2<f32>(1.0);
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

fn view_clamped(x: i32, y: i32) -> vec4<u32> {
    let origin = vec2<i32>(params.view.xy);
    let size = vec2<i32>(params.view.zw);
    let at = clamp(vec2<i32>(x, y) - origin, vec2<i32>(0), size - vec2<i32>(1));
    return bytes(textureLoad(backdrop_tex, at, 0));
}

// The CPU's packed bilinear with 8 bit fractions, reproduced exactly.
fn mix8(a: vec4<u32>, b: vec4<u32>, t: u32) -> vec4<u32> {
    let tt = min(t, 256u);
    return (a * (256u - tt) + b * tt + vec4<u32>(128u)) >> vec4<u32>(8u);
}

fn sample_view(p: vec2<f32>) -> vec4<u32> {
    let q = p - vec2<f32>(0.5);
    let f = floor(q);
    let i = vec2<i32>(f);
    let frac = vec2<u32>((q - f) * 256.0 + vec2<f32>(0.5));
    let a = view_clamped(i.x, i.y);
    let b = view_clamped(i.x + 1, i.y);
    let c = view_clamped(i.x, i.y + 1);
    let d = view_clamped(i.x + 1, i.y + 1);
    return mix8(mix8(a, b, frac.x), mix8(c, d, frac.x), frac.y);
}

struct Optics {
    offset: vec2<f32>,
    rim: f32,
}

struct Basis {
    w: vec4<f32>,
    d: vec4<f32>,
}

fn cubic_basis(t: f32) -> Basis {
    let a = 1.0 - t;
    let w = vec4<f32>(
        a * a * a / 6.0,
        (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0,
        (4.0 - 6.0 * a * a + 3.0 * a * a * a) / 6.0,
        t * t * t / 6.0,
    );
    let d = vec4<f32>(-0.5 * a * a, -2.0 * t + 1.5 * t * t, 2.0 * a - 1.5 * a * a, 0.5 * t * t);
    return Basis(w, d);
}

fn optics(p: vec2<f32>) -> Optics {
    let step = params.field.z;
    let width = params.field.w;
    if (width <= 0.0) {
        return Optics(vec2<f32>(0.0), 0.0);
    }
    let at = (p - params.field.xy) / step;
    let base = floor(at);
    let bx = cubic_basis(at.x - base.x);
    let by = cubic_basis(at.y - base.y);
    let i = vec2<i32>(base);
    let limit = vec2<i32>(params.size.xy) - vec2<i32>(1);
    var depth = 0.0;
    var gx = 0.0;
    var gy = 0.0;
    for (var j = 0; j < 4; j = j + 1) {
        let row = clamp(i.y + j - 1, 0, limit.y);
        for (var k = 0; k < 4; k = k + 1) {
            let col = clamp(i.x + k - 1, 0, limit.x);
            let v = textureLoad(field_tex, vec2<i32>(col, row), 0).x;
            depth = depth + v * bx.w[k] * by.w[j];
            gx = gx + v * bx.d[k] * by.w[j];
            gy = gy + v * bx.w[k] * by.d[j];
        }
    }
    depth = clamp(depth / width, 0.0, 1.0);
    gx = gx / step;
    gy = gy / step;
    let gradient = min(sqrt(gx * gx + gy * gy), 1.0);
    let easing = 1.0 - depth * depth * (3.0 - 2.0 * depth);
    let bevel = 0.96 * easing * gradient;
    let eta = 1.0 / 1.5;
    let cos_i = sqrt(1.0 - bevel * bevel);
    let k = sqrt(1.0 - eta * eta * bevel * bevel) - eta * cos_i;
    let bend = k * (0.96 * easing) / (eta + k * cos_i) * min(width / (4.0 * step), 1.0);
    let direction = clamp(0.55 * gx + 0.83 * gy, -1.0, 1.0);
    let shallow = 1.0 - depth;
    let rim = shallow * shallow * shallow * shallow * (0.08 + 0.50 * max(direction, 0.0));
    let inner = max(1.0 - abs((depth - 0.71) / 0.27), 0.0);
    let reflected = inner * inner * (0.045 + 0.11 * max(-direction, 0.0));
    return Optics(vec2<f32>(gx * bend, gy * bend), (rim + reflected) * params.glass.z * gradient);
}

fn grain(x: i32, y: i32) -> i32 {
    var hash = (bitcast<u32>(x) * 0x9e3779b9u) ^ (bitcast<u32>(y) * 0x85ebca6bu);
    hash = (hash ^ (hash >> 16u)) * 0x7feb352du;
    let v = (f32(hash >> 24u) - 127.5) * clamp(params.glass.w, 0.0, 1.0);
    return i32(sign(v) * floor(abs(v) + 0.5));
}

fn illuminate(px: vec4<u32>, rim: u32, noise: i32) -> vec4<u32> {
    if (rim == 0u && noise == 0) {
        return px;
    }
    let a = i32(px.w);
    var g = noise;
    if (a != 255) {
        g = noise * a / 255;
    }
    var c = vec3<i32>(px.xyz);
    if (rim != 0u) {
        let v0 = min(px.xyz, vec3<u32>(px.w));
        let lift = vec3<u32>(mul255(px.w - v0.x, rim), mul255(px.w - v0.y, rim), mul255(px.w - v0.z, rim));
        c = vec3<i32>(v0 + lift);
    }
    c = clamp(c + vec3<i32>(g), vec3<i32>(0), vec3<i32>(a));
    return vec4<u32>(vec3<u32>(c), px.w);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let p = position.xy + globals.origin;
    let pixel = vec2<i32>(floor(p));
    let core = params.core;
    if (p.x >= core.x && p.y >= core.y && p.x < core.z && p.y < core.w) {
        return to_unorm(illuminate(view_clamped(pixel.x, pixel.y), 0u, grain(pixel.x, pixel.y)));
    }
    var coverage = 255u;
    if (params.size.z == 0.0) {
        let s = Shape(params.rect, params.rx, params.ry, params.size.w);
        coverage = byte(shape_coverage(s, p, vec4<f32>(1.0, 0.0, 0.0, 1.0)));
    }
    if (coverage == 0u) {
        return vec4<f32>(0.0);
    }
    let o = optics(p);
    // Offsets and rim are quantized like the CPU's cached cells.
    let q = vec2<f32>(sign(o.offset) * floor(abs(o.offset) * 32767.0 + vec2<f32>(0.5)));
    let rim = byte(o.rim);
    var px: vec4<u32>;
    if (all(q == vec2<f32>(0.0))) {
        px = view_clamped(pixel.x, pixel.y);
    } else {
        let d = q * (1.0 / 32767.0);
        let refraction = params.glass.x;
        px = sample_view(p + d * refraction);
        let dispersion = params.glass.y;
        if (dispersion != 0.0) {
            let red = sample_view(p + d * (refraction - dispersion));
            let blue = sample_view(p + d * (refraction + dispersion));
            px = vec4<u32>(min(red.x, px.w), px.y, min(blue.z, px.w), px.w);
        }
    }
    px = illuminate(px, rim, grain(pixel.x, pixel.y));
    if (coverage != 255u) {
        px = scale_px(px, coverage);
    }
    return to_unorm(px);
}
