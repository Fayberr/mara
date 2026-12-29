struct Outputs {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) mask: vec4<f32>,
}

@fragment
fn fs_main(v: Varyings) -> Outputs {
    let p = shade(v);
    return Outputs(p.color, p.mask);
}
