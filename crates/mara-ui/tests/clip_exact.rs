//! Clip outlines follow the exact layout box at fractional scales, while
//! straight edges along an axis stay as sharp as the painted box.

mod common;

use common::{Harness, Pixels};
use mara_types::{Color, Size};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

// An outline that reaches past the painted box by a fraction is cut there, as
// in a browser, so the shapes measured here keep clear of those edges.

/// The box of every view here: 57 by 59 at (11, 11).
const BOX: (f32, f32, f32, f32) = (11.0, 11.0, 57.0, 59.0);

fn view(clip: ClipShape, scale: f32) -> Harness {
    Harness::with(
        move |_| {
            let (x, y, w, h) = BOX;
            stack().size(120.0).bg(Color::WHITE).child(
                row()
                    .absolute()
                    .left(x)
                    .top(y)
                    .width(w)
                    .height(h)
                    .bg(Color::BLACK)
                    .clip(clip),
            )
        },
        UiConfig {
            size: Size::new(120.0, 120.0),
            scale,
            ..UiConfig::default()
        },
    )
}

fn coverage(pixels: &Pixels, x: u32, y: u32) -> f32 {
    f32::from(255 - pixels.at(x, y)[0]) / 255.0
}

/// Where the shape starts and ends along a row, in physical pixels, given a
/// column `inside` it.
fn row_edges(pixels: &Pixels, y: u32, inside: u32) -> (f32, f32) {
    let before: f32 = (0..inside).map(|x| coverage(pixels, x, y)).sum();
    let after: f32 = (inside..pixels.width).map(|x| coverage(pixels, x, y)).sum();
    (inside as f32 - before, inside as f32 + after)
}

fn close(found: f32, exact: f32, what: &str) {
    assert!(
        (found - exact).abs() <= 0.1,
        "{what}: {found} instead of {exact}"
    );
}

const SCALES: [f32; 3] = [1.25, 1.5, 1.75];

#[test]
fn slanted_edges_land_within_a_tenth_of_a_pixel() {
    let diamond = || {
        ClipShape::polygon([
            (pct(50.0), pct(0.0)),
            (pct(100.0), pct(50.0)),
            (pct(50.0), pct(100.0)),
            (pct(0.0), pct(50.0)),
        ])
    };
    for s in SCALES {
        let pixels = view(diamond(), s).render();
        let (x, y, w, h) = (BOX.0 * s, BOX.1 * s, BOX.2 * s, BOX.3 * s);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        for offset in [-0.3, -0.15, 0.15, 0.3] {
            let row = (cy + offset * h) as u32;
            let half = w / 2.0 * (1.0 - (row as f32 + 0.5 - cy).abs() / (h / 2.0));
            let (left, right) = row_edges(&pixels, row, cx as u32);
            close(left, cx - half, "left edge of a diamond");
            close(right, cx + half, "right edge of a diamond");
        }
    }
}

#[test]
fn round_outlines_land_within_a_tenth_of_a_pixel() {
    for s in SCALES {
        for (clip, rx, ry) in [
            (ClipShape::circle(20.0), 20.0, 20.0),
            (ClipShape::ellipse(pct(45.0), pct(40.0)), 25.65, 23.6),
        ] {
            let pixels = view(clip, s).render();
            let cx = (BOX.0 + BOX.2 / 2.0) * s;
            let cy = (BOX.1 + BOX.3 / 2.0) * s;
            let (rx, ry) = (rx * s, ry * s);
            for offset in [-0.5, -0.2, 0.0, 0.2, 0.5] {
                let row = (cy + offset * ry) as u32;
                let dy = (row as f32 + 0.5 - cy) / ry;
                let half = rx * (1.0 - dy * dy).sqrt();
                let (left, right) = row_edges(&pixels, row, cx as u32);
                close(left, cx - half, "left of a round clip");
                close(right, cx + half, "right of a round clip");
            }
        }
    }
}

#[test]
fn straight_edges_of_a_polygon_stay_sharp_on_the_painted_box() {
    // Three edges along the box border and one slant cutting a corner.
    let notch = ClipShape::polygon([
        (pct(0.0), pct(0.0)),
        (pct(75.0), pct(0.0)),
        (pct(100.0), pct(30.0)),
        (pct(100.0), pct(100.0)),
        (pct(0.0), pct(100.0)),
    ]);
    for s in SCALES {
        let pixels = view(notch.clone(), s).render();
        let (x, y, w, h) = (BOX.0 * s, BOX.1 * s, BOX.2 * s, BOX.3 * s);
        let (left, top) = (x.round() as u32, y.round() as u32);
        let (right, bottom) = ((x + w).round() as u32, (y + h).round() as u32);
        let middle = (y + h * 0.6) as u32;
        assert_eq!(pixels.at(left - 1, middle), [255; 3], "scale {s}");
        assert_eq!(pixels.at(left, middle), [0; 3], "scale {s}");
        assert_eq!(pixels.at(right - 1, middle), [0; 3], "scale {s}");
        assert_eq!(pixels.at(right, middle), [255; 3], "scale {s}");
        let column = (x + w * 0.4) as u32;
        assert_eq!(pixels.at(column, top - 1), [255; 3], "scale {s}");
        assert_eq!(pixels.at(column, top), [0; 3], "scale {s}");
        assert_eq!(pixels.at(column, bottom - 1), [0; 3], "scale {s}");
        assert_eq!(pixels.at(column, bottom), [255; 3], "scale {s}");
    }
}

#[test]
fn clicks_follow_the_exact_outline() {
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let mut ui = Harness::with(
        move |_| {
            stack().size(120.0).child(
                row()
                    .absolute()
                    .left(10.0)
                    .top(10.0)
                    .width(57.0)
                    .height(60.0)
                    .bg(Color::BLACK)
                    .clip(ClipShape::polygon([
                        (pct(20.0), pct(0.0)),
                        (pct(100.0), pct(0.0)),
                        (pct(100.0), pct(100.0)),
                        (pct(40.0), pct(100.0)),
                    ]))
                    .on_click(move || count.set(count.get() + 1)),
            )
        },
        UiConfig {
            size: Size::new(120.0, 120.0),
            scale: 1.25,
            ..UiConfig::default()
        },
    );
    // Halfway down the slant is at 27.1; on the painted box, which starts at
    // 10.4, it would be at 27.44.
    ui.click_at(27.25, 40.0);
    assert_eq!(clicks.get(), 1);
    ui.click_at(26.95, 40.0);
    assert_eq!(clicks.get(), 1);
}
