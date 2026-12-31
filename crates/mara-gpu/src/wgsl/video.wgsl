// A video picture: its planes sampled with the same integer taps as mara-cpu's
// video.rs, then the fixed point matrix, so that both tiers show the same
// colors.

// Binding 3 holds luma or a BGRA picture, 4 the chroma of NV12 or the U plane,
// 5 the V plane.
@group(0) @binding(4) var chroma_tex: texture_2d<f32>;
@group(0) @binding(5) var red_tex: texture_2d<f32>;

struct Video {
    // Device rect to draw: x0, y0, x1, y1.
    bounds: vec4<f32>,
    rect: vec4<f32>,
    radii: vec4<f32>,
    // Device to local: linear part, then translation and smoothing.
    m: vec4<f32>,
    t: vec4<f32>,
    // Device to coded picture pixels: linear part, then translation and the
    // point that the top left corner of `rect` shows.
    coded_m: vec4<f32>,
    coded_t: vec4<f32>,
    // Texels that luma and chroma samples may read: lo x, lo y, hi x, hi y.
    luma_range: vec4<i32>,
    chroma_range: vec4<i32>,
    // rv, gu, gv, bu.
    matrix: vec4<i32>,
    // Luma offset and scale, plane layout, clip record.
    yuv: vec4<i32>,
    // Samples per axis and opacity as a byte.
    draw: vec4<i32>,
}

@group(0) @binding(6) var<uniform> params: Video;

const NV12: i32 = 0;
const I420: i32 = 1;
const BGRA: i32 = 2;

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let device = mix(params.bounds.xy, params.bounds.zw, corner);
    let ndc = (device - globals.origin) / globals.size * 2.0 - vec2<f32>(1.0);
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

struct Tap {
    a: i32,
    b: i32,
    w: i32,
}

// video.rs `Channel::tap`: the two texels around coded coordinate `p`.
fn tap(p: f32, scale: f32, shift: f32, lo: i32, hi: i32) -> Tap {
    let fixed = i32(floor((p * scale + shift - 0.5) * 256.0 + 0.5));
    let held = clamp(fixed, lo * 256 - 256, hi * 256 + 256);
    let index = held >> 8u;
    return Tap(clamp(index, lo, hi), clamp(index + 1, lo, hi), held & 255);
}

fn fetch(plane: i32, at: vec2<i32>) -> vec4<i32> {
    var texel: vec4<f32>;
    if (plane == 0) {
        texel = textureLoad(image_tex, at, 0);
    } else if (plane == 1) {
        texel = textureLoad(chroma_tex, at, 0);
    } else {
        texel = textureLoad(red_tex, at, 0);
    }
    return vec4<i32>(texel * 255.0 + vec4<f32>(0.5));
}

fn bilinear(plane: i32, column: Tap, row: Tap) -> vec4<i32> {
    let a = fetch(plane, vec2<i32>(column.a, row.a));
    let b = fetch(plane, vec2<i32>(column.b, row.a));
    let c = fetch(plane, vec2<i32>(column.a, row.b));
    let d = fetch(plane, vec2<i32>(column.b, row.b));
    let top = a * (256 - column.w) + b * column.w;
    let bottom = c * (256 - column.w) + d * column.w;
    return (top * (256 - row.w) + bottom * row.w + vec4<i32>(32768)) >> vec4<u32>(16u);
}

// The picture at one device point: RGB for BGRA, else luma, U and V.
fn sample_at(device: vec2<f32>) -> vec3<i32> {
    let m = params.coded_m;
    var way = device;
    var at = params.coded_t.xy;
    if (all(params.m == vec4<f32>(1.0, 0.0, 0.0, 1.0))) {
        // From the corner, so that a moved picture samples as it did before.
        way = device + params.t.xy - params.rect.xy;
        at = params.coded_t.zw;
    }
    let p = vec2<f32>(m.x * way.x + m.z * way.y, m.y * way.x + m.w * way.y) + at;
    let l = params.luma_range;
    let column = tap(p.x, 1.0, 0.0, l.x, l.z);
    let row = tap(p.y, 1.0, 0.0, l.y, l.w);
    let first = bilinear(0, column, row);
    if (params.yuv.z == BGRA) {
        return first.xyz;
    }
    // Chroma is co-sited with the left luma column and centred between rows.
    let c = params.chroma_range;
    let chroma_column = tap(p.x, 0.5, 0.25, c.x, c.z);
    let chroma_row = tap(p.y, 0.5, 0.0, c.y, c.w);
    let second = bilinear(1, chroma_column, chroma_row);
    if (params.yuv.z == NV12) {
        return vec3<i32>(first.x, second.x, second.y);
    }
    return vec3<i32>(first.x, second.x, bilinear(2, chroma_column, chroma_row).x);
}

fn convert(yuv: vec3<i32>) -> vec3<i32> {
    let luma = params.yuv.y * (yuv.x - params.yuv.x) + 32768;
    let u = yuv.y - 128;
    let v = yuv.z - 128;
    let k = params.matrix;
    let rgb = vec3<i32>(luma + k.x * v, luma - k.y * u - k.z * v, luma + k.w * u) >> vec3<u32>(16u);
    return clamp(rgb, vec3<i32>(0), vec3<i32>(255));
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let device = position.xy + globals.origin;
    let m = params.m;
    let local = vec2<f32>(
        m.x * device.x + m.z * device.y + params.t.x,
        m.y * device.x + m.w * device.y + params.t.y,
    ) - params.rect.xy;
    let shape = Shape(vec4<f32>(0.0, 0.0, params.rect.zw), params.radii, params.radii, params.t.z);
    var cover = shape_coverage(shape, local, m);
    if (cover <= 0.0) {
        return vec4<f32>(0.0);
    }
    let node = bitcast<u32>(params.yuv.w);
    if (node != NONE) {
        // Only a moved shape has a device space twin.
        let moved = all(m == vec4<f32>(1.0, 0.0, 0.0, 1.0));
        var drawn = shape;
        drawn.rect = vec4<f32>(params.rect.xy - params.t.xy, params.rect.zw);
        cover = cover * clip_coverage(node, device, drawn, moved);
    }
    let coverage = byte(cover);
    if (coverage == 0u) {
        return vec4<f32>(0.0);
    }
    let n = params.draw.x;
    var value: vec3<i32>;
    if (n <= 1) {
        value = sample_at(device);
    } else {
        // Averaged, so that a shrunk picture does not shimmer.
        let corner = floor(device);
        var sum = vec3<i32>(0);
        for (var j = 0; j < n; j = j + 1) {
            for (var i = 0; i < n; i = i + 1) {
                let offset = (vec2<f32>(f32(i), f32(j)) + vec2<f32>(0.5)) / f32(n);
                sum = sum + sample_at(corner + offset);
            }
        }
        let count = n * n;
        value = (sum + vec3<i32>(count / 2)) / vec3<i32>(count);
    }
    if (params.yuv.z != BGRA) {
        value = convert(value);
    }
    let color = vec4<u32>(vec3<u32>(value), 255u);
    return to_unorm(scale_px(scale_px(color, u32(params.draw.y)), coverage));
}
