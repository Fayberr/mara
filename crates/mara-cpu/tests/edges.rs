//! Edge quality: every primitive's antialiasing against a supersampled reference.
//!
//! Shapes are drawn white on transparent, so a pixel's alpha is its coverage.
//! The limits are the ones in `docs/ARCHITECTURE.md`, "Edge quality": mean
//! error over edge pixels under 0.5%, worst pixel under 3%. A renderer that
//! only has a few sample rows, or approximates a corner by a straight line,
//! fails them. `mara-gpu` is bound by the same test.
//!
//! `EDGES_REPORT=1 scripts/cargo test -p mara-cpu --test edges -- --nocapture`
//! prints the numbers per group.

#[path = "edges/cases.rs"]
mod cases;
#[path = "edges/effects.rs"]
mod effects;
#[path = "edges/fringes.rs"]
mod fringes;
#[path = "edges/reference.rs"]
mod reference;

use mara_cpu::{CpuRenderer, Damage, Target};
use mara_scene::{GlyphBitmap, GlyphKey, GlyphSource, Scene};
use std::collections::BTreeMap;

pub const MEAN_LIMIT: f64 = 0.005;
pub const WORST_LIMIT: f64 = 0.03;

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

pub fn render(scene: &Scene) -> Vec<u32> {
    let (w, h) = scene.size;
    let mut buffer = vec![0; w as usize * h as usize];
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        &mut NoGlyphs,
        &mut Target::new(&mut buffer, w, h),
    );
    buffer
}

#[derive(Debug, Default)]
struct Stats {
    sum: f64,
    pixels: usize,
    worst: f64,
    worst_case: String,
    cases: usize,
}

#[derive(Debug, Default)]
pub struct Report {
    groups: BTreeMap<&'static str, Stats>,
}

impl Report {
    /// Compares a channel of `scene` (`shift` 24 is alpha) with `expected`.
    pub fn check(
        &mut self,
        group: &'static str,
        name: impl FnOnce() -> String,
        scene: &Scene,
        shift: u32,
        expected: &[f64],
    ) {
        let pixels = render(scene);
        assert_eq!(pixels.len(), expected.len());
        let stats = self.groups.entry(group).or_default();
        stats.cases += 1;
        let mut worst = (0.0, 0);
        for (i, (&pixel, &want)) in pixels.iter().zip(expected).enumerate() {
            let got = f64::from((pixel >> shift) & 255) / 255.0;
            let error = (got - want).abs();
            let edge = (want > 0.002 && want < 0.998) || error > 0.002;
            if edge {
                stats.sum += error;
                stats.pixels += 1;
            }
            if error > worst.0 {
                worst = (error, i);
            }
        }
        if worst.0 > stats.worst {
            let width = scene.size.0 as usize;
            let (x, y) = (worst.1 % width, worst.1 / width);
            let got = (pixels[worst.1] >> shift) & 255;
            stats.worst = worst.0;
            stats.worst_case = format!(
                "{} at ({x},{y}) got {:.3} want {:.3}",
                name(),
                f64::from(got) / 255.0,
                expected[worst.1]
            );
        }
    }
}

fn run(groups: fn(&mut Report)) {
    let mut report = Report::default();
    groups(&mut report);
    let verbose = std::env::var_os("EDGES_REPORT").is_some();
    let mut failures = Vec::new();
    for (group, stats) in &report.groups {
        let mean = stats.sum / stats.pixels.max(1) as f64;
        let line = format!(
            "{group:22} cases {:5}  edge px {:7}  mean {:6.3}%  worst {:6.2}%  ({})",
            stats.cases,
            stats.pixels,
            mean * 100.0,
            stats.worst * 100.0,
            stats.worst_case
        );
        if verbose {
            eprintln!("{line}");
        }
        if mean >= MEAN_LIMIT || stats.worst >= WORST_LIMIT {
            failures.push(line);
        }
    }
    assert!(
        failures.is_empty(),
        "edge limits exceeded:\n{}",
        failures.join("\n")
    );
}

#[test]
fn filled_paths() {
    run(cases::fills);
}

#[test]
fn stroked_paths() {
    run(cases::strokes);
}

#[test]
fn rects_and_borders() {
    run(cases::shapes);
}

#[test]
fn images_clips_and_layers() {
    run(cases::composed);
}

#[test]
fn thin_stroke_keeps_area_and_position_during_motion() {
    use mara_scene::{Op, Path, PathOp, PathPaint, Stroke};
    use mara_types::{Affine, Color, Point};

    let mut line = Path::new();
    line.move_to(Point::new(2.0, 3.0))
        .line_to(Point::new(30.0, 3.0));
    for step in 0..=32 {
        let shift = step as f32 / 32.0;
        let mut scene = Scene::new((32, 8), Color::TRANSPARENT);
        let mut op = PathOp::new(
            line.clone(),
            PathPaint::Stroke(Stroke::new(0.25)),
            Color::WHITE,
        );
        op.transform = Affine::translate(0.0, shift);
        scene.push(Op::Path(op));
        let pixels = render(&scene);
        let total: u32 = pixels.iter().map(|p| p >> 24).sum();
        assert!(
            (f64::from(total) / 255.0 - 7.0).abs() <= 0.12,
            "shift {shift}: {total}"
        );
        for x in 2..30 {
            let column: Vec<_> = (0..8).map(|y| (pixels[y * 32 + x] >> 24) as f64).collect();
            let load: f64 = column.iter().sum();
            assert!(load > 0.0);
            let center = column
                .iter()
                .enumerate()
                .map(|(y, a)| (y as f64 + 0.5) * a)
                .sum::<f64>()
                / load;
            // Box filtering places energy at the centers of the covered rows.
            let expected = 3.0 + f64::from(shift).clamp(0.125, 0.875);
            assert!(
                (center - expected).abs() <= 0.375,
                "shift {shift}: {center}"
            );
        }
    }
}

#[test]
fn opaque_rim_hides_background_color() {
    run(fringes::fringes);
}

#[test]
fn border_colors_meet_without_a_gap() {
    run(fringes::border_colors);
}

#[test]
fn shared_edges_in_effects() {
    run(effects::effects);
}
