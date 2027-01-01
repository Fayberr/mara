//! Renders the shared scene set on both tiers and compares the pictures. A
//! failure writes the CPU, GPU and difference images and prints where.
//!
//! `MARA_GPU_ADAPTER=hardware` tests the real GPU; `MARA_SCENES_ALL=1` writes
//! every picture, to the directory in `MARA_SCENES_OUT` if set.

mod common;

use std::error::Error;

use common::*;
use mara_gpu::Gpu;
use mara_scene::{BorderOp, Op, RectOp, Scene, Shape};
use mara_types::{Color, Insets, Rect};

fn partial_borders() -> impl Iterator<Item = (&'static str, Scene)> {
    let two = Insets::new(0.0, 0.0, 3.0, 7.0);
    let three = Insets::new(4.0, 8.0, 2.0, 0.0);
    [
        ("border-two-sharp", two, 0.0, 1.0),
        ("border-two-sharp-alpha", two, 0.0, 0.5),
        ("border-two-round", two, 9.0, 1.0),
        ("border-two-round-alpha", two, 9.0, 0.5),
        ("border-three-sharp", three, 0.0, 1.0),
        ("border-three-sharp-alpha", three, 0.0, 0.5),
        ("border-three-round", three, 9.0, 1.0),
        ("border-three-round-alpha", three, 9.0, 0.5),
    ]
    .into_iter()
    .map(|(name, widths, radius, alpha)| {
        let mut scene = Scene::new((160, 64), Color::hex(0x243147));
        for (x, filled) in [(8.0, true), (88.0, false)] {
            let shape = Shape::rounded(Rect::new(x, 8.0, 64.0, 48.0), radius);
            let mut border = BorderOp::new(shape, widths, Color::TRANSPARENT);
            let widths = [widths.top, widths.right, widths.bottom, widths.left];
            let colors = [0xe9a645, 0x49c49a, 0xef642f, 0x589ad9].map(Color::hex);
            border.brushes = std::array::from_fn(|i| {
                if widths[i] > 0.0 {
                    colors[i].with_alpha(alpha).into()
                } else {
                    Color::TRANSPARENT.into()
                }
            });
            if filled {
                scene.push(Op::Rect(RectOp::new(shape, Color::hex(0xcfdbe6))));
            }
            scene.push(Op::Border(border));
        }
        (name, scene)
    })
}

/// The largest channel difference a pixel may show, per scene. Above 2 only
/// for the reason given, and then only on a few edge pixels.
fn tolerance(name: &str) -> (u8, f32) {
    match name {
        // Four pixels where an inner corner crosses the joint of two side colors: the
        // CPU divides the painted ring between them, the shader the whole pixel.
        "borders" => (5, 0.0013),
        // Rounded partial borders also differ where the inner and outer arcs
        // meet at an absent side. Allow the measured corner pixels in these scenes.
        "border-two-round" => (11, 0.06),
        "border-two-round-alpha" => (6, 0.04),
        "border-three-round" => (46, 0.15),
        "border-three-round-alpha" => (22, 0.13),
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
    for (name, scene) in scenes().into_iter().chain(partial_borders()) {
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
