
@group(0) @binding(5) var mara_images: texture_2d<f32>;

fn mara_image_texel(at: vec2<i32>, place: vec4<f32>) -> vec4<f32> {
    let size = vec2<i32>(place.yz);
    var p = clamp(at, vec2<i32>(0), size - vec2<i32>(1));
    if (place.w >= 2.0) {
        p = at - vec2<i32>(floor(vec2<f32>(at) / place.yz)) * size;
    }
    return textureLoad(mara_images, p + vec2<i32>(i32(place.x), 0), 0);
}

// Width and height of a picture in its own pixels. The first one has the index 0.
fn image_size(index: i32) -> vec2<f32> {
    return params.mara_images[clamp(index, 0, 3)].yz;
}

// A picture at a position from 0 to 1. Outside of it repeats, or its edge goes on.
fn image(index: i32, uv: vec2<f32>) -> vec4<f32> {
    let place = params.mara_images[clamp(index, 0, 3)];
    if (any(place.yz <= vec2<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    let soft = place.w == 1.0 || place.w == 3.0;
    let q = uv * place.yz - select(vec2<f32>(0.0), vec2<f32>(0.5), soft);
    let f = floor(q);
    let i = vec2<i32>(f);
    if (!soft) {
        return straight(mara_image_texel(i, place));
    }
    let t = q - f;
    let top = mix(
        mara_image_texel(i, place),
        mara_image_texel(i + vec2<i32>(1, 0), place),
        t.x,
    );
    let bottom = mix(
        mara_image_texel(i + vec2<i32>(0, 1), place),
        mara_image_texel(i + vec2<i32>(1, 1), place),
        t.x,
    );
    return straight(mix(top, bottom, t.y));
}
