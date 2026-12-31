//! Lines around a box: its border and its outline, in every style.
//!
//! What the renderers draw as a border stays one. Everything else is put together from
//! rings, clips and strokes that both of them have.

use super::contour::Contour;
use crate::style::BorderStyle;
use mara_scene::{
    BorderOp, Brush, Clip, FillRule, Layer, LineCap, Op, Path, PathOp, PathPaint, PathVerb, Stroke,
};
use mara_types::{Color, Insets, Point, Rect};
use std::sync::Arc;

/// A line along the inside of an outline. Device pixels.
pub(crate) struct Rim {
    pub outer: Contour,
    /// Whole pixels.
    pub widths: Insets,
    /// Top, right, bottom, left.
    pub brushes: [Brush; 4],
    pub style: BorderStyle,
    /// How far the dashes have moved, clockwise, counted in dashes. With it they run around the box as one
    /// line instead of starting anew on every side.
    pub dash_offset: Option<f32>,
}

fn sides(w: Insets) -> [f32; 4] {
    [w.top, w.right, w.bottom, w.left].map(|v| v.max(0.0))
}

fn insets(w: [f32; 4]) -> Insets {
    Insets::new(w[0], w[1], w[2], w[3])
}

impl Rim {
    pub fn draw(self, ops: &mut Vec<Op>) {
        let widths = sides(self.widths);
        if widths == [0.0; 4] || self.outer.rect.is_empty() {
            return;
        }
        let none = [0.0; 4];
        match self.style {
            BorderStyle::Solid => self.ring(none, widths, &self.brushes, ops),
            BorderStyle::Dashed | BorderStyle::Dotted => self.dashes(widths, ops),
            BorderStyle::Double => {
                if widths.iter().all(|&w| w < 3.0) {
                    return self.ring(none, widths, &self.brushes, ops);
                }
                let line = widths.map(|w| (w / 3.0).round().max(w.min(1.0)));
                self.ring(none, line, &self.brushes, ops);
                let from = std::array::from_fn(|i| (widths[i] - line[i]).max(line[i]));
                self.ring(from, widths, &self.brushes, ops);
            }
            BorderStyle::Inset => self.shaded(none, widths, true, ops),
            BorderStyle::Outset => self.shaded(none, widths, false, ops),
            BorderStyle::Groove | BorderStyle::Ridge => {
                // An odd pixel goes where browsers put it.
                let sharp = self.outer.rx == [0.0; 4];
                let half = |i: usize| match i {
                    0 | 3 if sharp => (widths[i] * 0.5).ceil(),
                    _ => (widths[i] * 0.5).floor(),
                };
                let middle: [f32; 4] = std::array::from_fn(half);
                let sunk = self.style == BorderStyle::Groove;
                // The outer tone goes on under the inner one, or what is behind both would
                // show through the soft edges where they meet.
                let under = match self.opaque() {
                    true => std::array::from_fn(|i| ((middle[i] + widths[i]) * 0.5).ceil()),
                    false => middle,
                };
                self.shaded(none, under, sunk, ops);
                self.shaded(middle, widths, !sunk, ops);
            }
        }
    }

    /// A ring lit from the top left. `sunk` puts its top and left side in the shade.
    fn shaded(&self, from: [f32; 4], to: [f32; 4], sunk: bool, ops: &mut Vec<Op>) {
        let dark = |side: usize| matches!(side, 0 | 3) == sunk;
        let colors: Option<Vec<Color>> = (self.brushes.iter())
            .map(|brush| match brush {
                Brush::Solid(color) => Some(*color),
                _ => None,
            })
            .collect();
        if let Some(colors) = colors {
            let brushes = std::array::from_fn(|i| Brush::Solid(shade(colors[i], dark(i))));
            return self.ring(from, to, &brushes, ops);
        }
        // A gradient or a picture has no darker twin, so the shade is laid over it.
        self.ring(from, to, &self.brushes, ops);
        let veil = std::array::from_fn(|i| {
            Brush::Solid(match dark(i) {
                true => Color::BLACK.with_alpha(0.4),
                false => Color::WHITE.with_alpha(0.25),
            })
        });
        self.ring(from, to, &veil, ops);
    }

    /// The part of the line between two depths, measured from the outside.
    fn ring(&self, from: [f32; 4], to: [f32; 4], brushes: &[Brush; 4], ops: &mut Vec<Op>) {
        let widths: [f32; 4] = std::array::from_fn(|i| (to[i] - from[i]).max(0.0));
        if widths == [0.0; 4] {
            return;
        }
        let outer = match from == [0.0; 4] {
            true => self.outer,
            false => self.outer.inset(insets(from)),
        };
        if let Some(shape) = outer.shape() {
            let mut op = BorderOp::new(shape, insets(widths), Color::TRANSPARENT);
            op.brushes = brushes.clone();
            ops.push(Op::Border(op));
            return;
        }
        let mut path = outer.path();
        self.outer.inset(insets(to)).add_to(&mut path);
        let path = Arc::new(path);
        let fill = PathPaint::Fill(FillRule::EvenOdd);
        let draw = |brush| PathOp::new(path.clone(), fill.clone(), brush);
        self.by_side(widths, brushes, ops, |_, _| true, |_, brush| draw(brush));
    }

    fn opaque(&self) -> bool {
        let solid = |brush: &Brush| matches!(brush, Brush::Solid(color) if color.a >= 1.0);
        self.brushes.iter().all(solid)
    }

    /// Draws something that goes all the way around, in the brush of each side. Sides that
    /// are `alike` are drawn as one.
    fn by_side(
        &self,
        widths: [f32; 4],
        brushes: &[Brush; 4],
        ops: &mut Vec<Op>,
        alike: impl Fn(usize, usize) -> bool,
        draw: impl Fn(usize, Brush) -> PathOp,
    ) {
        let mut left: Vec<usize> = (0..4).filter(|&i| widths[i] > 0.0).collect();
        while let Some(&first) = left.first() {
            let same = |&i: &usize| brushes[i] == brushes[first] && alike(first, i);
            let sides: Vec<usize> = left.iter().copied().filter(same).collect();
            let whole = sides.len() == left.len()
                && sides.len() == widths.iter().filter(|w| **w > 0.0).count();
            left.retain(|i| !sides.contains(i));
            let op = Op::Path(draw(first, brushes[first].clone()));
            if whole {
                ops.push(op);
                return;
            }
            let mut clip = Path::new();
            for &side in &sides {
                self.add_sector(side, &mut clip);
            }
            let bounds = clip.bounds().map_or(Rect::ZERO, super::layers::round_out);
            if bounds.is_empty() {
                continue;
            }
            let mut layer = Layer::new(bounds);
            layer.clip = Some(Clip::Path(Arc::new(clip), FillRule::NonZero));
            ops.extend([Op::PushLayer(layer), op, Op::PopLayer]);
        }
    }

    /// The part of the box that belongs to one side: up to the lines from its corners
    /// inward, where the two borders that meet there are equally deep.
    fn add_sector(&self, side: usize, path: &mut Path) {
        let r = self.outer.rect;
        let [top, right, bottom, left] = sides(self.widths);
        let room = |length: f32, a: f32, b: f32| match a + b > 0.0 {
            true => length / (a + b),
            false => f32::INFINITY,
        };
        // Until the lines of two corners meet.
        let t = room(r.width, left, right).min(room(r.height, top, bottom));
        let corners = [
            ((r.x, r.y), (left, top)),
            ((r.right(), r.y), (-right, top)),
            ((r.right(), r.bottom()), (-right, -bottom)),
            ((r.x, r.bottom()), (left, -bottom)),
        ];
        let ((x1, y1), (dx1, dy1)) = corners[side];
        let ((x2, y2), (dx2, dy2)) = corners[(side + 1) % 4];
        path.move_to(Point::new(x1, y1))
            .line_to(Point::new(x2, y2))
            .line_to(Point::new(x2 + dx2 * t, y2 + dy2 * t))
            .line_to(Point::new(x1 + dx1 * t, y1 + dy1 * t))
            .close();
    }

    fn dashes(&self, widths: [f32; 4], ops: &mut Vec<Op>) {
        if let (None, Some(shape)) = (self.dash_offset, self.outer.shape()) {
            let mut op = BorderOp::new(shape, self.widths, Color::TRANSPARENT);
            op.brushes = self.brushes.clone();
            op.style = match self.style {
                BorderStyle::Dotted => mara_scene::BorderStyle::Dotted,
                _ => mara_scene::BorderStyle::Dashed,
            };
            ops.push(Op::Border(op));
            return;
        }
        let middle = self.outer.inset(insets(widths.map(|w| w * 0.5)));
        let path = Arc::new(middle.path());
        let length = length(&path);
        let dotted = self.style == BorderStyle::Dotted;
        let alike = |a: usize, b: usize| widths[a] == widths[b];
        self.by_side(widths, &self.brushes, ops, alike, |side, brush| {
            let width = widths[side];
            let mut stroke = Stroke::new(width);
            // The proportions browsers use, with a whole number of dashes around.
            let (dash, gap) = match (dotted, width >= 3.0) {
                (true, _) => (0.0, 2.0 * width),
                (false, true) => (2.0 * width, width),
                (false, false) => (3.0 * width, 2.0 * width),
            };
            let count = (length / (dash + gap)).round().max(1.0);
            let fit = length / (count * (dash + gap));
            stroke.dashes = [dash * fit, gap * fit].into();
            let period = (dash + gap) * fit;
            stroke.dash_offset = -(self.dash_offset.unwrap_or(0.0) % 1.0) * period;
            if dotted {
                stroke.cap = LineCap::Round;
            }
            PathOp::new(path.clone(), PathPaint::Stroke(stroke), brush)
        });
    }
}

/// Leaves a part of the upper border out of the operations from `from` on: from the left to the
/// right, and how deep.
pub(super) fn leave_gap(
    rect: Rect,
    (left, right, depth): (f32, f32, f32),
    from: usize,
    ops: &mut Vec<Op>,
) {
    if right <= left || ops.len() == from {
        return;
    }
    let bounds = super::layers::round_out(rect);
    let bottom = rect.y + depth;
    let mut around = Path::new();
    // Three sides and a slit in the fourth, as one outline.
    around
        .move_to(Point::new(bounds.x, bounds.y))
        .line_to(Point::new(left, bounds.y))
        .line_to(Point::new(left, bottom))
        .line_to(Point::new(right, bottom))
        .line_to(Point::new(right, bounds.y))
        .line_to(Point::new(bounds.right(), bounds.y))
        .line_to(Point::new(bounds.right(), bounds.bottom()))
        .line_to(Point::new(bounds.x, bounds.bottom()))
        .close();
    let mut layer = Layer::new(bounds);
    layer.clip = Some(Clip::Path(Arc::new(around), FillRule::NonZero));
    ops.insert(from, Op::PushLayer(layer));
    ops.push(Op::PopLayer);
}

/// How long a path of lines and cubics is, to a small fraction of a pixel.
fn length(path: &Path) -> f32 {
    const STEPS: u32 = 24;
    let distance = |a: Point, b: Point| (a.x - b.x).hypot(a.y - b.y);
    let (mut start, mut at, mut total) = (Point::ZERO, Point::ZERO, 0.0);
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => (start, at) = (p, p),
            PathVerb::LineTo(p) => {
                total += distance(at, p);
                at = p;
            }
            PathVerb::CubicTo(a, b, p) => {
                let from = at;
                for i in 1..=STEPS {
                    let t = i as f32 / STEPS as f32;
                    let u = 1.0 - t;
                    let mix = |p0: f32, p1: f32, p2: f32, p3: f32| {
                        u * u * u * p0
                            + 3.0 * u * u * t * p1
                            + 3.0 * u * t * t * p2
                            + t * t * t * p3
                    };
                    let next = Point::new(mix(from.x, a.x, b.x, p.x), mix(from.y, a.y, b.y, p.y));
                    total += distance(at, next);
                    at = next;
                }
            }
            PathVerb::Close => {
                total += distance(at, start);
                at = start;
            }
            PathVerb::QuadTo(..) => {}
        }
    }
    total
}

/// The lit or shaded side of a color, as browsers have it. A color too dark to be shaded
/// is lightened first, or both sides would look the same.
fn shade(color: Color, dark: bool) -> Color {
    let scaled = |c: Color, by: f32| {
        let channel = |v: f32| (v * by).clamp(0.0, 1.0);
        Color::new(channel(c.r), channel(c.g), channel(c.b), c.a)
    };
    let brightest = |c: Color| c.r.max(c.g).max(c.b);
    let light = |c: Color| match brightest(c) {
        v if v <= 0.0 => Color::new(0.33, 0.33, 0.33, c.a),
        v => scaled(c, (v + 0.33).min(1.0) / v),
    };
    let squares = color.r * color.r + color.g * color.g + color.b * color.b;
    let dim = 32.0_f32 / 255.0;
    match (squares <= 3.0 * dim * dim, dark) {
        (true, true) => light(color),
        (true, false) => light(light(color)),
        (false, true) => {
            let v = brightest(color);
            scaled(color, (v - 0.33).max(0.0) / v)
        }
        (false, false) => light(color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shades_are_those_of_the_browser() {
        let near = |color: Color, dark, expected: u32| {
            let got = shade(color, dark);
            let expected = Color::hex(expected);
            for (a, b) in [
                (got.r, expected.r),
                (got.g, expected.g),
                (got.b, expected.b),
            ] {
                assert!((a - b).abs() <= 1.5 / 255.0, "{got:?} {expected:?}");
            }
        };
        near(Color::hex(0x3366cc), true, 0x1e3c78);
        near(Color::hex(0x3366cc), false, 0x3f7fff);
        near(Color::WHITE, true, 0xababab);
        near(Color::WHITE, false, 0xffffff);
        near(Color::BLACK, true, 0x545454);
        near(Color::BLACK, false, 0xa8a8a8);
        near(Color::hex(0x101820), true, 0x3a5774);
        near(Color::hex(0x101820), false, 0x6496c8);
    }

    #[test]
    fn the_length_of_a_circle_is_its_circumference() {
        let circle = Contour::round(Rect::new(0.0, 0.0, 100.0, 100.0), 50.0.into(), 0.0);
        let expected = std::f32::consts::PI * 100.0;
        assert!((length(&circle.path()) - expected).abs() < 0.2);
        let square = Contour::round(Rect::new(0.0, 0.0, 30.0, 20.0), 0.0.into(), 0.0);
        assert_eq!(length(&square.path()), 100.0);
    }
}
