//! Placing a clip in a box that does not start and end on whole pixels.
//!
//! An element is painted on its box snapped to pixels, but a slanted or round
//! outline belongs to the box layout computed. Only straight edges that run
//! along an axis stay on the snapped box, as sharp as the background beside
//! them: that also keeps an edge at 0% or 100% from leaving a half covered
//! line along the border of the box.

use mara_scene::{Path, PathVerb};
use mara_types::Point;

const EPSILON: f32 = 1e-3;

#[derive(Clone, Copy)]
struct Segment {
    /// Where it starts, in the exact and in the snapped box.
    from: (Point, Point),
    verb: PathVerb,
}

impl Segment {
    fn end(&self) -> Point {
        match self.verb {
            PathVerb::LineTo(p) | PathVerb::QuadTo(_, p) | PathVerb::CubicTo(_, _, p) => p,
            PathVerb::MoveTo(p) => p,
            PathVerb::Close => self.from.0,
        }
    }
}

#[derive(Default)]
struct Outline {
    segments: Vec<Segment>,
    start: (Point, Point),
    pen: (Point, Point),
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= EPSILON
}

fn same(a: Point, b: Point) -> bool {
    near(a.x, b.x) && near(a.y, b.y)
}

/// The path of the exact box, with its axis-parallel straight edges moved to
/// where `snapped`, the same shape built for the snapped box, has them. `None`
/// when the two are not built alike. Both are in the same coordinates.
pub(super) fn keep_straight_edges(exact: &Path, snapped: &Path) -> Option<Path> {
    if exact.verbs().len() != snapped.verbs().len() {
        return None;
    }
    let mut out = Path::new();
    let mut outline = Outline::default();
    for (&verb, &other) in exact.verbs().iter().zip(snapped.verbs()) {
        let to = match (verb, other) {
            (PathVerb::MoveTo(a), PathVerb::MoveTo(b)) => {
                outline.finish(&mut out);
                outline.start = (a, b);
                outline.pen = (a, b);
                continue;
            }
            (PathVerb::LineTo(a), PathVerb::LineTo(b))
            | (PathVerb::QuadTo(_, a), PathVerb::QuadTo(_, b))
            | (PathVerb::CubicTo(_, _, a), PathVerb::CubicTo(_, _, b)) => (a, b),
            (PathVerb::Close, PathVerb::Close) => {
                outline.finish(&mut out);
                continue;
            }
            _ => return None,
        };
        let from = outline.pen;
        outline.pen = to;
        let empty = matches!(verb, PathVerb::LineTo(_)) && same(from.0, to.0) && same(from.1, to.1);
        if !empty {
            outline.segments.push(Segment { from, verb });
        }
    }
    outline.finish(&mut out);
    Some(out)
}

impl Outline {
    /// Writes the current subpath and leaves the pen at its start, as `Close`
    /// does.
    fn finish(&mut self, out: &mut Path) {
        let (start, end) = (self.start, self.pen);
        self.pen = start;
        if self.segments.is_empty() {
            return;
        }
        // A fill closes every subpath, so the way back is an edge like any other.
        if !(same(start.0, end.0) && same(start.1, end.1)) {
            self.segments.push(Segment {
                from: end,
                verb: PathVerb::LineTo(start.0),
            });
        }
        let segments = &self.segments;
        let count = segments.len();
        // Whether a segment is a straight edge along the y axis, and the x axis.
        let straight = |i: usize| {
            let segment = segments[i];
            if !matches!(segment.verb, PathVerb::LineTo(_)) {
                return (false, false);
            }
            let next = segments[(i + 1) % count].from;
            (
                near(segment.from.0.x, next.0.x) && near(segment.from.1.x, next.1.x),
                near(segment.from.0.y, next.0.y) && near(segment.from.1.y, next.1.y),
            )
        };
        // Where a straight edge meets the vertex at the start of segment `i`.
        let moved = |i: usize| {
            let (exact, snapped) = segments[i].from;
            let (in_x, in_y) = straight((i + count - 1) % count);
            let (out_x, out_y) = straight(i);
            Point::new(
                if in_x || out_x { snapped.x } else { exact.x },
                if in_y || out_y { snapped.y } else { exact.y },
            )
        };
        let mut pen = None;
        for (i, segment) in segments.iter().enumerate() {
            let next = (i + 1) % count;
            let (x, y) = straight(i);
            let (from, to) = if x || y {
                (moved(i), moved(next))
            } else {
                (segment.from.0, segment.end())
            };
            match pen {
                None => {
                    out.move_to(from);
                }
                // A step of under a pixel joins a slant to a straight edge, so
                // that each keeps its own place.
                Some(at) if !same(at, from) => {
                    out.line_to(from);
                }
                Some(_) => {}
            }
            match segment.verb {
                PathVerb::LineTo(_) => out.line_to(to),
                PathVerb::QuadTo(c, _) => out.quad_to(c, to),
                PathVerb::CubicTo(a, b, _) => out.cubic_to(a, b, to),
                PathVerb::MoveTo(_) | PathVerb::Close => &mut *out,
            };
            pen = Some(to);
        }
        out.close();
        self.segments.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::clip::{ClipShape, ResolvedClip};
    use crate::units::{pct, px};
    use mara_types::{Rect, Size};

    fn outline(clip: ResolvedClip) -> Path {
        match clip {
            ResolvedClip::Path(path, _) => path,
            ResolvedClip::Shape(shape) => shape.to_path(),
        }
    }

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_polygon_that_is_a_rectangle_at_one_size_only_keeps_its_slant() {
        // A rectangle when the box is 40 wide, which the painted one is.
        let clip = ClipShape::polygon([
            (px(0.0), pct(0.0)),
            (px(40.0), pct(0.0)),
            (pct(100.0), pct(100.0)),
            (pct(0.0), pct(100.0)),
        ]);
        let layout = Rect::new(0.25, 0.0, 39.5, 20.0);
        let path = outline(
            clip.resolve_placed(Size::new(40.0, 20.0), layout)
                .expect("a clip"),
        );
        let bounds = path.bounds().expect("bounds");
        assert_eq!((bounds.x, bounds.right()), (0.0, 40.25));
        // The bottom right corner is where the exact box ends.
        assert!(path.verbs().contains(&PathVerb::LineTo(p(39.75, 20.0))));
    }

    #[test]
    fn a_subpath_continuing_after_close_starts_where_close_left_the_pen() {
        let build = |x: f32| {
            let mut path = Path::new();
            path.move_to(p(x, 0.0))
                .line_to(p(x + 10.0, 0.0))
                .line_to(p(x + 10.0, 10.0))
                .close();
            path.line_to(p(x + 5.0, 10.0)).line_to(p(x + 10.0, 10.0));
            path
        };
        let out = keep_straight_edges(&build(0.25), &build(0.0)).expect("alike");
        let verbs = out.verbs();
        let moves: Vec<Point> = verbs
            .iter()
            .filter_map(|v| match v {
                PathVerb::MoveTo(to) => Some(*to),
                _ => None,
            })
            .collect();
        // Both subpaths begin at the first point, each placed by its own edges:
        // the first leaves it along the top, the second only along slants and
        // the bottom.
        assert_eq!(moves, [p(0.25, 0.0), p(0.25, 0.0)]);
        assert_eq!(verbs.iter().filter(|v| **v == PathVerb::Close).count(), 2);
    }
}
