#![cfg(feature = "gpu")]

use std::{fs, path::PathBuf};

use mara_gpu::{Adapter, Gpu};
use mara_visuals::{
    Case, cases,
    image::{Difference, Result, difference_image},
    runner::capture_gpu,
};

// The same max-channel and >2 share gates as mara-gpu/tests/scenes.rs, plus
// one allowance per case where the two renderers differ for a measured reason.
fn tolerance(case: &Case) -> (u8, f32) {
    match case.id {
        "rounded-border" => (4, 0.02),
        "box-shadow" => (3, 0.001),
        "group-opacity" => (4, 0.01),
        // The CPU blurs a shadow mask with three boxes, the shader integrates
        // the gaussian. Against an exact gaussian both stay within 3.6 levels
        // (Chromium within 5.5), on opposite sides of it in places.
        "shadows-glow" => (5, 1.75),
        "shadows-inset" => (5, 1.6),
        "shadows-round-corners" | "shadows-several" => (3, 0.1),
        // Four pixels on the arcs of a box turned by 45 degrees: the shader
        // estimates the arc from its tangent, the CPU clips the exact curve.
        "transforms-shift-scale-rotate" => (3, 0.011),
        // One pixel where the inner curve crosses the joint of two side
        // colors: the CPU divides the painted ring between them, the shader
        // the whole pixel.
        "borders-per-side" => (22, 0.012),
        // Thousands of translucent dots over each other add up the one level
        // each blend may round differently.
        "animation-particles" => (3, 0.021),
        // Six corner pixels of a focus ring: the shader multiplies the ring's
        // coverage by the box's, the CPU subtracts the areas.
        "controls-tabs" => (10, 0.012),
        // 5 and 11 single pixels, most at the corners of turned and slanted
        // boxes. Over all of them the CPU is about twice as close to Chromium.
        "vector-nested" => (24, 0.009),
        "vector-nested-in-turned" => (20, 0.019),
        // The same at turned round corners: 5 and 6 single pixels.
        "animation-added" => (4, 0.009),
        "animation-path" => (34, 0.011),
        _ => (2, 0.0),
    }
}

/// Pixels on which both answers are right. `gradients-conic` has a hard stop
/// along the 135 degree diagonal from (170, 45), which runs exactly through
/// pixel centers: there the last bit of each `atan2` picks the color.
fn is_tie(case: &Case, x: u32, y: u32) -> bool {
    case.id == "gradients-conic" && case.scale == 1.0 && x >= 170 && x - 170 + 45 == y
}

#[test]
fn software_gpu_matches_cpu() -> Result<()> {
    let mut gpu = Gpu::headless(Adapter::Software)?;
    println!("adapter: {}", gpu.description());
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("visuals-gpu-failures");
    let mut failed = Vec::new();
    for case in cases::all()? {
        let (cpu, mut gpu) = match capture_gpu(case, &mut gpu) {
            Ok(pictures) => pictures,
            Err(error) => {
                failed.push(format!("{}: {error}", case.id));
                continue;
            }
        };
        for (i, (mine, theirs)) in gpu.pixels.iter_mut().zip(&cpu.pixels).enumerate() {
            let i = i as u32;
            if is_tie(case, i % cpu.size.0, i / cpu.size.0) {
                *mine = *theirs;
            }
        }
        let diff = Difference::compare(&cpu, &gpu)?;
        let over_two = diff.over_two as f32 / cpu.pixels.len() as f32 * 100.0;
        println!("{:22} max {:3}, >2 {:8.4}%", case.id, diff.max, over_two);
        let (max, percent) = tolerance(case);
        if diff.max > max || over_two > percent {
            failed.push(format!(
                "{}: max {}, >2 {:.4}% (limits {max}, {percent}%)",
                case.id, diff.max, over_two
            ));
            fs::create_dir_all(&out)?;
            cpu.save(&out.join(format!("{}-mara-cpu.png", case.id)))?;
            gpu.save(&out.join(format!("{}-mara-gpu.png", case.id)))?;
            difference_image(&cpu, &gpu).save(&out.join(format!("{}-difference.png", case.id)))?;
        }
    }
    assert!(
        failed.is_empty(),
        "{}\nAvailable pictures are in {}",
        failed.join("\n"),
        out.display()
    );
    Ok(())
}
