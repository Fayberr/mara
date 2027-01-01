fn paint(at: Place) -> vec4<f32> {
    let light = dot(picture(at.pos).xyz, vec3<f32>(0.3, 0.6, 0.1));
    return blend(vec4<f32>(0.0, 0.0, 0.0, 1.0), params.color, light);
}
