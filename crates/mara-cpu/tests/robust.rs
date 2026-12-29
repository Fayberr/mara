//! Paths from stickers and icons someone else made: any coordinates, any
//! tangle. Drawing one has to end quickly and stay right where it is seen.

use mara_cpu::coverage::rasterize_paint;
use mara_scene::{FillRule, LineCap, LineJoin, Path, PathPaint, Stroke};
use mara_types::{Affine, IntRect, Point};
use std::time::{Duration, Instant};

fn coverage(path: &Path, paint: &PathPaint) -> Vec<u8> {
    let area = IntRect {
        x: 0,
        y: 0,
        width: 256,
        height: 256,
    };
    rasterize_paint(path, paint, Affine::IDENTITY, area).expect("coverage")
}

/// A closed zigzag between pseudo-random points, the same on every run.
fn tangle(count: u32) -> Path {
    let mut seed = 1_u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((seed >> 16) % 2560) as f32 / 10.0
    };
    let mut path = Path::new();
    path.move_to(Point::new(next(), next()));
    for _ in 1..count {
        path.line_to(Point::new(next(), next()));
    }
    path
}

#[test]
fn a_tangled_outline_is_drawn_quickly() {
    for paint in [
        PathPaint::Fill(FillRule::NonZero),
        PathPaint::Fill(FillRule::EvenOdd),
        PathPaint::Stroke(Stroke::new(3.0)),
    ] {
        let start = Instant::now();
        let alpha = coverage(&tangle(2500), &paint);
        let took = start.elapsed();
        assert!(took < Duration::from_secs(6), "{paint:?}: {took:?}");
        assert!(alpha.iter().any(|a| *a > 0));
    }
}

#[test]
fn coordinates_past_any_display_are_drawn_quickly_and_in_place() {
    for size in [1e5_f32, 1e7, 1e20] {
        let mut path = Path::circle(Point::new(128.0, 128.0 + size), size);
        path.move_to(Point::new(-size, -size));
        for paint in [
            PathPaint::Fill(FillRule::NonZero),
            PathPaint::Stroke(Stroke::new(3.0)),
        ] {
            let start = Instant::now();
            let alpha = coverage(&path, &paint);
            assert!(start.elapsed() < Duration::from_secs(2), "{size}");
            if size < 1e9 {
                // The top of the circle runs through row 128 of the view.
                let at = |y: usize| alpha[y * 256 + 128];
                assert_eq!(at(100), 0, "{size} {paint:?}");
                match paint {
                    PathPaint::Fill(_) => assert_eq!(at(132), 255, "{size}"),
                    PathPaint::Stroke(_) => {
                        assert_eq!((at(127), at(132)), (255, 0), "{size}");
                    }
                }
            }
        }
    }
}

/// An SVG icon may ask for any stroke width; round joins of a huge one are
/// thousands of segments each.
#[test]
fn a_huge_round_stroke_stays_bounded() {
    let mut stroke = Stroke::new(1.0e6);
    stroke.join = LineJoin::Round;
    stroke.cap = LineCap::Round;
    let start = Instant::now();
    let alpha = coverage(&tangle(3000), &PathPaint::Stroke(stroke));
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    assert!(
        alpha.iter().all(|a| *a == 255),
        "the stroke covers the view"
    );
}
