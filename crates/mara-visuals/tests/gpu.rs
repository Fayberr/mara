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
        // One pixel where the inner curve crosses the joint of two side
        // colors: the CPU divides the painted ring between them, the shader
        // the whole pixel.
        "borders-per-side" => (22, 0.012),
        // The same on one or two pixels each, where an inner curve crosses a joint
        // or lies in a corner between two unequal widths.
        "borders-carved" => (3, 0.005),
        "borders-carved-125" => (6, 0.002),
        "borders-fill-125" => (3, 0.004),
        // Only the edge pixels: the shader has the exact area of a circular corner and
        // follows an elliptical one by its tangent and curvature. The lens is the same.
        "boxes-oval-glass" => (5, 0.31),
        // Thousands of translucent dots over each other add up the one level
        // each blend may round differently.
        "animation-particles" => (3, 0.021),
        // Six corner pixels of a focus ring: the shader multiplies the ring's
        // coverage by the box's, the CPU subtracts the areas.
        "controls-tabs" | "controls-rtl-inputs" => (10, 0.012),
        "controls-rtl-inputs-dark" => (6, 0.0051),
        // Four pixels each, at the corners of menus that lie over each other.
        "controls-rtl-navigation" => (8, 0.0018),
        "controls-rtl-navigation-dark" => (6, 0.0012),
        // Four and two pixels at the corners between two unequal borders.
        "rtl-sides" => (3, 0.011),
        "rtl-sides-125" => (3, 0.0034),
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

#[test]
fn software_gpu_partial_repaints_match_full_for_transform_and_effect_changes() -> Result<()> {
    use mara_gpu::Canvas;
    use mara_scene::{Damage, DamageTracker, host::WindowContent};
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    let mut gpu = Gpu::headless(Adapter::Software)?;
    for scale in [1.0, 1.25] {
        let mut app =
            TestApp::builder()
                .size(240.0, 160.0)
                .scale(scale)
                .verify_damage(true)
                .build(|cx| {
                    let on = cx.signal(false);
                    let sepia = move || Filter::Sepia(if on.get() { 1.0 } else { 0.0 });
                    stack()
                        .bg(Color::hex(0x5084bc))
                        .child(
                            stack()
                                .absolute()
                                .left(24.0)
                                .top(24.0)
                                .size(76.0)
                                .isolate_rx(on)
                                .child(
                                    row()
                                        .size(60.0)
                                        .bg(Color::hex(0x62a365))
                                        .skew_rx(
                                            move || {
                                                if on.get() { (20.0, 14.0) } else { (0.0, 0.0) }
                                            },
                                        )
                                        .filter_rx(sepia)
                                        .blend(BlendMode::Multiply),
                                )
                                .child(
                                    row()
                                        .absolute()
                                        .left(20.0)
                                        .top(16.0)
                                        .size(48.0)
                                        .bg(Color::hex(0xbe123c))
                                        .perspective(220.0)
                                        .perspective_origin(0.3, 0.2)
                                        .backface_hidden(true)
                                        .rotate_y_rx(move || if on.get() { 145.0 } else { 35.0 }),
                                ),
                        )
                        .child(
                            row()
                                .absolute()
                                .left(80.0)
                                .top(32.0)
                                .size(48.0)
                                .backdrop_filter_rx(sepia),
                        )
                        // Fills its box, though nothing is drawn in it.
                        .child(row().absolute().left(136.0).top(32.0).size(48.0).filter_rx(
                            move || {
                                let mut rows = RgbaMatrix::IDENTITY.rows();
                                rows[0][4] = 0.8;
                                rows[3][4] = if on.get() { 0.6 } else { 0.2 };
                                Filter::Matrix(RgbaMatrix::new(rows))
                            },
                        ))
                        .on_click(move || on.update(|v| *v = !*v))
                });
        let mut tracker = DamageTracker::new();
        let mut partial = Canvas::default();
        let mut full = Canvas::default();
        for change in 0..3 {
            if change != 0 {
                app.click_at(210.0, 120.0);
            }
            app.render();
            let now = app.now();
            let frame = app.ui_mut().frame(now);
            let damage = tracker.update(frame.scene);
            if change != 0 {
                assert!(matches!(damage, Damage::Rects(_)), "{damage:?}");
            }
            gpu.render(&mut partial, frame.scene, damage, frame.glyphs)?;
            gpu.render(&mut full, frame.scene, Damage::Full, frame.glyphs)?;
            let incremental = gpu.read(&partial)?;
            let complete = gpu.read(&full)?;
            assert!(
                incremental == complete,
                "partial frame differs at {scale}x after change {change}"
            );
        }
        gpu.release(partial);
        gpu.release(full);
    }
    Ok(())
}
