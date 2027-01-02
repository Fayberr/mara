//! Area coverage of device-space polygons, including overlapping contours.
//!
//! The sweep splits at vertices and edge intersections. Between events the
//! winding is constant between each pair of edges, so a filled span is a
//! trapezoid. Integrate its two signed boundaries over each pixel, then
//! quantize once. Applying a fill rule to the average winding would give
//! incorrect areas where contours overlap or cancel inside a pixel.

use mara_scene::{BorderOp, BorderStyle, FillRule, Op, Path, PathPaint, PathVerb, ShadowOp, Shape};
use mara_types::{Affine, Insets, IntRect, Point};

pub(crate) const FLATNESS: f64 = 0.012;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Pt(pub f64, pub f64);

impl Pt {
    fn mid(self, b: Self) -> Self {
        Self((self.0 + b.0) * 0.5, (self.1 + b.1) * 0.5)
    }

    fn near_line(self, a: Self, b: Self, tolerance: f64) -> bool {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (x, y) = (self.0 - a.0, self.1 - a.1);
        let d2 = dx * dx + dy * dy;
        let dot = x * dx + y * dy;
        let limit2 = tolerance * tolerance;
        if dot <= 0.0 {
            x * x + y * y <= limit2
        } else if dot >= d2 {
            (x - dx).powi(2) + (y - dy).powi(2) <= limit2
        } else {
            (x * dy - y * dx).powi(2) <= d2 * limit2
        }
    }

    fn finite(self) -> bool {
        self.0.is_finite() && self.1.is_finite()
    }
}

pub(crate) fn quad(a: Pt, b: Pt, c: Pt, tolerance: f64, depth: u8, add: &mut impl FnMut(Pt)) {
    if depth == 0 || b.near_line(a, c, tolerance) {
        add(c);
    } else {
        let ab = a.mid(b);
        let bc = b.mid(c);
        let mid = ab.mid(bc);
        quad(a, ab, mid, tolerance, depth - 1, add);
        quad(mid, bc, c, tolerance, depth - 1, add);
    }
}

pub(crate) fn cubic(points: [Pt; 4], tolerance: f64, depth: u8, add: &mut impl FnMut(Pt)) {
    let [a, b, c, d] = points;
    if depth == 0 || (b.near_line(a, d, tolerance) && c.near_line(a, d, tolerance)) {
        add(d);
    } else {
        let ab = a.mid(b);
        let bc = b.mid(c);
        let cd = c.mid(d);
        let abc = ab.mid(bc);
        let bcd = bc.mid(cd);
        let mid = abc.mid(bcd);
        cubic([a, ab, abc, mid], tolerance, depth - 1, add);
        cubic([mid, bcd, cd, d], tolerance, depth - 1, add);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Edge {
    pub(crate) from: Pt,
    pub(crate) to: Pt,
    slope: f64,
    pub(crate) winding: i32,
}

impl Edge {
    fn start(self) -> Pt {
        if self.winding >= 0 {
            self.from
        } else {
            self.to
        }
    }

    fn direction(self) -> Pt {
        let w = if self.winding >= 0 { 1.0 } else { -1.0 };
        Pt((self.to.0 - self.from.0) * w, (self.to.1 - self.from.1) * w)
    }

    pub(crate) fn x(self, y: f64) -> f64 {
        // Preserve the shared endpoints exactly at a vertex.
        if y == self.to.1 {
            self.to.0
        } else {
            self.from.0 + (y - self.from.1) * self.slope
        }
    }
}

#[derive(Default)]
struct Edges {
    edges: Vec<Edge>,
    contours: Vec<usize>,
}

impl Edges {
    fn line(&mut self, a: Pt, b: Pt) {
        if a == b {
            return;
        }
        let (from, to, winding) = if a.1 < b.1 {
            (a, b, 1)
        } else if a.1 > b.1 {
            (b, a, -1)
        } else {
            (a, b, 0)
        };
        let slope = if winding == 0 {
            0.0
        } else {
            (to.0 - from.0) / (to.1 - from.1)
        };
        self.edges.push(Edge {
            from,
            to,
            winding,
            slope,
        });
    }

    fn end_contour(&mut self) {
        if self.contours.last().copied().unwrap_or(0) < self.edges.len() {
            self.contours.push(self.edges.len());
        }
    }

    fn from_path(path: &Path, transform: Affine, rect: IntRect) -> Option<Self> {
        let [a, b, c, d, x, y] = transform.0.map(f64::from);
        let (x, y) = (x - f64::from(rect.x), y - f64::from(rect.y));
        let map = |p: Point| {
            let (px, py) = (f64::from(p.x), f64::from(p.y));
            let out = Pt(a * px + c * py + x, b * px + d * py + y);
            out.finite().then_some(out)
        };
        let mut edges = Self::default();
        let mut start = map(Point::new(0.0, 0.0))?;
        let mut last = start;
        // Bound recursion for coordinate magnitudes beyond any display.
        let depth = 18;
        for verb in path.verbs() {
            match *verb {
                PathVerb::MoveTo(p) => {
                    edges.line(last, start);
                    edges.end_contour();
                    start = map(p)?;
                    last = start;
                }
                PathVerb::LineTo(p) => {
                    let p = map(p)?;
                    edges.line(last, p);
                    last = p;
                }
                PathVerb::QuadTo(c, p) => {
                    let p = map(p)?;
                    quad(last, map(c)?, p, FLATNESS, depth, &mut |next| {
                        edges.line(last, next);
                        last = next;
                    });
                }
                PathVerb::CubicTo(a, b, p) => {
                    let p = map(p)?;
                    cubic([last, map(a)?, map(b)?, p], FLATNESS, depth, &mut |next| {
                        edges.line(last, next);
                        last = next;
                    });
                }
                PathVerb::Close => {
                    edges.line(last, start);
                    last = start;
                }
            }
        }
        edges.line(last, start);
        edges.end_contour();
        Some(edges)
    }
}

/// The edges of `path` as the sweep takes them.
#[cfg(test)]
pub(crate) fn test_edges(path: &Path, rect: IntRect) -> Vec<Edge> {
    let mut edges =
        Edges::from_path(path, Affine::IDENTITY, rect).map_or_else(Vec::new, |e| e.edges);
    edges.retain(|e| e.winding != 0);
    edges.sort_unstable_by(|a, b| a.from.1.total_cmp(&b.from.1));
    edges
}

/// Rasterizes a path fill into tightly packed A8 coverage for a device rectangle.
/// Open contours are closed for filling.
pub fn rasterize(path: &Path, rule: FillRule, transform: Affine, rect: IntRect) -> Option<Vec<u8>> {
    if rect.is_empty() {
        return None;
    }
    let edges = Edges::from_path(path, transform, rect)?;
    let (width, height) = (rect.width as usize, rect.height as usize);
    if path.hard_edges() {
        return Some(crate::hard::sample(edges.edges, rule, width, height));
    }
    if height <= 256
        && let Some(alpha) = convex_coverage(&edges, rule, width, height)
    {
        Some(alpha)
    } else {
        Some(sweep_or_sample(edges.edges, rule, width, height))
    }
}

/// Coverage of a filled or stroked path over `rect`, exactly as this renderer
/// draws it. The GPU tier uses it too, so that both show the same edges.
pub fn rasterize_paint(
    path: &Path,
    paint: &PathPaint,
    transform: Affine,
    rect: IntRect,
) -> Option<Vec<u8>> {
    match paint {
        PathPaint::Fill(rule) => rasterize(path, *rule, transform, rect),
        PathPaint::Stroke(stroke) => {
            let outline = crate::stroke::outline(path, stroke, transform)?;
            rasterize(&outline, FillRule::NonZero, transform, rect)
        }
    }
}

/// Coverage over `rect` of the dashes or dots of a border with these `widths`
/// (top, right, bottom, left) around `shape`.
pub fn rasterize_border_pattern(
    shape: Shape,
    widths: Insets,
    style: BorderStyle,
    transform: Affine,
    rect: IntRect,
) -> Option<Vec<u8>> {
    let width = [widths.top, widths.right, widths.bottom, widths.left].map(|v| v.max(0.0));
    let middle = crate::shape::Round::new(shape).inner(width.map(|v| v * 0.5));
    crate::border_pattern::mask(style, middle, width, transform, rect)
}

/// The dashes or dots of a border as a shape to fill, in the space of `shape` and fine enough
/// for `transform`.
pub fn border_pattern_outline(
    shape: Shape,
    widths: Insets,
    style: BorderStyle,
    transform: Affine,
) -> Path {
    let width = [widths.top, widths.right, widths.bottom, widths.left].map(|v| v.max(0.0));
    let middle = crate::shape::Round::new(shape).inner(width.map(|v| v * 0.5));
    crate::border_pattern::outline(style, middle, width, transform)
}

/// Whether the operations `after` an outer shadow paint its box opaquely.
pub fn under_box(shadow: &ShadowOp, after: &[Op], end: impl Fn(usize) -> usize) -> bool {
    crate::shadow_box::under_box(shadow, after, end)
}

/// The shape that cuts an outer shadow out, inside the box edge when `covered`.
pub fn occluder(shape: Shape, transform: Affine, covered: bool) -> Shape {
    crate::shadow_box::occluder(shape, transform, covered)
}

/// Whether a fill of `shape` under `transform` directly before `border` shares
/// the box's outer edge with it, so that the two are covered once.
pub fn shares_box(shape: Shape, transform: Affine, border: &BorderOp) -> bool {
    crate::border::shares_shape(shape, transform, border)
}

/// Classifies `tile` against a rounded shape clip (and optional fractional
/// layer bounds): `0` = empty, `1` = fully covered, `2` = may have partial rim.
pub fn shape_tile_kind(shape: Shape, edges: Option<mara_types::Rect>, tile: IntRect) -> u8 {
    use crate::shape::Round;
    use crate::storage::{bounds, point};
    if tile.is_empty() {
        return 0;
    }
    let round = Round::new(shape);
    let edge = edges.map(|r| Round::new(r.into()));
    let r = round.rect;
    let b = bounds(r);
    if tile.x >= b.right() || tile.right() <= b.x || tile.y >= b.bottom() || tile.bottom() <= b.y {
        return 0;
    }
    if let Some(e) = edge {
        let eb = bounds(e.rect);
        if tile.x >= eb.right()
            || tile.right() <= eb.x
            || tile.y >= eb.bottom()
            || tile.bottom() <= eb.y
        {
            return 0;
        }
    }
    let full = (tile.y..tile.bottom()).all(|y| {
        let (s0, s1) = round.solid_span(y);
        s0 <= tile.x
            && s1 >= tile.right()
            && edge.is_none_or(|e| {
                let (es0, es1) = e.solid_span(y);
                es0 <= tile.x && es1 >= tile.right()
            })
    });
    if full {
        return 1;
    }
    let core_l = r.x + round.rx[0].max(round.rx[3]);
    let core_r = r.right() - round.rx[1].max(round.rx[2]);
    let tx0 = tile.x as f32 + 0.5;
    let tx1 = (tile.right() - 1) as f32 + 0.5;
    if tx1 < core_l || tx0 > core_r {
        let empty = (tile.y..tile.bottom()).all(|y| {
            round.coverage(point(tile.x, y), Affine::IDENTITY) == 0.0
                && round.coverage(point(tile.right() - 1, y), Affine::IDENTITY) == 0.0
        });
        if empty {
            return 0;
        }
    }
    2
}

pub(crate) fn filled(winding: i32, rule: FillRule) -> bool {
    match rule {
        FillRule::NonZero => winding != 0,
        FillRule::EvenOdd => winding & 1 != 0,
    }
}

struct Convex<'a> {
    edges: &'a [Edge],
    orientation: i32,
    bounds: [f64; 4],
    outside: i32,
}

impl<'a> Convex<'a> {
    fn new(edges: &'a [Edge]) -> Option<Self> {
        if edges.len() < 3 {
            return None;
        }
        let mut orientation = 0;
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let last = edges.iter().rfind(|edge| edge.winding != 0)?;
        let mut winding = last.winding;
        let mut changes = 0;
        let mut prev = edges.last()?.direction();
        for edge in edges {
            let at = edge.start();
            bounds = [
                bounds[0].min(at.0),
                bounds[1].min(at.1),
                bounds[2].max(at.0),
                bounds[3].max(at.1),
            ];
            if edge.winding != 0 && edge.winding != winding {
                winding = edge.winding;
                changes += 1;
            }
            let next = edge.direction();
            let turn = prev.0 * next.1 - prev.1 * next.0;
            if turn != 0.0 {
                let sign = if turn > 0.0 { 1 } else { -1 };
                if orientation != 0 && sign != orientation {
                    return None;
                }
                orientation = sign;
            } else if prev.0 * next.0 + prev.1 * next.1 < 0.0 {
                return None;
            }
            prev = next;
        }
        // A contour with consistent turns and just two vertical extrema
        // visits its boundary once. A star or repeated polygon fails this.
        (orientation != 0 && changes == 2).then_some(Self {
            edges,
            orientation,
            bounds,
            outside: 0,
        })
    }

    fn contains(&self, inner: &Self) -> bool {
        let [l, t, r, b] = self.bounds;
        let [il, it, ir, ib] = inner.bounds;
        if l > il || t > it || r < ir || b < ib {
            return false;
        }
        inner.edges.iter().all(|edge| self.has_point(edge.start()))
    }

    fn has_point(&self, q: Pt) -> bool {
        let first = self.edges[0].start();
        let side = |a: Pt, b: Pt| {
            ((b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0)) * f64::from(self.orientation)
        };
        let mut lo = 1;
        let mut hi = self.edges.len() - 1;
        if side(first, self.edges[lo].start()) < 0.0 || side(first, self.edges[hi].start()) > 0.0 {
            return false;
        }
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if side(first, self.edges[mid].start()) >= 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        side(self.edges[lo].start(), self.edges[hi].start()) >= 0.0
    }
}

/// Disjoint or completely nested convex contours can resolve their fill
/// transitions once per contour, with no crossing events to process.
fn convex_coverage(edges: &Edges, rule: FillRule, width: usize, height: usize) -> Option<Vec<u8>> {
    // Contours are compared in pairs; a path of very many goes to the sweep.
    if edges.contours.len() > 256 {
        return None;
    }
    let mut start = 0;
    let mut contours = Vec::with_capacity(edges.contours.len());
    for &end in &edges.contours {
        contours.push(Convex::new(&edges.edges[start..end])?);
        start = end;
    }
    contours.sort_unstable_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
    for i in 0..contours.len() {
        let [_, t, r, b] = contours[i].bounds;
        for j in i + 1..contours.len() {
            let [jl, jt, _, jb] = contours[j].bounds;
            if jl >= r {
                break;
            }
            if jt >= b || jb <= t {
                continue;
            }
            if contours[i].contains(&contours[j]) {
                contours[j].outside += contours[i].orientation;
            } else if contours[j].contains(&contours[i]) {
                contours[i].outside += contours[j].orientation;
            } else {
                return None;
            }
        }
    }
    let mut alpha = vec![0; width * height];
    let mut band = Band::new(width, height);
    for start in (0..height).step_by(BAND_ROWS) {
        band.begin(start);
        let y0 = start as f64;
        let y1 = band.end as f64;
        for contour in &contours {
            if contour.bounds[1] >= y1 || contour.bounds[3] <= y0 {
                continue;
            }
            let outside = filled(contour.outside, rule);
            let inside = filled(contour.outside + contour.orientation, rule);
            let sign = (i8::from(outside) - i8::from(inside)) * contour.orientation as i8;
            if sign == 0 {
                continue;
            }
            for &edge in contour.edges {
                let from = edge.from.1.max(y0);
                let to = edge.to.1.min(y1);
                if from < to && edge.winding != 0 {
                    band.add(
                        Active {
                            edge,
                            x: 0.0,
                            weight: sign * edge.winding as i8,
                            since: from,
                        },
                        to,
                    );
                }
            }
        }
        band.finish(&mut alpha);
    }
    Some(alpha)
}

#[derive(Clone, Copy)]
struct Active {
    edge: Edge,
    x: f64,
    weight: i8,
    since: f64,
}

/// The exact sweep, unless the outline is so tangled that it would take far
/// longer than sampling it: each crossing is an event that visits every edge
/// around it, and a zigzag of a few thousand lines crosses itself millions of
/// times.
fn sweep_or_sample(mut edges: Vec<Edge>, rule: FillRule, width: usize, height: usize) -> Vec<u8> {
    let bottom = height as f64;
    edges.retain(|e| e.winding != 0 && e.from.1 < bottom && e.to.1 > 0.0);
    edges.sort_unstable_by(|a, b| a.from.1.total_cmp(&b.from.1));
    let budget = SWEEP_BUDGET + 64 * edges.len();
    sweep(&edges, rule, width, height, budget)
        .unwrap_or_else(|| crate::tangle::sample(&edges, rule, width, height))
}

/// Edge visits an ordinary drawing stays far below.
const SWEEP_BUDGET: usize = 4_000_000;

/// `edges` are sorted by their top. `None` once `budget` edge visits are used.
pub(crate) fn sweep(
    edges: &[Edge],
    rule: FillRule,
    width: usize,
    height: usize,
    mut budget: usize,
) -> Option<Vec<u8>> {
    let bottom = height as f64;
    let mut alpha = vec![0; width * height];
    let mut active: Vec<Active> = Vec::new();
    let mut edges = edges.iter().copied().peekable();
    let mut band = Band::new(width, height);
    let mut y = edges.peek().map_or(bottom, |e| e.from.1.max(0.0));
    while y < bottom {
        band.begin(y as usize);
        let limit = band.end as f64;
        while y < limit {
            active.retain(|a| {
                if a.edge.to.1 <= y {
                    band.add(*a, y);
                    false
                } else {
                    true
                }
            });
            while let Some(edge) = edges.next_if(|e| e.from.1 <= y) {
                active.push(Active {
                    x: 0.0,
                    edge,
                    weight: 0,
                    since: y,
                });
            }
            if active.is_empty() {
                y = edges.peek().map_or(bottom, |edge| edge.from.1);
                continue;
            }

            budget = budget.checked_sub(active.len())?;
            let mut end = limit;
            if let Some(edge) = edges.peek() {
                end = end.min(edge.from.1);
            }
            for a in &mut active {
                end = end.min(a.edge.to.1);
                a.x = a.edge.x(y);
            }
            order(&mut active);
            end = intersections(&active, y, end);

            let mut winding = 0_i32;
            let mut was_inside = false;
            for a in &mut active {
                winding += a.edge.winding;
                let inside = filled(winding, rule);
                let weight = i8::from(inside) - i8::from(was_inside);
                if weight != a.weight {
                    band.add(*a, y);
                    a.weight = weight;
                    a.since = y;
                }
                was_inside = inside;
            }
            y = end;
        }
        for a in &mut active {
            band.add(*a, y);
            a.since = y;
        }
        band.finish(&mut alpha);
    }
    Some(alpha)
}

// Intersections within numerical precision of the current event are ordered
// by slope, giving their order over the open interval after the event.
const COINCIDENT: f64 = 1e-9;

fn order(active: &mut [Active]) {
    active.sort_unstable_by(|a, b| a.x.total_cmp(&b.x));
    let mut start = 0;
    while start < active.len() {
        let mut stop = start + 1;
        while stop < active.len() && active[stop].x - active[start].x <= COINCIDENT {
            stop += 1;
        }
        if stop - start > 1 {
            active[start..stop].sort_unstable_by(|a, b| a.edge.slope.total_cmp(&b.edge.slope));
        }
        start = stop;
    }
}

fn intersections(active: &[Active], y: f64, mut end: f64) -> f64 {
    for pair in active.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let dv = a.edge.slope - b.edge.slope;
        let dx = b.x - a.x;
        if dv > 0.0 && dx > COINCIDENT {
            let at = y + dx / dv;
            if at > y {
                end = end.min(at);
            }
        }
    }
    end
}

const BAND_ROWS: usize = 16;

struct Band {
    width: usize,
    height: usize,
    start: usize,
    end: usize,
    delta: Vec<f32>,
    touched: [(usize, usize); BAND_ROWS],
}

impl Band {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            start: 0,
            end: 0,
            delta: vec![0.0; width * BAND_ROWS.min(height)],
            touched: [(width, 0); BAND_ROWS],
        }
    }

    fn begin(&mut self, start: usize) {
        self.start = start;
        self.end = (start + BAND_ROWS).min(self.height);
    }

    /// The signed boundary adds area to every pixel to its right. Store the
    /// horizontal differences so fully covered spans do not need per-edge
    /// writes. An unchanged winding transition is integrated only once.
    fn add(&mut self, a: Active, end: f64) {
        let mut y = a.since;
        if a.weight == 0 || y >= end {
            return;
        }
        let mut x = a.edge.x(y);
        while y < end {
            let row = y as usize - self.start;
            let next_y = (y.floor() + 1.0).min(end);
            let next_x = a.edge.x(next_y);
            let first = x.min(next_x).floor() as usize;
            if first < self.width {
                let last = (x.max(next_x).ceil() as usize).min(self.width - 1);
                let height = (next_y - y) * f64::from(a.weight);
                let offset = row * self.width;
                let mut previous = 0.0;
                for i in first..=last {
                    let integrated = right_area(x - i as f64, next_x - i as f64) * height;
                    self.delta[offset + i] += (integrated - previous) as f32;
                    previous = integrated;
                }
                let span = &mut self.touched[row];
                span.0 = span.0.min(first);
                span.1 = span.1.max(last + 1);
            }
            y = next_y;
            x = next_x;
        }
    }

    fn finish(&mut self, alpha: &mut [u8]) {
        for (row, touched) in self
            .touched
            .iter_mut()
            .enumerate()
            .take(self.end - self.start)
        {
            let (lo, hi) = *touched;
            if lo >= hi {
                continue;
            }
            let start = (self.start + row) * self.width;
            let offset = row * self.width;
            let mut total = 0.0;
            let out = alpha[start + lo..start + hi].chunks_mut(16);
            for (out, deltas) in out.zip(self.delta[offset + lo..offset + hi].chunks_mut(16)) {
                // Between edges nothing changes, so a run has one coverage.
                if deltas.iter().fold(0, |bits, d| bits | d.to_bits()) == 0 {
                    out.fill((total * 255.0 + 0.5) as u8);
                    continue;
                }
                for (dst, delta) in out.iter_mut().zip(deltas) {
                    total += *delta;
                    *dst = (total * 255.0 + 0.5) as u8;
                    *delta = 0.0;
                }
            }
            // The closing transition can lie on or beyond the right edge
            // of the requested mask. In that case the last run continues
            // to the end of the row.
            let tail = (total * 255.0 + 0.5) as u8;
            if tail != 0 {
                alpha[start + hi..start + self.width].fill(tail);
            }
            *touched = (self.width, 0);
        }
    }
}

/// The unit-width integral to the right of a moving edge, normalized in y.
fn right_area(a: f64, b: f64) -> f64 {
    let (a, b) = (1.0 - a.max(b), 1.0 - a.min(b));
    if a >= 1.0 {
        1.0
    } else if b <= 0.0 {
        0.0
    } else if a >= 0.0 && b <= 1.0 {
        (a + b) * 0.5
    } else {
        let lo = a.clamp(0.0, 1.0);
        let hi = b.clamp(0.0, 1.0);
        (((lo + hi) * 0.5) * (hi - lo) + (b - 1.0).max(0.0)) / (b - a)
    }
}
