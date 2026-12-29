//! Renders the shared scene set on both tiers and compares the pictures. A
//! failure writes the CPU, GPU and difference images and prints where.
//!
//! `MARA_GPU_ADAPTER=hardware` tests the real GPU; `MARA_SCENES_ALL=1` writes
//! every picture, to the directory in `MARA_SCENES_OUT` if set.

mod common;

use std::error::Error;

use common::*;
use mara_gpu::Gpu;

/// The largest channel difference a pixel may show, per scene. Above 2 only
/// for the reason given, and then only on a few edge pixels.
fn tolerance(name: &str) -> (u8, f32) {
    match name {
        // The CPU tier integrates the exact area under every corner outline.
        // The shader does so for circle corners on unrotated boxes and uses
        // the tangent elsewhere: on rotated shapes, on squircles and on the
        // elliptical inner corners of borders with unequal sides.
        "transforms" | "borders" => (4, 0.02),
        "shadows" => (3, 0.001),
        // The same edges under color dodge and burn, which magnify a level of
        // difference below into several.
        "blend-modes" | "groups" => (4, 0.01),
        // Contrast, hue rotation and saturation magnify the level by which the
        // two tiers round a scaled picture: the CPU filters it in integers.
        "layer-filters" => (3, 0.001),
        _ => (2, 0.0),
    }
}

#[test]
fn both_tiers_draw_the_same_pictures() -> Result<(), Box<dyn Error>> {
    let mut gpu = Gpu::headless(adapter())?;
    let out = output_directory();
    let all = std::env::var_os("MARA_SCENES_ALL").is_some();
    println!("adapter: {}", gpu.description());
    let mut failed = Vec::new();
    for (name, scene) in scenes() {
        let expected = cpu_pixels(&scene);
        let actual = gpu_pixels(&mut gpu, &scene)?;
        let errors = gpu.take_shader_errors();
        assert!(errors.is_empty(), "{name}: {}", errors[0].message);
        let d = compare(&expected, &actual);
        let pixels = expected.len() as f32;
        let visible = d.visible as f32 / pixels * 100.0;
        let stats = gpu.stats();
        println!(
            "{name:14} max {:3}  >2: {visible:6.3}%  >8: {:6}  draws {:4}  passes {:3}",
            d.max, d.large, stats.draw_calls, stats.passes
        );
        let (max, visible_percent) = tolerance(name);
        let fails = d.max > max || visible > visible_percent;
        if fails || all {
            save(&out.join(format!("{name}-cpu.png")), scene.size, &expected)?;
            save(&out.join(format!("{name}-gpu.png")), scene.size, &actual)?;
            let diff = difference_image(&expected, &actual);
            save(&out.join(format!("{name}-diff.png")), scene.size, &diff)?;
        }
        if fails {
            failed.push(name);
        }
    }
    assert!(
        failed.is_empty(),
        "scenes differ: {failed:?}, pictures in {}",
        out.display()
    );
    Ok(())
}
