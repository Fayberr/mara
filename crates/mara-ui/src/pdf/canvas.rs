//! A stream of drawing operators and what it refers to.

use super::file::{Num, Ref, matrix, rgb};
use mara_scene::{FillRule, Path, PathVerb, Shape};
use mara_types::{Affine, Color, Point, Rect};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Everything is named after the number of its object, so that the resources of several
/// streams can be put together.
#[derive(Clone, Debug, Default)]
pub(super) struct Resources {
    fonts: BTreeSet<Ref>,
    objects: BTreeSet<Ref>,
    states: BTreeSet<Ref>,
    patterns: BTreeSet<Ref>,
}

impl Resources {
    pub fn extend(&mut self, other: &Self) {
        self.fonts.extend(&other.fonts);
        self.objects.extend(&other.objects);
        self.states.extend(&other.states);
        self.patterns.extend(&other.patterns);
    }
}

impl std::fmt::Display for Resources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<<")?;
        for (kind, letter, ids) in [
            ("Font", 'F', &self.fonts),
            ("XObject", 'X', &self.objects),
            ("ExtGState", 'G', &self.states),
            ("Pattern", 'P', &self.patterns),
        ] {
            if !ids.is_empty() {
                write!(f, "/{kind}<<")?;
                for id in ids {
                    write!(f, "/{letter}{} {id}", id.0)?;
                }
                f.write_str(">>")?;
            }
        }
        f.write_str(">>")
    }
}

/// What the operators so far have set.
#[derive(Clone, Default)]
struct Set {
    fill: Option<String>,
    state: Option<Ref>,
}

#[derive(Default)]
pub(super) struct Canvas {
    pub code: String,
    pub resources: Resources,
    /// From the scene to the space that patterns of this stream are placed in.
    pub base: Affine,
    set: Set,
    saved: Vec<Set>,
}

impl Canvas {
    pub fn new(base: Affine) -> Self {
        Self {
            base,
            ..Self::default()
        }
    }

    pub fn save(&mut self) {
        self.code.push_str("q\n");
        self.saved.push(self.set.clone());
    }

    pub fn restore(&mut self) {
        self.code.push_str("Q\n");
        self.set = self.saved.pop().unwrap_or_default();
    }

    /// Changes the space of what follows, until [`restore`](Self::restore).
    pub fn transform(&mut self, by: Affine) {
        let _ = writeln!(self.code, "{} cm", matrix(by));
    }

    pub fn state(&mut self, state: Ref) {
        if self.set.state != Some(state) {
            self.resources.states.insert(state);
            let _ = writeln!(self.code, "/G{} gs", state.0);
            self.set.state = Some(state);
        }
    }

    /// Whether a graphics state was set since the surrounding one.
    pub fn has_state(&self) -> bool {
        self.set.state.is_some()
    }

    pub fn fill_color(&mut self, color: Color) {
        let color = rgb(color);
        if self.set.fill.as_ref() != Some(&color) {
            let _ = writeln!(self.code, "{color} rg");
            self.set.fill = Some(color);
        }
    }

    pub fn stroke_color(&mut self, color: Color) {
        let _ = writeln!(self.code, "{} RG", rgb(color));
    }

    pub fn fill_pattern(&mut self, pattern: Ref) {
        self.resources.patterns.insert(pattern);
        let _ = writeln!(self.code, "/Pattern cs/P{} scn", pattern.0);
        self.set.fill = None;
    }

    pub fn stroke_pattern(&mut self, pattern: Ref) {
        self.resources.patterns.insert(pattern);
        let _ = writeln!(self.code, "/Pattern CS/P{} SCN", pattern.0);
    }

    pub fn object(&mut self, object: Ref) {
        self.resources.objects.insert(object);
        let _ = writeln!(self.code, "/X{} Do", object.0);
    }

    pub fn font(&mut self, font: Ref, size: f32) {
        self.resources.fonts.insert(font);
        let _ = writeln!(self.code, "/F{} {} Tf", font.0, Num(size));
    }

    /// Limits what follows to the outline last given.
    pub fn clip(&mut self, rule: FillRule) {
        self.code.push_str(match rule {
            FillRule::NonZero => "W n\n",
            FillRule::EvenOdd => "W* n\n",
        });
    }

    pub fn fill(&mut self, rule: FillRule) {
        self.code.push_str(match rule {
            FillRule::NonZero => "f\n",
            FillRule::EvenOdd => "f*\n",
        });
    }

    pub fn rect(&mut self, r: Rect) {
        let _ = writeln!(
            self.code,
            "{} {} {} {} re",
            Num(r.x),
            Num(r.y),
            Num(r.width),
            Num(r.height)
        );
    }

    pub fn shape(&mut self, shape: Shape, t: Affine) {
        let upright = t.0[1] == 0.0 && t.0[2] == 0.0;
        let radii = shape.normalized_radii();
        if upright && radii == mara_types::Corners::ZERO {
            self.rect(t.transform_rect(shape.rect));
        } else {
            self.path(&shape.to_path(), t);
        }
    }

    pub fn path(&mut self, path: &Path, t: Affine) {
        let (mut last, mut first) = (Point::ZERO, Point::ZERO);
        // A line needs a point to start from, which a path may leave out.
        let mut open = false;
        for verb in path.verbs() {
            if !open && !matches!(verb, PathVerb::MoveTo(_) | PathVerb::Close) {
                self.point(t, last);
                self.code.push_str("m\n");
                first = last;
                open = true;
            }
            match *verb {
                PathVerb::MoveTo(p) => {
                    self.point(t, p);
                    self.code.push_str("m\n");
                    (last, first) = (p, p);
                    open = true;
                }
                PathVerb::LineTo(p) => {
                    self.point(t, p);
                    self.code.push_str("l\n");
                    last = p;
                }
                PathVerb::QuadTo(c, p) => {
                    let (a, b) = super::cff::raise(last, c, p);
                    self.curve(t, [a, b, p]);
                    last = p;
                }
                PathVerb::CubicTo(a, b, p) => {
                    self.curve(t, [a, b, p]);
                    last = p;
                }
                PathVerb::Close => {
                    if open {
                        self.code.push_str("h\n");
                    }
                    last = first;
                    open = false;
                }
            }
        }
    }

    fn curve(&mut self, t: Affine, points: [Point; 3]) {
        for p in points {
            self.point(t, p);
        }
        self.code.push_str("c\n");
    }

    fn point(&mut self, t: Affine, p: Point) {
        let p = t.transform_point(p);
        let _ = write!(self.code, "{} {} ", Num(p.x), Num(p.y));
    }
}

/// A rectangle whose corners reach differently far across and down, as the inside of a border
/// has them.
pub(super) struct Round {
    pub rect: Rect,
    across: [f32; 4],
    down: [f32; 4],
    smoothing: f32,
}

impl Round {
    pub fn new(shape: Shape) -> Self {
        let c = shape.normalized_radii();
        let radii = [c.top_left, c.top_right, c.bottom_right, c.bottom_left];
        Self {
            rect: shape.rect,
            across: radii,
            down: radii,
            smoothing: shape.smoothing,
        }
    }

    /// A backdrop can have oval corners too.
    pub fn backdrop(backdrop: &mara_scene::Backdrop) -> Self {
        let (across, down) = backdrop.normalized_radii();
        Self {
            rect: backdrop.shape.rect,
            across,
            down,
            smoothing: backdrop.shape.smoothing,
        }
    }

    /// Inside a border with widths top, right, bottom and left.
    pub fn inner(&self, [t, r, b, l]: [f32; 4]) -> Self {
        let rect = self.rect.inset(mara_types::Insets::new(t, r, b, l));
        let less = |radii: [f32; 4], by: [f32; 4]| {
            std::array::from_fn::<_, 4, _>(|i| (radii[i] - by[i]).max(0.0))
        };
        let (across, down) = (
            less(self.across, [l, r, r, l]),
            less(self.down, [t, t, b, b]),
        );
        let ([a, b, c, d], [e, f, g, h]) = (across, down);
        let fit = 1.0_f32
            .min(rect.width / (a + b))
            .min(rect.width / (c + d))
            .min(rect.height / (e + h))
            .min(rect.height / (f + g))
            .max(0.0);
        Self {
            rect,
            across: across.map(|v| v * fit),
            down: down.map(|v| v * fit),
            smoothing: self.smoothing,
        }
    }

    /// The corners clockwise from the top left, each as the curve through it.
    fn corners(&self) -> [[Point; 4]; 4] {
        // The handles of a `Shape`.
        let smoothing = if self.smoothing.is_nan() {
            0.0
        } else {
            self.smoothing.clamp(0.0, 1.0)
        };
        let k = 0.552_284_8 + (0.909_057_1 - 0.552_284_8) * smoothing;
        let r = self.rect;
        // Each corner, the way in and the way out.
        let corners = [
            (r.x, r.y, (0.0, 1.0), (1.0, 0.0)),
            (r.right(), r.y, (-1.0, 0.0), (0.0, 1.0)),
            (r.right(), r.bottom(), (0.0, -1.0), (-1.0, 0.0)),
            (r.x, r.bottom(), (1.0, 0.0), (0.0, -1.0)),
        ];
        std::array::from_fn(|i| {
            let (x, y, from, to) = corners[i];
            let (mut rx, mut ry) = (self.across[i], self.down[i]);
            if rx <= 0.0 || ry <= 0.0 {
                (rx, ry) = (0.0, 0.0);
            }
            let along = |way: (f32, f32), share: f32| {
                Point::new(x + way.0 * rx * share, y + way.1 * ry * share)
            };
            [
                along(from, 1.0),
                along(from, 1.0 - k),
                along(to, 1.0 - k),
                along(to, 1.0),
            ]
        })
    }

    pub fn path(&self) -> Path {
        let mut path = Path::new();
        if !self.rect.is_empty() {
            for (i, corner) in self.corners().into_iter().enumerate() {
                bend(&mut path, corner, i == 0);
            }
            path.close();
        }
        path
    }

    pub fn is_sharp(&self, corner: usize) -> bool {
        self.across[corner] <= 0.0 || self.down[corner] <= 0.0
    }

    /// Points along a side, from the middle of one corner to the middle of the next.
    pub fn side(&self, side: usize) -> Vec<Point> {
        const STEPS: usize = 32;
        let corners = self.corners();
        let bend = |n: usize, from: f32| {
            let [a, b, c, d] = corners[n % 4];
            let steps = if a == d { 0 } else { STEPS };
            (0..=steps).map(move |i| {
                let t = from + 0.5 * i as f32 / STEPS as f32;
                let u = 1.0 - t;
                let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                let sum = |of: fn(Point) -> f32| {
                    let parts = [a, b, c, d].map(of).into_iter().zip(weights);
                    parts.map(|(v, w)| v * w).sum()
                };
                Point::new(sum(|p| p.x), sum(|p| p.y))
            })
        };
        bend(side, 0.5).chain(bend(side + 1, 0.0)).collect()
    }

    /// What lies between this outline and that inside a border of these widths. Sides without
    /// a width have no outline of their own, which some viewers would show as a faint line.
    pub fn ring(&self, widths: [f32; 4]) -> Path {
        let inner = self.inner(widths);
        if inner.rect.is_empty() {
            return self.path();
        }
        let back = |[a, b, c, d]: [Point; 4]| [d, c, b, a];
        let (outside, inside) = (self.corners(), inner.corners());
        let mut path = Path::new();
        let drawn = |side: usize| widths[side % 4] > 0.0;
        if (0..4).all(drawn) {
            path = self.path();
            for i in (0..4).rev() {
                bend(&mut path, back(inside[i]), i == 3);
            }
            path.close();
            return path;
        }
        // Side n goes from corner n to the next one.
        for first in (0..4).filter(|&n| drawn(n) && !drawn(n + 3)) {
            let count = (0..4).take_while(|&n| drawn(first + n)).count();
            for n in 0..=count {
                bend(&mut path, outside[(first + n) % 4], n == 0);
            }
            for n in (0..=count).rev() {
                bend(&mut path, back(inside[(first + n) % 4]), false);
            }
            path.close();
        }
        path
    }
}

/// Goes to the start of a corner and through it.
fn bend(path: &mut Path, [from, a, b, to]: [Point; 4], start: bool) {
    if start {
        path.move_to(from);
    } else {
        path.line_to(from);
    }
    if from != to {
        path.cubic_to(a, b, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_of_even_corners_is_that_of_the_shape() {
        let rect = Rect::new(10.0, 20.0, 100.0, 60.0);
        let shape = Shape::new(rect, mara_types::Corners::new(8.0, 0.0, 20.0, 4.0), 0.5);
        let (own, theirs) = (Round::new(shape).path(), shape.to_path());
        for n in 0..4000 {
            let p = Point::new(8.0 + (n % 80) as f32 * 1.3, 18.0 + (n / 80) as f32 * 1.3);
            assert_eq!(
                own.contains(p, FillRule::NonZero),
                theirs.contains(p, FillRule::NonZero),
                "{p:?}"
            );
        }
    }

    #[test]
    fn a_ring_covers_what_lies_between_and_has_no_empty_sides() {
        let rect = Rect::new(0.0, 0.0, 100.0, 60.0);
        for radius in [0.0, 12.0] {
            let outer = Round::new(Shape::rounded(rect, radius));
            for sides in 1..16_u32 {
                let widths =
                    std::array::from_fn(|i| [4.0, 6.0, 3.0, 9.0][i] * (sides >> i & 1) as f32);
                let ring = outer.ring(widths);
                let (whole, inner) = (outer.path(), outer.inner(widths).path());
                for n in 0..5000 {
                    let p = Point::new((n % 100) as f32 + 0.37, (n / 100) as f32 * 1.2 + 0.41);
                    let rule = FillRule::NonZero;
                    let between = whole.contains(p, rule) && !inner.contains(p, rule);
                    assert_eq!(ring.contains(p, rule), between, "{radius} {widths:?} {p:?}");
                }
            }
        }
        let below = Round::new(Shape::rect(rect)).ring([0.0, 0.0, 2.0, 0.0]);
        assert_eq!(below.bounds(), Some(Rect::new(0.0, 58.0, 100.0, 2.0)));
    }

    #[test]
    fn restoring_forgets_what_was_set_since() {
        let mut canvas = Canvas::new(Affine::IDENTITY);
        canvas.fill_color(Color::BLACK);
        canvas.save();
        canvas.fill_color(Color::WHITE);
        canvas.restore();
        canvas.fill_color(Color::BLACK);
        assert_eq!(canvas.code, "0 0 0 rg\nq\n1 1 1 rg\nQ\n");
    }

    #[test]
    fn a_path_without_a_start_begins_at_its_last_point() {
        let mut path = Path::new();
        path.line_to(Point::new(5.0, 0.0)).close();
        path.line_to(Point::new(0.0, 5.0));
        let mut canvas = Canvas::new(Affine::IDENTITY);
        canvas.path(&path, Affine::IDENTITY);
        assert_eq!(canvas.code, "0 0 m\n5 0 l\nh\n0 0 m\n0 5 l\n");
    }
}
