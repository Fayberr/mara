
// Added by Mara after the application's source, with the struct of its parameters. The
// application writes
//
//     fn paint(at: Place) -> vec4<f32>   // straight alpha, sRGB encoded
//
// and reads its parameters as `params.name`. Names that start with `mara` are Mara's.

struct Place {
    // From the top left corner of the box, in logical pixels, turned and scaled with it.
    pos: vec2<f32>,
    // The same from 0 to 1. Outside of that range beyond the box.
    uv: vec2<f32>,
    // Width and height of the box in logical pixels.
    size: vec2<f32>,
    // Device pixels per logical pixel, without transforms.
    scale: f32,
    // Seconds it has been shown, 0 unless the effect is timed.
    time: f32,
    // The pointer, measured like `pos`, if the effect follows it.
    pointer: vec2<f32>,
    // 1 while the pointer is over the box, otherwise 0.
    hover: f32,
}

@group(0) @binding(1) var<uniform> params: Params;

var<private> mara_device: vec2<f32>;
var<private> mara_pos: vec2<f32>;

fn effect(in: MaraInput) -> vec4<f32> {
    let d = in.position - params.mara_origin.xy;
    let m = params.mara_inverse;
    let pos = vec2<f32>(m.x * d.x + m.z * d.y, m.y * d.x + m.w * d.y);
    let size = params.mara_box.xy;
    mara_device = in.position;
    mara_pos = pos;
    return paint(Place(
        pos, mara_uv(pos, size), size, params.mara_box.z, params.mara_box.w,
        params.mara_pointer.xy, params.mara_pointer.z,
    ));
}

fn mara_texel(at: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(mara_params.view.zw) - vec2<i32>(1);
    if (params.mara_origin.w == 1.0 && any(at != clamp(at, vec2<i32>(0), last))) {
        return vec4<f32>(0.0);
    }
    return mara_fetch(at);
}

// What the effect changes, at a position measured like `at.pos`: the element with its
// children, or what is behind it. Smooth between pixels, transparent outside. It reaches no
// further from the pixel being painted than the effect has declared.
fn picture(pos: vec2<f32>) -> vec4<f32> {
    if (params.mara_origin.w == 0.0) {
        return vec4<f32>(0.0);
    }
    let d = pos - mara_pos;
    let m = params.mara_forward;
    let reach = vec2<f32>(params.mara_origin.z);
    let step = clamp(vec2<f32>(m.x * d.x + m.z * d.y, m.y * d.x + m.w * d.y), -reach, reach);
    let q = mara_device + step - mara_params.view.xy - vec2<f32>(0.5);
    let f = floor(q);
    let t = q - f;
    let i = vec2<i32>(f);
    let top = mix(mara_texel(i), mara_texel(i + vec2<i32>(1, 0)), t.x);
    let bottom = mix(mara_texel(i + vec2<i32>(0, 1)), mara_texel(i + vec2<i32>(1, 1)), t.x);
    return straight(mix(top, bottom, t.y));
}

// How far a step of whole pixels on the screen is, measured like `at.pos`. Reading the picture
// at such steps from `at.pos` gives its pixels as they are, also where it is turned or scaled.
fn pixel_step(steps: vec2<f32>) -> vec2<f32> {
    let m = params.mara_inverse;
    return vec2<f32>(m.x * steps.x + m.z * steps.y, m.y * steps.x + m.w * steps.y);
}

// A color with its alpha multiplied in. Sums and averages of colors are made of these.
fn premultiplied(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.xyz * color.w, color.w);
}

// The opposite of `premultiplied`.
fn straight(color: vec4<f32>) -> vec4<f32> {
    if (color.w <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(color.xyz / color.w, color.w);
}

// From one color to another without dark edges where one is transparent.
fn blend(from_color: vec4<f32>, to_color: vec4<f32>, amount: f32) -> vec4<f32> {
    return straight(mix(premultiplied(from_color), premultiplied(to_color), amount));
}

// One color laid on another.
fn over(top: vec4<f32>, bottom: vec4<f32>) -> vec4<f32> {
    return straight(premultiplied(top) + premultiplied(bottom) * (1.0 - top.w));
}

// A random number from 0 to 1 for a whole cell of a grid.
fn random(cell: vec2<f32>) -> f32 {
    let c = bitcast<vec2<u32>>(vec2<i32>(floor(cell)));
    var h = c.x * 0x8da6b343u + c.y * 0xd8163841u;
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777215.0;
}

// Smooth noise from 0 to 1, with bumps about one unit wide.
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let t = f * f * f * (f * (f * 6.0 - vec2<f32>(15.0)) + vec2<f32>(10.0));
    let top = mix(random(i), random(i + vec2<f32>(1.0, 0.0)), t.x);
    let bottom = mix(random(i + vec2<f32>(0.0, 1.0)), random(i + vec2<f32>(1.0, 1.0)), t.x);
    return mix(top, bottom, t.y);
}

// Noise from 0 to 1 with finer and finer detail, up to 8 layers of it.
fn turbulence(p: vec2<f32>, layers: i32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var size = 1.0;
    var q = p;
    for (var i = 0; i < clamp(layers, 1, 8); i = i + 1) {
        sum = sum + noise(q) * size;
        total = total + size;
        size = size * 0.5;
        q = q * 2.0 + vec2<f32>(17.0, 31.0);
    }
    return sum / total;
}
