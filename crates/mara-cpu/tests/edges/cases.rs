//! The sweep of angles, radii, sizes and subpixel offsets.

use crate::Report;
use crate::reference::{self as r, Cap, Contour, Join};
use mara_scene::{
    Backdrop, BorderOp, BorderStyle, Clip, FillRule, Filter, Image, ImageId, ImageOp, Layer,
    LineCap, LineJoin, Op, Path, PathOp, PathPaint, RectOp, Scene, Shape, Stroke,
};
use mara_types::{Affine, Color, Corners, Insets, Point, Rect};
use std::sync::Arc;

const N: usize = 48;
const ANGLES: [f32; 18] = [
    0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 17.0, 30.0, 45.0, 63.0, 85.0, 86.0, 87.0, 88.0, 89.0, 89.5,
    90.0,
];
const OFFSETS: [f32; 4] = [0.0, 0.13, 0.5, 0.79];

fn scene() -> Scene {
    Scene::new((N as u32, N as u32), Color::TRANSPARENT)
}

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn polygon(points: &[Point]) -> Path {
    let mut path = Path::new();
    path.move_to(points[0]);
    for &q in &points[1..] {
        path.line_to(q);
    }
    path.close();
    path
}

/// A point `along` and `across` a line through the middle of the canvas.
fn turned(angle: f32, along: f32, across: f32, offset: f32) -> Point {
    let (sin, cos) = angle.to_radians().sin_cos();
    let c = 24.0 + offset;
    p(
        c + cos * along - sin * across,
        c + sin * along + cos * across,
    )
}

fn check_fill(report: &mut Report, group: &'static str, name: String, path: Path, m: Affine) {
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let mut contours = r::filled(&path);
        r::map(&mut contours, m);
        let want = r::cover(N, N, &contours, rule == FillRule::EvenOdd);
        let mut s = scene();
        let mut op = PathOp::new(path.clone(), PathPaint::Fill(rule), Color::WHITE);
        op.transform = m;
        s.push(Op::Path(op));
        report.check(group, || format!("{name} {rule:?}"), &s, 24, &want);
    }
}

pub fn fills(report: &mut Report) {
    for angle in ANGLES {
        for thick in [1.0, 3.0, 12.0] {
            for offset in OFFSETS {
                let bar = polygon(&[
                    turned(angle, -19.0, -thick / 2.0, offset),
                    turned(angle, 19.0, -thick / 2.0, offset),
                    turned(angle, 19.0, thick / 2.0, offset),
                    turned(angle, -19.0, thick / 2.0, offset),
                ]);
                let name = format!("bar angle {angle} thick {thick} at {offset}");
                check_fill(report, "path bars", name, bar, Affine::IDENTITY);
            }
        }
        // A thin sliver: two nearly parallel edges meeting in a point.
        let sliver = polygon(&[
            turned(angle, -20.0, -1.0, 0.3),
            turned(angle, 20.0, 0.0, 0.3),
            turned(angle, -20.0, 1.0, 0.3),
        ]);
        let name = format!("sliver {angle}");
        check_fill(report, "path slivers", name, sliver, Affine::IDENTITY);
    }
    for radius in [0.7, 1.5, 3.0, 6.0, 11.0, 22.0] {
        for offset in OFFSETS {
            let circle = Path::circle(p(23.0 + offset, 23.5 + offset), radius);
            let name = format!("circle r {radius} at {offset}");
            check_fill(report, "path circles", name, circle, Affine::IDENTITY);
        }
    }
    // Curves must stay round when a transform blows them up.
    for scale in [4.0, 16.0, 64.0] {
        let circle = Path::circle(p(0.0, 0.0), 20.0 / scale);
        let m = Affine::new(scale, 0.0, 0.0, scale, 24.2, 24.4);
        let name = format!("circle scaled {scale}");
        check_fill(report, "path circles scaled", name, circle, m);
    }
    let big = Path::circle(p(0.0, 0.0), 900.0);
    let m = Affine::new(1.0, 0.0, 0.0, 1.0, 24.0, 920.0);
    check_fill(report, "path circles scaled", "huge arc".into(), big, m);

    let mut blob = Path::new();
    blob.move_to(p(4.0, 30.0))
        .cubic_to(p(10.0, -12.0), p(30.0, 60.0), p(44.0, 12.0))
        .quad_to(p(52.0, 50.0), p(20.0, 44.0))
        .close();
    check_fill(report, "path curves", "blob".into(), blob, Affine::IDENTITY);
    let mut cusp = Path::new();
    cusp.move_to(p(4.0, 40.0))
        .cubic_to(p(60.0, 0.0), p(-12.0, 0.0), p(44.0, 40.0))
        .close();
    check_fill(report, "path curves", "cusp".into(), cusp, Affine::IDENTITY);

    // Self overlap: the two fill rules differ, and pixels on a crossing hold
    // windings of 0, 1 and 2 at once.
    for turn in [0.0, 3.0, 11.0, 37.0] {
        let star: Vec<Point> = (0..5)
            .map(|i| turned(turn + i as f32 * 144.0, 21.0, 0.0, 0.37))
            .collect();
        let name = format!("star turned {turn}");
        check_fill(
            report,
            "path overlaps",
            name,
            polygon(&star),
            Affine::IDENTITY,
        );
    }
    // The same edge twice, and two copies a fraction of a pixel apart. Adding
    // up signed areas would double the coverage along these edges.
    for angle in [0.5, 2.0, 30.0, 45.0, 89.0] {
        for gap in [0.0, 0.3, 0.6] {
            let mut twice = Path::new();
            for shift in [0.0, gap] {
                twice
                    .move_to(turned(angle, -18.0, -5.0 + shift, 0.2))
                    .line_to(turned(angle, 18.0, -5.0 + shift, 0.2))
                    .line_to(turned(angle, 18.0, 5.0 + shift, 0.2))
                    .line_to(turned(angle, -18.0, 5.0 + shift, 0.2))
                    .close();
            }
            let name = format!("twice angle {angle} gap {gap}");
            check_fill(report, "path overlaps", name, twice, Affine::IDENTITY);
        }
    }
    // Opposite windings that only partly cancel inside a pixel.
    for angle in [1.0, 20.0, 88.0] {
        let mut hole = Path::new();
        hole.move_to(turned(angle, -18.0, -8.0, 0.1))
            .line_to(turned(angle, 18.0, -8.0, 0.1))
            .line_to(turned(angle, 18.0, 8.0, 0.1))
            .line_to(turned(angle, -18.0, 8.0, 0.1))
            .close()
            .move_to(turned(angle, -18.0, -7.4, 0.1))
            .line_to(turned(angle, -18.0, 7.4, 0.1))
            .line_to(turned(angle, 18.0, 7.4, 0.1))
            .line_to(turned(angle, 18.0, -7.4, 0.1))
            .close();
        let name = format!("thin ring angle {angle}");
        check_fill(report, "path overlaps", name, hole, Affine::IDENTITY);
    }
}

struct StrokeCase {
    path: Path,
    width: f32,
    cap: LineCap,
    join: LineJoin,
    dashes: &'static [f32],
    curved: bool,
}

impl StrokeCase {
    fn new(path: Path, width: f32) -> Self {
        Self {
            path,
            width,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            dashes: &[],
            curved: false,
        }
    }

    fn expected(&self, m: Affine) -> Vec<f64> {
        let cap = match self.cap {
            LineCap::Butt => Cap::Butt,
            LineCap::Round => Cap::Round,
            LineCap::Square => Cap::Square,
        };
        let join = match self.join {
            LineJoin::Miter => Join::Miter(4.0),
            LineJoin::Round => Join::Round,
            LineJoin::Bevel => Join::Bevel,
        };
        let width = f64::from(self.width);
        let mut out: Vec<Contour> = Vec::new();
        for (points, closed) in r::flatten(&self.path) {
            if self.dashes.is_empty() {
                r::stroke(&points, closed, width, cap, join, self.curved, &mut out);
            } else {
                let pattern: Vec<f64> = self.dashes.iter().map(|&d| f64::from(d)).collect();
                for piece in r::dash(&points, closed, &pattern, 0.0) {
                    r::stroke(&piece, false, width, cap, join, self.curved, &mut out);
                }
            }
        }
        r::map(&mut out, m);
        r::cover(N, N, &out, false)
    }

    fn check(&self, report: &mut Report, group: &'static str, name: String, m: Affine) {
        let mut stroke = Stroke::new(self.width);
        stroke.cap = self.cap;
        stroke.join = self.join;
        stroke.dashes = self.dashes.into();
        let mut op = PathOp::new(self.path.clone(), PathPaint::Stroke(stroke), Color::WHITE);
        op.transform = m;
        let mut s = scene();
        s.push(Op::Path(op));
        report.check(group, || name, &s, 24, &self.expected(m));
    }
}

fn line(a: Point, b: Point) -> Path {
    let mut path = Path::new();
    path.move_to(a).line_to(b);
    path
}

pub fn strokes(report: &mut Report) {
    for angle in ANGLES {
        for width in [0.1, 0.4, 0.8, 1.0, 1.5, 3.0, 9.0] {
            let offset = OFFSETS[(angle as usize + (width * 10.0) as usize) % 4];
            let path = line(
                turned(angle, -17.0, 0.0, offset),
                turned(angle, 17.0, 0.0, offset),
            );
            for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
                let mut case = StrokeCase::new(path.clone(), width);
                case.cap = cap;
                let name = format!("line angle {angle} width {width} {cap:?}");
                let group = if width < 1.0 {
                    "stroke hairlines"
                } else {
                    "stroke lines"
                };
                case.check(report, group, name, Affine::IDENTITY);
            }
        }
    }
    for width in [1.0, 3.0, 7.0, 14.0] {
        for join in [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel] {
            for (i, bend) in [2.0, 20.0, 80.0, 140.0, 172.0].into_iter().enumerate() {
                let offset = OFFSETS[i % 4];
                let corner = turned(0.0, 0.0, 0.0, offset);
                let mut path = Path::new();
                path.move_to(turned(7.0, -16.0, 0.0, offset))
                    .line_to(corner)
                    .line_to(turned(7.0 + bend, 16.0, 0.0, offset));
                let mut case = StrokeCase::new(path, width);
                case.join = join;
                let name = format!("join {join:?} bend {bend} width {width}");
                case.check(report, "stroke joins", name, Affine::IDENTITY);
            }
            let square = polygon(&[p(9.3, 11.2), p(37.0, 9.4), p(39.5, 36.1), p(11.0, 39.0)]);
            let mut case = StrokeCase::new(square, width);
            case.join = join;
            let name = format!("closed {join:?} width {width}");
            case.check(report, "stroke joins", name, Affine::IDENTITY);
        }
    }
    for width in [0.5, 1.5, 4.0, 10.0, 24.0] {
        for radius in [2.0, 8.0, 17.0] {
            let mut case = StrokeCase::new(Path::circle(p(24.2, 23.8), radius), width);
            case.curved = true;
            let name = format!("ring r {radius} width {width}");
            case.check(report, "stroke curves", name, Affine::IDENTITY);
        }
        let mut wave = Path::new();
        wave.move_to(p(5.0, 30.0))
            .cubic_to(p(14.0, 0.0), p(30.0, 52.0), p(43.0, 16.0));
        let mut case = StrokeCase::new(wave, width);
        case.curved = true;
        case.cap = LineCap::Round;
        let name = format!("wave width {width}");
        case.check(report, "stroke curves", name, Affine::IDENTITY);
    }
    for scale in [6.0, 24.0] {
        let mut case = StrokeCase::new(Path::circle(p(0.0, 0.0), 17.0 / scale), 3.0 / scale);
        case.curved = true;
        let m = Affine::new(scale, 0.0, 0.0, scale, 24.0, 24.0);
        case.check(report, "stroke curves", format!("scaled ring {scale}"), m);
    }
    // A stretched pen: the width follows the transform.
    let mut case = StrokeCase::new(Path::circle(p(0.0, 0.0), 8.0), 3.0);
    case.curved = true;
    let m = Affine::new(2.4, 0.0, 0.0, 0.8, 24.0, 24.0);
    case.check(report, "stroke curves", "stretched ring".into(), m);

    for angle in ANGLES {
        for width in [0.6, 1.0, 2.0, 5.0] {
            let path = line(
                turned(angle, -20.0, 0.0, 0.3),
                turned(angle, 20.0, 0.0, 0.3),
            );
            for (cap, dashes) in [
                (LineCap::Butt, &[5.0, 3.0][..]),
                (LineCap::Round, &[0.0, 7.0][..]),
                (LineCap::Butt, &[1.0, 1.0][..]),
            ] {
                let mut case = StrokeCase::new(path.clone(), width);
                case.cap = cap;
                case.dashes = dashes;
                let name = format!("dash {dashes:?} angle {angle} width {width}");
                case.check(report, "stroke dashes", name, Affine::IDENTITY);
            }
        }
    }
}

fn rect_scene(shape: Shape, m: Affine) -> Scene {
    let mut s = scene();
    let mut op = RectOp::new(shape, Color::WHITE);
    op.transform = m;
    s.push(Op::Rect(op));
    s
}

fn about_center(angle: f32) -> Affine {
    Affine::translate(24.0, 24.0)
        * Affine::rotate(angle.to_radians())
        * Affine::translate(-24.0, -24.0)
}

fn border_reference(shape: Shape, widths: [f64; 4], m: Affine) -> Vec<f64> {
    let mut ring = vec![r::shape(shape), r::reversed(r::inner(shape, widths))];
    ring.retain(|c| !c.is_empty());
    r::map(&mut ring, m);
    r::cover(N, N, &ring, false)
}

fn check_border(
    report: &mut Report,
    group: &'static str,
    name: String,
    shape: Shape,
    widths: [f32; 4],
    m: Affine,
) {
    let [t, rt, b, l] = widths;
    let mut op = BorderOp::new(shape, Insets::new(t, rt, b, l), Color::WHITE);
    op.transform = m;
    let mut s = scene();
    s.push(Op::Border(op));
    let want = border_reference(shape, widths.map(f64::from), m);
    report.check(group, || name, &s, 24, &want);
}

/// The dashes or dots of one side of a border, along the middle of the ring.
fn side_pattern(shape: Shape, width: f32, side: usize, dotted: bool) -> Vec<Contour> {
    let w = f64::from(width);
    let rect = shape.rect;
    let radius = f64::from(shape.radii.top_left) - w * 0.5;
    let (x0, y0) = (f64::from(rect.x) + w * 0.5, f64::from(rect.y) + w * 0.5);
    let (x1, y1) = (
        f64::from(rect.right()) - w * 0.5,
        f64::from(rect.bottom()) - w * 0.5,
    );
    // Corner centers and the angle each side starts at, clockwise from the top.
    let centers = [
        (x0 + radius, y0 + radius),
        (x1 - radius, y0 + radius),
        (x1 - radius, y1 - radius),
        (x0 + radius, y1 - radius),
    ];
    let mid = std::f64::consts::FRAC_PI_4;
    let normal = (side as f64 - 1.0) * std::f64::consts::FRAC_PI_2;
    let arc = |c: (f64, f64), from: f64, to: f64| {
        (0..=96).map(move |i| {
            let a = from + (to - from) * i as f64 / 96.0;
            (c.0 + radius * a.cos(), c.1 + radius * a.sin())
        })
    };
    let points: Contour = arc(centers[side], normal - mid, normal)
        .chain(arc(centers[(side + 1) % 4], normal, normal + mid))
        .collect();
    let length: f64 = points
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
        .sum();
    // Dashes of 2 widths and gaps of 1 from 3 pixels on, 3 and 2 below.
    let (nominal, filled) = match (dotted, width >= 3.0) {
        (true, _) => (w * 2.0, 0.0),
        (false, true) => (w * 3.0, 2.0 / 3.0),
        (false, false) => (w * 5.0, 0.6),
    };
    let count = (length / nominal).round().max(1.0);
    let spacing = length / count;
    let mut out = Vec::new();
    if dotted {
        let mut pieces = r::dash(&points, false, &[1e-6, spacing - 1e-6], 0.0);
        pieces.push(vec![points[points.len() - 1]]);
        for piece in pieces {
            r::stroke(
                &piece[..1],
                false,
                w,
                Cap::Round,
                Join::Round,
                true,
                &mut out,
            );
        }
    } else {
        let pattern = [spacing * filled, spacing * (1.0 - filled)];
        for piece in r::dash(&points, false, &pattern, spacing * filled * 0.5) {
            r::stroke(&piece, false, w, Cap::Butt, Join::Round, true, &mut out);
        }
    }
    out
}

pub fn shapes(report: &mut Report) {
    for radius in [0.0, 1.0, 2.0, 3.0, 4.5, 7.0, 12.0, 20.0] {
        for (i, offset) in OFFSETS.into_iter().enumerate() {
            for smoothing in [0.0, 0.6, 1.0] {
                let rect = Rect::new(4.0 + offset, 6.0 + OFFSETS[(i + 1) % 4], 37.3, 33.0);
                let shape = Shape::new(rect, radius.into(), smoothing);
                let want = r::cover(N, N, &[r::shape(shape)], false);
                let name = format!("rect r {radius} smooth {smoothing} at {offset}");
                let group = if smoothing == 0.0 {
                    "rects"
                } else {
                    "rects squircle"
                };
                let s = rect_scene(shape, Affine::IDENTITY);
                report.check(group, || name, &s, 24, &want);
            }
        }
    }
    // Shapes smaller than a pixel or two keep their area.
    for size in [0.2, 0.7, 1.0, 1.6, 2.5, 4.0] {
        for offset in OFFSETS {
            let rect = Rect::new(20.0 + offset, 20.0 + offset * 0.6, size, size);
            let shape = Shape::rounded(rect, size * 0.5);
            let want = r::cover(N, N, &[r::shape(shape)], false);
            let s = rect_scene(shape, Affine::IDENTITY);
            report.check(
                "tiny dots",
                || format!("dot {size} at {offset}"),
                &s,
                24,
                &want,
            );
        }
    }
    let corners = Corners::new(14.0, 3.0, 9.0, 0.0);
    for angle in [0.5, 1.0, 3.0, 5.0, 27.0, 45.0, 88.0, 90.0, 133.0] {
        for (w, h, radius) in [(34.0, 22.0, 0.0), (34.0, 26.0, 8.0), (38.0, 0.6, 0.0)] {
            let rect = Rect::new(24.3 - w / 2.0, 23.8 - h / 2.0, w, h);
            let shape = Shape::rounded(rect, radius);
            let m = about_center(angle);
            let mut contours = vec![r::shape(shape)];
            r::map(&mut contours, m);
            let want = r::cover(N, N, &contours, false);
            let name = format!("turned {angle} {w}x{h} r {radius}");
            report.check("rects rotated", || name, &rect_scene(shape, m), 24, &want);
        }
        let shape = Shape::new(Rect::new(8.0, 10.0, 31.0, 27.0), corners, 0.7);
        for widths in [[1.0; 4], [2.0, 5.0, 3.0, 1.0]] {
            let name = format!("turned border {angle} {widths:?}");
            check_border(
                report,
                "borders rotated",
                name,
                shape,
                widths,
                about_center(angle),
            );
        }
    }
    for radius in [0.0, 2.0, 4.0, 9.0, 16.0] {
        for width in [0.4, 1.0, 1.5, 2.0, 3.0, 6.0] {
            for offset in [0.0, 0.31, 0.5] {
                let rect = Rect::new(5.0 + offset, 6.0 + offset, 34.0, 32.0);
                let shape = Shape::rounded(rect, radius);
                let name = format!("border r {radius} w {width} at {offset}");
                check_border(report, "borders", name, shape, [width; 4], Affine::IDENTITY);
            }
        }
    }
    for smoothing in [0.0, 1.0] {
        for widths in [
            [1.0, 2.0, 3.0, 4.0],
            [7.0, 3.0, 10.0, 13.0],
            [0.0, 1.0, 1.0, 0.0],
        ] {
            let shape = Shape::new(Rect::new(3.2, 4.6, 41.0, 38.0), corners, smoothing);
            let name = format!("uneven {widths:?} smooth {smoothing}");
            check_border(
                report,
                "borders uneven",
                name,
                shape,
                widths,
                Affine::IDENTITY,
            );
        }
    }
    for dotted in [false, true] {
        for width in [1.0, 2.0, 3.0, 5.0] {
            for radius in [6.0, 12.0] {
                for offset in [0.0, 0.4] {
                    let rect = Rect::new(4.0 + offset, 5.0 + offset, 39.0, 36.0);
                    let shape = Shape::rounded(rect, radius);
                    let mut op = BorderOp::new(shape, width, Color::WHITE);
                    op.style = if dotted {
                        BorderStyle::Dotted
                    } else {
                        BorderStyle::Dashed
                    };
                    let mut s = scene();
                    s.push(Op::Border(op));
                    let pieces: Vec<Contour> = (0..4)
                        .flat_map(|side| side_pattern(shape, width, side, dotted))
                        .collect();
                    let want = r::cover(N, N, &pieces, false);
                    let name = format!("dotted {dotted} w {width} r {radius} at {offset}");
                    report.check("borders patterned", || name, &s, 24, &want);
                }
            }
        }
    }
}

fn white() -> Image {
    Image::new(ImageId(7), (4, 4), 0, vec![0xffff_ffff; 16])
}

pub fn composed(report: &mut Report) {
    let image = white();
    for angle in [0.0, 0.5, 3.0, 30.0, 88.0] {
        for radius in [0.0, 3.0, 13.0] {
            for scale in [1.0, 1.25, 1.5, 1.75] {
                let rect = Rect::new(12.3, 13.6, 17.0 * scale, 13.0 * scale);
                let shape = Shape::rounded(rect, radius * scale);
                let m = about_center(angle);
                let mut op = ImageOp::new(image.clone(), shape);
                op.transform = m;
                let mut s = scene();
                s.push(Op::Image(op));
                let mut contours = vec![r::shape(shape)];
                r::map(&mut contours, m);
                let want = r::cover(N, N, &contours, false);
                let name = format!("image turned {angle} r {radius} scale {scale}");
                report.check("images", || name, &s, 24, &want);
            }
        }
    }
    let full = Rect::new(0.0, 0.0, N as f32, N as f32);
    for angle in [0.5, 2.0, 41.0, 89.0] {
        let path = polygon(&[
            turned(angle, -17.0, -9.0, 0.2),
            turned(angle, 17.0, -9.0, 0.2),
            turned(angle, 0.0, 15.0, 0.2),
        ]);
        let want = r::cover(N, N, &r::filled(&path), false);
        let mut layer = Layer::new(full);
        layer.clip = Some(Clip::Path(Arc::new(path), FillRule::NonZero));
        for opacity in [1.0, 0.999] {
            let mut layer = layer.clone();
            layer.opacity = opacity;
            let mut s = scene();
            s.push_layer(layer);
            s.push(Op::Rect(RectOp::new(full, Color::WHITE)));
            s.pop_layer();
            let name = format!("path clip angle {angle} opacity {opacity}");
            report.check("clips", || name, &s, 24, &want);
        }
    }
    for radius in [2.0, 5.0, 14.0] {
        for offset in OFFSETS {
            let shape = Shape::rounded(Rect::new(6.0 + offset, 7.0 + offset, 33.0, 30.0), radius);
            let want = r::cover(N, N, &[r::shape(shape)], false);
            let mut layer = Layer::new(shape.rect);
            layer.clip = Some(Clip::Shape(shape));
            let mut s = scene();
            s.push_layer(layer.clone());
            s.push(Op::Rect(RectOp::new(full, Color::WHITE)));
            s.pop_layer();
            report.check(
                "clips",
                || format!("rounded clip {radius} at {offset}"),
                &s,
                24,
                &want,
            );

            // A child exactly filling its rounded parent must not thin the edge.
            let mut s = scene();
            s.push_layer(layer);
            s.push(Op::Rect(RectOp::new(shape, Color::WHITE)));
            s.pop_layer();
            report.check(
                "clips",
                || format!("child fills clip {radius} at {offset}"),
                &s,
                24,
                &want,
            );

            // Inverting black shows the backdrop's outline in the color channels.
            let mut backdrop = Backdrop::new(shape);
            backdrop.filters = vec![Filter::Invert(1.0)].into();
            let mut layer = Layer::new(shape.rect);
            layer.backdrop = Some(Arc::new(backdrop));
            let mut s = Scene::new((N as u32, N as u32), Color::hex(0x000000));
            s.push_layer(layer).pop_layer();
            report.check(
                "backdrop outline",
                || format!("backdrop {radius} at {offset}"),
                &s,
                16,
                &want,
            );
        }
    }
}
