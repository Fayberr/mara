@fragment
fn fs_main(v: Varyings) -> @location(0) vec4<f32> {
    return shade(v).color;
}
