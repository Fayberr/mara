#![cfg(feature = "gpu")]

use std::{fs, path::PathBuf};

use mara_gpu::{Adapter, Gpu};
use mara_visuals::{
    Case, cases,
    image::{Difference, Result, difference_image},
    runner::capture_gpu,
};

fn adapter() -> Adapter {
    match std::env::var("MARA_GPU_ADAPTER").as_deref() {
        Ok("hardware") => Adapter::Hardware,
        _ => Adapter::Software,
    }
}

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
        "shadows-round-corners" | "shadows-several" | "clipping-round-shadow" => (3, 0.1),
        // One pixel where the inner curve crosses the joint of two side
        // colors: the CPU divides the painted ring between them, the shader
        // the whole pixel.
        "borders-per-side" => (22, 0.012),
        // The same on one or two pixels each, where an inner curve crosses a joint
        // or lies in a corner between two unequal widths.
        "borders-carved" => (3, 0.005),
        "borders-carved-125" => (6, 0.002),
        "borders-fill-125" => (3, 0.004),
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

/// The two hard diagonals of `gradients-conic` run upward and downward to the
/// right from (170, 45). At those pixel centers the last bit of `atan2` picks
/// the color.
fn is_tie(case: &Case, x: u32, y: u32) -> bool {
    case.id == "gradients-conic"
        && case.scale == 1.0
        && (170..205).contains(&x)
        && (y == 45 + (x - 170) || y + (x - 170) == 44)
}

#[test]
fn gpu_matches_cpu() -> Result<()> {
    let only = std::env::var("MARA_VISUALS_ONLY").unwrap_or_default();
    let mut cases = cases::all()?;
    cases.retain(|case| case.id.contains(&only));
    assert!(!cases.is_empty(), "no visual case ids contain {only:?}");

    let mut gpu = Gpu::headless(adapter())?;
    println!("adapter: {}", gpu.description());
    println!("comparing {} visual cases", cases.len());
    let compiled_tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let tmp = if compiled_tmp.is_dir() {
        compiled_tmp
    } else {
        std::env::temp_dir()
    };
    let out = tmp.join("visuals-gpu-failures");
    let mut failed = Vec::new();
    for case in cases {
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
fn gpu_partial_repaints_match_full_for_transform_and_effect_changes() -> Result<()> {
    use mara_gpu::Canvas;
    use mara_scene::{Damage, DamageTracker, host::WindowContent};
    use mara_testing::TestApp;
    use mara_ui::prelude::*;

    let mut gpu = Gpu::headless(adapter())?;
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

/// A changed parameter repaints only what the effect can change, and the same as a full frame.
#[test]
fn gpu_partial_repaints_match_full_for_effects() -> Result<()> {
    use mara_gpu::Canvas;
    use mara_scene::{Damage, DamageTracker, host::WindowContent};
    use mara_testing::TestApp;
    use mara_ui::prelude::*;
    use mara_visuals::cases::effects::{sweep, wave};

    let mut gpu = Gpu::headless(adapter())?;
    for scale in [1.0, 1.25] {
        let mut app =
            TestApp::builder()
                .size(240.0, 160.0)
                .scale(scale)
                .verify_damage(true)
                .build(|cx| {
                    let step = cx.signal(0);
                    let of = move |at: i32| step.get() >= at;
                    let (over, back, small, fill) = (wave(0.0), wave(0.0), wave(0.0), sweep());
                    let strength = move |at| if of(at) { 5.0 } else { 1.0 };
                    let bar = |left: f32| {
                        let bar = row().width(5.0).height(160.0).bg(Color::hex(0x2f6091));
                        bar.absolute().left(left).top(0.0)
                    };
                    stack()
                        .full()
                        .bg(Color::hex(0xedf0e9))
                        .children((0..12).map(|i| bar(i as f32 * 20.0)))
                        .child(
                            stack()
                                .absolute()
                                .left(20.0)
                                .top(20.0)
                                .size(50.0)
                                .bg(Color::hex(0xb74546))
                                .rotate(20.0)
                                .effect_rx(move || over.with("strength", strength(1)))
                                .child(row().width(70.0).height(10.0).bg_rx(move || {
                                    if of(4) { Color::WHITE } else { Color::BLACK }
                                })),
                        )
                        .child(
                            row()
                                .absolute()
                                .left(100.0)
                                .top(20.0)
                                .size(50.0)
                                .backdrop_effect_rx(move || back.with("strength", strength(2))),
                        )
                        .child(
                            row()
                                .absolute()
                                .left(170.0)
                                .top(20.0)
                                .size(50.0)
                                .radius(12.0)
                                .bg_effect_rx(move || {
                                    let color = if of(3) { Color::WHITE } else { Color::BLACK };
                                    fill.with("to_color", color)
                                }),
                        )
                        // Changes under a pane, where the pane reads beyond itself.
                        .child(
                            row()
                                .absolute()
                                .left(60.0)
                                .top(110.0)
                                .size(4.0)
                                .bg_rx(move || if of(5) { Color::WHITE } else { Color::BLACK }),
                        )
                        .child(
                            row()
                                .absolute()
                                .left(66.0)
                                .top(90.0)
                                .size(50.0)
                                .backdrop_effect(small.with("strength", 6.0)),
                        )
                        .on_click(move || step.update(|v| *v += 1))
                });
        let mut tracker = DamageTracker::new();
        let (mut partial, mut full) = (Canvas::default(), Canvas::default());
        let mut before = Vec::new();
        for change in 0..6 {
            if change != 0 {
                app.click_at(220.0, 150.0);
            }
            app.render();
            let now = app.now();
            let frame = app.ui_mut().frame(now);
            let size = frame.scene.size;
            let damage = tracker.update(frame.scene);
            if change != 0 {
                let area: i64 = damage
                    .rects(size)
                    .map(|r| i64::from(r.width) * i64::from(r.height))
                    .sum();
                let all = i64::from(size.0) * i64::from(size.1);
                assert!(area > 0 && area < all / 3, "change {change}: {damage:?}");
            }
            gpu.render(&mut partial, frame.scene, damage, frame.glyphs)?;
            gpu.render(&mut full, frame.scene, Damage::Full, frame.glyphs)?;
            let incremental = gpu.read(&partial)?;
            assert!(
                incremental == gpu.read(&full)?,
                "partial frame differs at {scale}x after change {change}"
            );
            assert!(incremental != before, "change {change} shows nothing");
            before = incremental;
        }
        assert!(gpu.take_shader_errors().is_empty());
        gpu.release(partial);
        gpu.release(full);
    }
    Ok(())
}

/// Draws one element with a WGSL effect over it, and gives what was said about it.
fn mistakes(wgsl: &str, param: &'static str) -> Result<Vec<String>> {
    use mara_gpu::Canvas;
    use mara_scene::{Damage, host::WindowContent};
    use mara_testing::TestApp;
    use mara_ui::{Effect, prelude::*};

    let effect = Effect::new(wgsl.to_owned()).param(param, 1.0);
    let mut gpu = Gpu::headless(adapter())?;
    let mut app = TestApp::builder().size(60.0, 20.0).build(move |_| {
        let red = || row().size(20.0).bg(Color::new(1.0, 0.0, 0.0, 1.0));
        row()
            .child(red().effect(effect.clone()))
            .child(red().backdrop_effect(effect.clone()))
            .child(red().bg_effect(effect.stand_in(Color::WHITE)))
    });
    let now = app.now();
    let mut said = Vec::new();
    for _ in 0..3 {
        let frame = app.ui_mut().frame(now);
        let mut canvas = Canvas::default();
        gpu.render(&mut canvas, frame.scene, Damage::Full, frame.glyphs)?;
        let pixels = gpu.read(&canvas)?;
        // Without the effect, and the stand-in where there is one.
        let row = &pixels[60 * 10..60 * 11];
        assert_eq!([row[10], row[30], row[50]], [0xffff_0000, 0xffff_0000, !0]);
        gpu.release(canvas);
        said.extend(gpu.take_shader_errors().iter().map(ToString::to_string));
    }
    Ok(said)
}

#[test]
fn a_mistake_in_an_effect_is_told_once_with_its_line() -> Result<()> {
    let wrong = "fn paint(at: Place) -> vec4<f32> {\n    return vec4<f32>(nothing);\n}";
    let missing = "fn other(at: Place) -> f32 { return at.time; }";
    let other = "fn paint(at: vec2<f32>) -> vec4<f32> { return vec4<f32>(at.x); }";
    let fine = "fn paint(at: Place) -> vec4<f32> { return vec4<f32>(1.0); }";
    for (wgsl, param, expected) in [
        (wrong, "size", "wgsl:2:"),
        (missing, "size", "needs the function `fn paint(at: Place)"),
        (other, "size", "needs the function `fn paint(at: Place)"),
        (fine, "struct", "one that WGSL or Mara uses"),
    ] {
        let said = mistakes(wgsl, param)?;
        println!("{said:#?}");
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains(expected), "{}", said[0]);
        assert!(said[0].contains("made at") && said[0].contains("gpu.rs:"));
    }
    Ok(())
}
