cbuffer SceneParams : register(b0) {
    float2 u_resolution;
    float u_phase;
    float u_pad;
    float4 u_blobs[3];
    float4 u_blob_colors[3];
    float4 u_card_rects[40];
    float4 u_card_colors[40];
};

cbuffer BlurParams : register(b1) {
    float2 u_texel;
    float u_offset;
    float u_blur_pad;
};

Texture2D u_tex : register(t0);
SamplerState u_samp : register(s0);

struct VsOut {
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

VsOut vs_fullscreen(uint idx : SV_VertexID) {
    float2 positions[3] = {
        float2(-1.0, -1.0),
        float2(3.0, -1.0),
        float2(-1.0, 3.0)
    };
    float2 p = positions[idx];
    VsOut o;
    o.pos = float4(p, 0.0, 1.0);
    o.uv = float2(p.x * 0.5 + 0.5, 1.0 - (p.y * 0.5 + 0.5));
    return o;
}

float4 ps_scene(VsOut input) : SV_TARGET {
    float2 px = input.uv * u_resolution;
    float t = saturate(input.uv.x * 0.55 + input.uv.y * 0.45);
    float3 top_left = float3(0.067, 0.086, 0.165);
    float3 bottom_right = float3(0.133, 0.192, 0.306);
    float3 col = lerp(top_left, bottom_right, t);

    [unroll]
    for (int i = 0; i < 3; i++) {
        float4 b = u_blobs[i];
        float4 bc = u_blob_colors[i];
        float d = length(px - b.xy);
        float cov = saturate(1.0 - (d - b.z + 16.0) / 32.0);
        float sa = bc.a * cov;
        col = bc.rgb * sa + col * (1.0 - sa);
    }
    return float4(col, 1.0);
}

float4 ps_downsample(VsOut input) : SV_TARGET {
    float2 o = u_texel * u_offset;
    float4 sum = u_tex.Sample(u_samp, input.uv) * 4.0;
    sum += u_tex.Sample(u_samp, input.uv + float2(-o.x, -o.y));
    sum += u_tex.Sample(u_samp, input.uv + float2( o.x, -o.y));
    sum += u_tex.Sample(u_samp, input.uv + float2(-o.x,  o.y));
    sum += u_tex.Sample(u_samp, input.uv + float2( o.x,  o.y));
    return sum * 0.125;
}

float4 ps_upsample(VsOut input) : SV_TARGET {
    float2 o = u_texel * u_offset;
    float4 sum = u_tex.Sample(u_samp, input.uv + float2(-o.x * 2.0, 0.0));
    sum += u_tex.Sample(u_samp, input.uv + float2(-o.x,  o.y)) * 2.0;
    sum += u_tex.Sample(u_samp, input.uv + float2( 0.0,  o.y * 2.0));
    sum += u_tex.Sample(u_samp, input.uv + float2( o.x,  o.y)) * 2.0;
    sum += u_tex.Sample(u_samp, input.uv + float2( o.x * 2.0, 0.0));
    sum += u_tex.Sample(u_samp, input.uv + float2( o.x, -o.y)) * 2.0;
    sum += u_tex.Sample(u_samp, input.uv + float2( 0.0, -o.y * 2.0));
    sum += u_tex.Sample(u_samp, input.uv + float2(-o.x, -o.y)) * 2.0;
    return sum / 12.0;
}

float sd_rounded_box(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + float2(r, r);
    return length(max(q, float2(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

float4 ps_composite(VsOut input) : SV_TARGET {
    float2 px = input.uv * u_resolution;
    float3 col = u_tex.Sample(u_samp, input.uv).rgb;

    [loop]
    for (int i = 0; i < 40; i++) {
        float4 rc = u_card_rects[i];
        float4 cc = u_card_colors[i];
        float2 half_sz = rc.zw * 0.5;
        float2 center = rc.xy + half_sz;
        float d = sd_rounded_box(px - center, half_sz, 14.0);
        float fill_cov = saturate(0.5 - d);
        if (fill_cov > 0.001) {
            float fa = cc.a * fill_cov;
            col = cc.rgb * fa + col * (1.0 - fa);
            float border_cov = saturate(1.0 - abs(d + 0.5)) * 0.22;
            col = lerp(col, float3(1.0, 1.0, 1.0), border_cov);
        }
    }
    return float4(col, 1.0);
}
