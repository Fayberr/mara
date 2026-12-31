//! Turned and slanted boxes have the processor renderer's edges and corners.

mod common;

use std::error::Error;

use common::*;
use mara_gpu::Gpu;
use mara_scene::*;
use mara_types::{Affine, Color, Corners, Insets, Point, Rect};

type Outcome = Result<(), Box<dyn Error>>;

struct Rng(u64);

impl Rng {
    /// From 0 to 1.
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1_u64 << 24) as f32
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.unit() * (hi - lo)
    }
}

const CELL: f32 = 60.0;

/// 80 boxes in cells of their own: the same `kind` everywhere, turned,
/// slanted, scaled and mirrored at random.
fn boxes(kind: &str, seed: u64) -> Scene {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut s = Scene::new((600, 480), Color::WHITE);
    for i in 0..80_u32 {
        let center = Point::new(
            (i % 10) as f32 * CELL + CELL * 0.5 + rng.unit(),
            (i / 10) as f32 * CELL + CELL * 0.5 + rng.unit(),
        );
        let (w, h) = match kind {
            "thin" => (rng.between(8.0, 34.0), rng.between(0.2, 2.5)),
            "dots" => (rng.between(0.3, 4.0), rng.between(0.3, 4.0)),
            _ => (rng.between(6.0, 32.0), rng.between(6.0, 32.0)),
        };
        let rect = Rect::new(-0.5 * w, -0.5 * h, w, h);
        let mut radius = || rng.between(-4.0, 0.6 * w.min(h)).max(0.0);
        let corners = match kind {
            "plain" | "thin" => 0.0.into(),
            "dots" => (0.5 * w.min(h)).into(),
            _ => Corners::new(radius(), radius(), radius(), radius()),
        };
        let smoothing = if kind == "squircle" { rng.unit() } else { 0.0 };
        let shape = Shape::new(rect, corners, smoothing);
        let mirror = if rng.unit() < 0.3 { -1.0 } else { 1.0 };
        let transform = Affine::translate(center.x, center.y)
            * Affine::rotate(rng.between(-4.0, 4.0))
            * Affine::new(1.0, 0.0, rng.between(-0.6, 0.6), 1.0, 0.0, 0.0)
            * Affine::scale(mirror * rng.between(0.7, 1.2), rng.between(0.7, 1.2));
        if kind == "border" {
            let widths = Insets::from(rng.between(0.4, 5.0));
            let mut op = BorderOp::new(shape, widths, Color::BLACK);
            op.transform = transform;
            s.push(Op::Border(op));
        } else {
            let mut op = RectOp::new(shape, Color::BLACK);
            op.transform = transform;
            s.push(Op::Rect(op));
        }
    }
    s
}

fn compare_kind(kind: &str) -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    for seed in 0..10 {
        let scene = boxes(kind, seed);
        let expected = cpu_pixels(&scene);
        let actual = gpu_pixels(&mut gpu, &scene)?;
        let d = compare(&expected, &actual);
        println!("{kind} {seed}: {d:?}");
        if d.max > 2 {
            let out = output_directory();
            save(&out.join("turned-cpu.png"), scene.size, &expected)?;
            save(&out.join("turned-gpu.png"), scene.size, &actual)?;
            let at = expected
                .iter()
                .zip(&actual)
                .position(|(&a, &b)| pixel_difference(a, b) > 2)
                .unwrap_or(0);
            panic!(
                "{kind} {seed}: {d:?}, first at ({}, {}), {:08x} for {:08x}",
                at % 600,
                at / 600,
                actual[at],
                expected[at]
            );
        }
    }
    Ok(())
}

#[test]
fn plain_boxes() -> Outcome {
    compare_kind("plain")
}

#[test]
fn lines_thinner_than_pixels() -> Outcome {
    compare_kind("thin")
}

#[test]
fn dots_smaller_than_pixels() -> Outcome {
    compare_kind("dots")
}

#[test]
fn round_corners_of_different_sizes() -> Outcome {
    compare_kind("round")
}

#[test]
fn squircles() -> Outcome {
    compare_kind("squircle")
}

#[test]
fn borders() -> Outcome {
    compare_kind("border")
}

/// Large shapes lose digits first.
#[test]
fn boxes_far_larger_than_the_window() -> Outcome {
    let mut gpu = Gpu::headless(adapter())?;
    for (size, radius) in [(900.0, 300.0), (3000.0, 1500.0), (9000.0, 0.0)] {
        let mut scene = Scene::new((400, 300), Color::WHITE);
        let shape = Shape::rounded(Rect::new(-size, -size, size, size), radius);
        let mut op = RectOp::new(shape, Color::BLACK);
        // The curve, or without one the corner, passes the window.
        let back = radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
        op.transform =
            Affine::translate(200.0, 150.0) * Affine::rotate(0.37) * Affine::translate(back, back);
        scene.push(Op::Rect(op));
        let d = compare(&cpu_pixels(&scene), &gpu_pixels(&mut gpu, &scene)?);
        println!("{size}: {d:?}");
        assert!(d.max <= 2, "{size}: {d:?}");
    }
    Ok(())
}
