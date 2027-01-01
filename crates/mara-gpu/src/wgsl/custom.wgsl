
// Added by Mara after the application's source. The application writes
//
//     fn effect(in: MaraInput) -> vec4<f32>   // straight alpha, sRGB encoded
//
// and may declare `@group(0) @binding(1) var<uniform> ...` for the bytes of
// `ShaderEffect::uniforms`.

struct MaraInput {
    // Center of the pixel, in device pixels.
    position: vec2<f32>,
    // Position inside the shape's bounds, 0 to 1.
    uv: vec2<f32>,
    // Width and height of the bounds, in device pixels.
    size: vec2<f32>,
    // The bounds: x, y, width, height.
    bounds: vec4<f32>,
    // Seconds.
    time: f32,
}

struct MaraGlobals {
    size: vec2<f32>,
    origin: vec2<f32>,
}

struct MaraParams {
    // Rect drawn: x0, y0, x1, y1.
    area: vec4<f32>,
    bounds: vec4<f32>,
    // Rect held by the backdrop texture: x, y, width, height.
    view: vec4<f32>,
    // Seconds, backdrop flag.
    time: vec4<f32>,
}

@group(0) @binding(0) var<uniform> mara_globals: MaraGlobals;
@group(0) @binding(4) var mara_backdrop: texture_2d<f32>;
@group(0) @binding(6) var<uniform> mara_params: MaraParams;

fn mara_fetch(at: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(mara_params.view.zw) - vec2<i32>(1);
    return textureLoad(mara_backdrop, clamp(at, vec2<i32>(0), last), 0);
}

// The filtered backdrop at a device position, straight alpha, bilinear and
// clamped to its edges. Transparent outside backdrop effects.
fn backdrop(p: vec2<f32>) -> vec4<f32> {
    if (mara_params.time.y == 0.0) {
        return vec4<f32>(0.0);
    }
    let q = p - mara_params.view.xy - vec2<f32>(0.5);
    let f = floor(q);
    let t = q - f;
    let i = vec2<i32>(f);
    let top = mix(mara_fetch(i), mara_fetch(i + vec2<i32>(1, 0)), t.x);
    let bottom = mix(mara_fetch(i + vec2<i32>(0, 1)), mara_fetch(i + vec2<i32>(1, 1)), t.x);
    let c = floor(mix(top, bottom, t.y) * 255.0 + vec4<f32>(0.5));
    if (c.w == 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(c.xyz / c.w, c.w / 255.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let device = mix(mara_params.area.xy, mara_params.area.zw, corner);
    let ndc = (device - mara_globals.origin) / mara_globals.size * 2.0 - vec2<f32>(1.0);
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

// An effect can reach outside its box even when a logical axis has no extent.
fn mara_uv(pos: vec2<f32>, size: vec2<f32>) -> vec2<f32> {
    let has_extent = size != vec2<f32>(0.0);
    let divisor = select(vec2<f32>(1.0), size, has_extent);
    return select(vec2<f32>(0.0), pos / divisor, has_extent);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let device = position.xy + mara_globals.origin;
    let b = mara_params.bounds;
    let c = effect(MaraInput(device, mara_uv(device - b.xy, b.zw), b.zw, b, mara_params.time.x));
    let a = clamp(c.w, 0.0, 1.0);
    let premultiplied = vec4<f32>(clamp(c.xyz, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
    return floor(premultiplied * 255.0 + vec4<f32>(0.5)) / 255.0;
}
