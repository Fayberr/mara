// Composites a finished layer onto its parent: opacity, blend modes, masks,
// shape clips and projective transforms, as layers.rs does.

@group(0) @binding(4) var layer_tex: texture_2d<f32>;
// Copy of the parent under the layer, for blend modes that read it.
@group(0) @binding(5) var below_tex: texture_2d<f32>;

struct Composite {
    // Device rect to draw: x0, y0, x1, y1.
    bounds: vec4<f32>,
    // Device rect held by the layer texture: x, y, width, height.
    work: vec4<f32>,
    // Device origin of the parent copy.
    below: vec4<f32>,
    // Rows of the inverse homography.
    inverse0: vec4<f32>,
    inverse1: vec4<f32>,
    inverse2: vec4<f32>,
    // Edge lines of the projected quad, inside is positive.
    lines: array<vec4<f32>, 4>,
    // The layer bounds in layer space: x, y, width, height.
    source: vec4<f32>,
    // Blend mode, layer clip record, outer clip record, mask brush record.
    ids: vec4<u32>,
    // Opacity, flags, whether there is a source shape, its smoothing.
    opacity: vec4<f32>,
    // A layer's single painted surface in device space: rect and radii. Its
    // edge is not covered again by the clips.
    shape: vec4<f32>,
    radii: vec4<f32>,
    // For mode 16, BlendMode::shares: of the layer, then of what is below.
    shares: vec4<f32>,
}

@group(0) @binding(6) var<uniform> params: Composite;

const PROJECTED: u32 = 1u;
const HAS_QUAD: u32 = 2u;
const LUMINANCE: u32 = 4u;

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let device = mix(params.bounds.xy, params.bounds.zw, corner);
    let ndc = (device - globals.origin) / globals.size * 2.0 - vec2<f32>(1.0);
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

fn layer_texel(x: i32, y: i32) -> vec4<u32> {
    let origin = vec2<i32>(params.work.xy);
    let size = vec2<i32>(params.work.zw);
    let at = vec2<i32>(x, y) - origin;
    if (at.x < 0 || at.y < 0 || at.x >= size.x || at.y >= size.y) {
        return vec4<u32>(0u);
    }
    return bytes(textureLoad(layer_tex, at, 0));
}

fn brush_coverage(point: vec2<f32>) -> f32 {
    if (params.ids.w == NONE) {
        return 1.0;
    }
    let p = to_unorm(paint_color(params.ids.w, point, vec4<f32>(0.0), false, Sample()));
    if ((u32(params.opacity.y) & LUMINANCE) == 0u) {
        return p.w;
    }
    if (p.w == 0.0) {
        return 0.0;
    }
    let lum = 0.2126 * to_linear1(p.x / p.w) + 0.7152 * to_linear1(p.y / p.w) + 0.0722 * to_linear1(p.z / p.w);
    return lum * p.w;
}

// Coverage of the layer's own clip and mask at a device pixel.
fn node_coverage(point: vec2<f32>) -> f32 {
    let shape = Shape(params.shape, params.radii, params.radii, params.opacity.w);
    return clip_coverage(params.ids.y, point, shape, params.opacity.z != 0.0) * brush_coverage(point);
}

struct Line {
    n: vec2<f32>,
    offset: f32,
}

// Exact area of the unit pixel at `p` inside the convex quad (project.rs).
fn pixel_area(p: vec2<f32>) -> f32 {
    var offsets: array<f32, 4>;
    var interior = true;
    for (var i = 0; i < 4; i = i + 1) {
        let line = params.lines[i];
        offsets[i] = line.x * p.x + line.y * p.y + line.z;
        let r = (abs(line.x) + abs(line.y)) * 0.5;
        if (offsets[i] <= -r) {
            return 0.0;
        }
        interior = interior && offsets[i] >= r;
    }
    if (interior) {
        return 1.0;
    }
    var points: array<vec2<f32>, 8>;
    points[0] = vec2<f32>(-0.5, -0.5);
    points[1] = vec2<f32>(0.5, -0.5);
    points[2] = vec2<f32>(0.5, 0.5);
    points[3] = vec2<f32>(-0.5, 0.5);
    var len = 4;
    for (var i = 0; i < 4; i = i + 1) {
        let n = params.lines[i].xy;
        let offset = offsets[i];
        var next: array<vec2<f32>, 8>;
        var count = 0;
        var a = points[len - 1];
        var da = dot(n, a) + offset;
        for (var j = 0; j < len; j = j + 1) {
            let b = points[j];
            let db = dot(n, b) + offset;
            if ((da >= 0.0) != (db >= 0.0)) {
                let t = da / (da - db);
                next[count] = a + (b - a) * t;
                count = count + 1;
            }
            if (db >= 0.0 && count < 8) {
                next[count] = b;
                count = count + 1;
            }
            a = b;
            da = db;
        }
        if (count < 3) {
            return 0.0;
        }
        points = next;
        len = count;
    }
    var a = points[len - 1];
    var area = 0.0;
    for (var j = 0; j < len; j = j + 1) {
        let b = points[j];
        area = area + a.x * b.y - a.y * b.x;
        a = b;
    }
    return clamp(abs(area) * 0.5, 0.0, 1.0);
}

struct Sampled {
    color: vec4<u32>,
    coverage: f32,
}

fn projected(p: vec2<f32>) -> Sampled {
    let flags = u32(params.opacity.y);
    var coverage = -1.0;
    if ((flags & HAS_QUAD) != 0u) {
        coverage = pixel_area(p);
        if (coverage == 0.0) {
            return Sampled(vec4<u32>(0u), 0.0);
        }
    }
    let h = vec3<f32>(p, 1.0);
    let w = dot(params.inverse2.xyz, h);
    if (w == 0.0) {
        return Sampled(vec4<u32>(0u), 0.0);
    }
    let src = vec2<f32>(dot(params.inverse0.xyz, h), dot(params.inverse1.xyz, h)) / w;
    if (coverage < 0.0) {
        // The quad crosses the camera plane: antialias with the local inverse.
        let a = params.inverse0.x;
        let b = params.inverse0.y;
        let d = params.inverse1.x;
        let e = params.inverse1.y;
        let g = params.inverse2.x;
        let i = params.inverse2.y;
        let m = vec4<f32>((a - g * src.x) / w, (d - g * src.y) / w, (b - i * src.x) / w, (e - i * src.y) / w);
        let s = Shape(params.source, vec4<f32>(0.0), vec4<f32>(0.0), 0.0);
        coverage = shape_coverage(s, src, m);
    }
    if (!(coverage > 0.0)) {
        return Sampled(vec4<u32>(0u), 0.0);
    }
    let at = clamp(src, params.source.xy, params.source.xy + params.source.zw) - vec2<f32>(0.5);
    let f = floor(at);
    let uv = at - f;
    let lo = vec2<i32>(params.work.xy);
    let hi = lo + vec2<i32>(params.work.zw) - vec2<i32>(1);
    let masked = params.ids.y != NONE || params.ids.w != NONE;
    var tap: array<vec4<f32>, 4>;
    for (var n = 0; n < 4; n = n + 1) {
        let at_i = clamp(vec2<i32>(f) + vec2<i32>(n & 1, n >> 1), lo, hi);
        var c = layer_texel(at_i.x, at_i.y);
        if (masked) {
            c = scale_px(c, byte(node_coverage(vec2<f32>(at_i) + vec2<f32>(0.5))));
        }
        tap[n] = to_unorm(c);
    }
    let top = tap[0] + (tap[1] - tap[0]) * uv.x;
    let bottom = tap[2] + (tap[3] - tap[2]) * uv.x;
    return Sampled(pack_premul(top + (bottom - top) * uv.y), coverage);
}

fn hard_light(s: f32, d: f32) -> f32 {
    if (s <= 0.5) {
        return 2.0 * s * d;
    }
    return 1.0 - 2.0 * (1.0 - s) * (1.0 - d);
}

fn separable(s: f32, d: f32, mode: u32) -> f32 {
    switch mode {
        case 1u: {
            return s * d;
        }
        case 2u: {
            return s + d - s * d;
        }
        case 3u: {
            return hard_light(d, s);
        }
        case 4u: {
            return min(s, d);
        }
        case 5u: {
            return max(s, d);
        }
        case 6u: {
            if (d == 0.0) {
                return 0.0;
            }
            if (s == 1.0) {
                return 1.0;
            }
            return min(d / (1.0 - s), 1.0);
        }
        case 7u: {
            if (d == 1.0) {
                return 1.0;
            }
            if (s == 0.0) {
                return 0.0;
            }
            return 1.0 - min((1.0 - d) / s, 1.0);
        }
        case 8u: {
            return hard_light(s, d);
        }
        case 9u: {
            if (s <= 0.5) {
                return d - (1.0 - 2.0 * s) * d * (1.0 - d);
            }
            var curve = sqrt(d);
            if (d <= 0.25) {
                curve = ((16.0 * d - 12.0) * d + 4.0) * d;
            }
            return d + (2.0 * s - 1.0) * (curve - d);
        }
        case 10u: {
            return abs(d - s);
        }
        case 11u: {
            return s + d - 2.0 * s * d;
        }
        default: {
            return s;
        }
    }
}

fn lum(c: vec3<f32>) -> f32 {
    return 0.3 * c.x + 0.59 * c.y + 0.11 * c.z;
}

fn saturation(c: vec3<f32>) -> f32 {
    return max(c.x, max(c.y, c.z)) - min(c.x, min(c.y, c.z));
}

fn set_sat(c: vec3<f32>, value: f32) -> vec3<f32> {
    let lo = min(c.x, min(c.y, c.z));
    let range = saturation(c);
    if (range > 0.0) {
        return (c - vec3<f32>(lo)) * value / range;
    }
    return vec3<f32>(0.0);
}

fn set_lum(c_in: vec3<f32>, value: f32) -> vec3<f32> {
    let delta = value - lum(c_in);
    var c = c_in + vec3<f32>(delta);
    let lo = min(c.x, min(c.y, c.z));
    let hi = max(c.x, max(c.y, c.z));
    if (lo < 0.0) {
        c = vec3<f32>(value) + (c - vec3<f32>(value)) * value / (value - lo);
    }
    if (hi > 1.0) {
        c = vec3<f32>(value) + (c - vec3<f32>(value)) * (1.0 - value) / (hi - value);
    }
    return c;
}

fn blend(src: vec4<u32>, dst: vec4<u32>, mode: u32) -> vec4<u32> {
    if (src.w == 0u || dst.w == 0u) {
        return src + scale_px(dst, 255u - src.w);
    }
    let sc = to_unorm(src);
    let dc = to_unorm(dst);
    let s = sc.xyz / sc.w;
    let d = dc.xyz / dc.w;
    var mixed: vec3<f32>;
    if (mode == 12u) {
        mixed = set_lum(set_sat(s, saturation(d)), lum(d));
    } else if (mode == 13u) {
        mixed = set_lum(set_sat(d, saturation(s)), lum(d));
    } else if (mode == 14u) {
        mixed = set_lum(s, lum(d));
    } else if (mode == 15u) {
        mixed = set_lum(d, lum(s));
    } else {
        mixed = vec3<f32>(separable(s.x, d.x, mode), separable(s.y, d.y, mode), separable(s.z, d.z, mode));
    }
    let both = sc.w * dc.w;
    let rgb = (1.0 - dc.w) * sc.xyz + (1.0 - sc.w) * dc.xyz + both * mixed;
    return pack_premul(vec4<f32>(rgb, sc.w + (1.0 - sc.w) * dc.w));
}

// The sum of two pixels, no color above its alpha.
fn sum_px(a: vec4<u32>, b: vec4<u32>) -> vec4<u32> {
    let alpha = min(a.w + b.w, 255u);
    return min(a + b, vec4<u32>(alpha));
}

// `cover_composite` of mara-cpu, in whole numbers.
fn cover_blend(src: vec4<u32>, dst: vec4<u32>, outer: u32) -> vec4<u32> {
    let k = params.shares;
    let share = vec2<u32>(k.xz * 255.0 + k.yw * vec2<f32>(f32(dst.w), f32(src.w)));
    let mixed = sum_px(scale_px(src, share.x), scale_px(dst, share.y));
    return sum_px(scale_px(mixed, outer), scale_px(dst, 255u - outer));
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let device = position.xy + globals.origin;
    let pixel = vec2<i32>(floor(device));
    var sampled: Sampled;
    if ((u32(params.opacity.y) & PROJECTED) != 0u) {
        sampled = projected(device);
    } else {
        let c = layer_texel(pixel.x, pixel.y);
        var coverage = 0.0;
        if (any(c != vec4<u32>(0u))) {
            coverage = node_coverage(device);
        }
        sampled = Sampled(c, coverage);
    }
    // Only a projected layer still has its parent's clips to apply: they are
    // part of the layer's own chain otherwise.
    let none = Shape(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), 0.0);
    var outer = clip_coverage(params.ids.z, device, none, false);
    var q = sampled.coverage * params.opacity.x;
    let cuts = params.ids.x == 16u;
    if (!cuts) {
        q = q * outer;
        outer = 1.0;
    }
    let src = scale_px(sampled.color, byte(q));
    if (params.ids.x == 0u) {
        return to_unorm(src);
    }
    let below = bytes(textureLoad(below_tex, pixel - vec2<i32>(params.below.xy), 0));
    if (cuts) {
        return to_unorm(cover_blend(src, below, byte(outer)));
    }
    return to_unorm(blend(src, below, params.ids.x));
}
