@group(0) @binding(0)
var<uniform> params: Params;

struct Params {
    resolution: vec2<f32>,
    phase: f32,
    pad: f32,
    blobs: array<vec4<f32>, 3>,
    blob_colors: array<vec4<f32>, 3>,
    card_rects: array<vec4<f32>, 40>,
    card_colors: array<vec4<f32>, 40>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[idx];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 1.0 - (p.y * 0.5 + 0.5));
    return out;
}

@fragment
fn fs_scene(in: VsOut) -> @location(0) vec4<f32> {
    let px = in.uv * params.resolution;
    let t = clamp(in.uv.x * 0.55 + in.uv.y * 0.45, 0.0, 1.0);
    let top_left = vec3<f32>(0.067, 0.086, 0.165);
    let bottom_right = vec3<f32>(0.133, 0.192, 0.306);
    var col = mix(top_left, bottom_right, t);

    for (var i = 0u; i < 3u; i = i + 1u) {
        let b = params.blobs[i];
        let bc = params.blob_colors[i];
        let d = length(px - b.xy);
        let cov = clamp(1.0 - (d - b.z + 16.0) / 32.0, 0.0, 1.0);
        let sa = bc.a * cov;
        col = bc.rgb * sa + col * (1.0 - sa);
    }
    return vec4<f32>(col, 1.0);
}

@group(0) @binding(0)
var blur_tex: texture_2d<f32>;
@group(0) @binding(1)
var blur_samp: sampler;

struct BlurParams {
    texel: vec2<f32>,
    offset: f32,
    pad: f32,
};

@group(0) @binding(2)
var<uniform> blur_params: BlurParams;

@fragment
fn fs_downsample(in: VsOut) -> @location(0) vec4<f32> {
    let o = blur_params.texel * blur_params.offset;
    var sum = textureSample(blur_tex, blur_samp, in.uv) * 4.0;
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>(-o.x, -o.y));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( o.x, -o.y));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>(-o.x,  o.y));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( o.x,  o.y));
    return sum * 0.125;
}

@fragment
fn fs_upsample(in: VsOut) -> @location(0) vec4<f32> {
    let o = blur_params.texel * blur_params.offset;
    var sum = textureSample(blur_tex, blur_samp, in.uv + vec2<f32>(-o.x * 2.0, 0.0));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>(-o.x,  o.y)) * 2.0;
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( 0.0,  o.y * 2.0));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( o.x,  o.y)) * 2.0;
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( o.x * 2.0, 0.0));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( o.x, -o.y)) * 2.0;
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>( 0.0, -o.y * 2.0));
    sum = sum + textureSample(blur_tex, blur_samp, in.uv + vec2<f32>(-o.x, -o.y)) * 2.0;
    return sum / 12.0;
}

@group(0) @binding(1)
var blurred_tex: texture_2d<f32>;
@group(0) @binding(2)
var blurred_samp: sampler;

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let px = in.uv * params.resolution;
    var col = textureSample(blurred_tex, blurred_samp, in.uv).rgb;

    for (var i = 0u; i < 40u; i = i + 1u) {
        let rc = params.card_rects[i];
        let cc = params.card_colors[i];
        let half = rc.zw * 0.5;
        let center = rc.xy + half;
        let d = sd_rounded_box(px - center, half, 14.0);
        let fill_cov = clamp(0.5 - d, 0.0, 1.0);
        if (fill_cov > 0.001) {
            let fa = cc.a * fill_cov;
            col = cc.rgb * fa + col * (1.0 - fa);
            let border_cov = clamp(1.0 - abs(d + 0.5), 0.0, 1.0) * 0.22;
            col = mix(col, vec3<f32>(1.0), border_cov);
        }
    }
    return vec4<f32>(col, 1.0);
}
