//! Markers on lines, and areas filled with a pattern.

use super::cut::{cut_shape, tight_bounds};
use super::parse::{Level, Reader, append, inside, moved};
use super::style::{fit, parse_length, parse_number, parse_transform, parse_view_box};
use super::{SvgClip, SvgGroup, SvgIconError, SvgPaint, SvgShape};
use mara_scene::{Path, PathVerb};
use mara_types::{Affine, Point, Rect, Size};
use std::sync::Arc;

/// Markers and patterns lie in each other at most this deep.
const MAX_DEPTH: usize = 4;

/// A corner of a line, with the ways the line comes in and goes out.
#[derive(Clone, Copy, Debug)]
struct Corner {
    at: Point,
    into: Option<Point>,
    out: Option<Point>,
}

impl Corner {
    /// The way the line runs through it, in radians.
    fn angle(self) -> f32 {
        let angle = |way: Point| way.y.atan2(way.x);
        match (self.into.map(angle), self.out.map(angle)) {
            (Some(a), Some(b)) => {
                let turn = (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
                a + (turn - std::f32::consts::PI) * 0.5
            }
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => 0.0,
        }
    }
}

/// The first way that leads anywhere.
fn way(pairs: &[(Point, Point)]) -> Option<Point> {
    let mut ways = pairs.iter().map(|(a, b)| Point::new(b.x - a.x, b.y - a.y));
    ways.find(|way| way.x != 0.0 || way.y != 0.0)
}

fn corners(path: &Path) -> Vec<Corner> {
    let mut all: Vec<Corner> = Vec::new();
    let mut start = 0;
    for verb in path.verbs() {
        let from = all.last().map_or(Point::ZERO, |corner| corner.at);
        let (at, out, into) = match *verb {
            PathVerb::MoveTo(at) => {
                start = all.len();
                all.push(Corner {
                    at,
                    into: None,
                    out: None,
                });
                continue;
            }
            PathVerb::LineTo(p) => (p, way(&[(from, p)]), way(&[(from, p)])),
            PathVerb::QuadTo(c, p) => (p, way(&[(from, c), (from, p)]), way(&[(c, p), (from, p)])),
            PathVerb::CubicTo(a, b, p) => (
                p,
                way(&[(from, a), (from, b), (from, p)]),
                way(&[(b, p), (a, p), (from, p)]),
            ),
            PathVerb::Close => {
                let Some(first) = all.get(start).copied() else {
                    continue;
                };
                let home = way(&[(from, first.at)]);
                let into = home.or(all.last().and_then(|corner| corner.into));
                if let Some(first) = all.get_mut(start) {
                    first.into = into;
                }
                if home.is_none() {
                    // It is at its start already, and that corner is both.
                    if let Some(last) = all.last_mut() {
                        last.out = first.out;
                    }
                    continue;
                }
                (first.at, home, into)
            }
        };
        if let Some(last) = all.last_mut() {
            last.out = out;
        }
        let closes = matches!(verb, PathVerb::Close);
        let out = all.get(start).filter(|_| closes).and_then(|c| c.out);
        all.push(Corner { at, into, out });
    }
    all
}

impl Reader<'_> {
    pub(super) fn draw_markers(
        &mut self,
        path: &Path,
        fill: SvgPaint,
        level: &Level,
    ) -> Result<(), SvgIconError> {
        if self.depth >= MAX_DEPTH {
            return Ok(());
        }
        let corners = corners(path);
        let [start, mid, end] = level.style.markers;
        let last = corners.len().saturating_sub(1);
        for (i, corner) in corners.into_iter().enumerate() {
            if let Some(at) = start.filter(|_| i == 0) {
                self.draw_marker(at, corner, true, fill, level)?;
            }
            if let Some(at) = mid.filter(|_| i > 0 && i < last) {
                self.draw_marker(at, corner, false, fill, level)?;
            }
            if let Some(at) = end.filter(|_| i == last) {
                self.draw_marker(at, corner, false, fill, level)?;
            }
        }
        Ok(())
    }

    fn draw_marker(
        &mut self,
        at: usize,
        corner: Corner,
        first: bool,
        fill: SvgPaint,
        level: &Level,
    ) -> Result<(), SvgIconError> {
        let document = self.document;
        let Some(node) = document.node(at).filter(|_| self.repeat(1)) else {
            return Ok(());
        };
        let number = |name| node.attr(name).and_then(parse_number);
        let (width, height) = (
            number("markerWidth").unwrap_or(3.0),
            number("markerHeight").unwrap_or(3.0),
        );
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        let angle = match node.attr("orient").map(str::trim) {
            Some("auto") => corner.angle(),
            Some("auto-start-reverse") if first => corner.angle() + std::f32::consts::PI,
            Some("auto-start-reverse") => corner.angle(),
            Some(fixed) => {
                let fixed = fixed.strip_suffix("deg").unwrap_or(fixed);
                parse_number(fixed).unwrap_or(0.0).to_radians()
            }
            None => 0.0,
        };
        let size = match node.attr("markerUnits").map(str::trim) {
            Some("userSpaceOnUse") => 1.0,
            _ => level.style.stroke_props.width,
        };
        if size <= 0.0 {
            return Ok(());
        }
        let anchor = Point::new(number("refX").unwrap_or(0.0), number("refY").unwrap_or(0.0));
        let anchor = match node.attr("viewBox").and_then(parse_view_box) {
            Some(b) => {
                let aspect = node.attr("preserveAspectRatio");
                fit(b, width, height, aspect).transform_point(anchor)
            }
            None => anchor,
        };
        let to = level.to
            * Affine::translate(corner.at.x, corner.at.y)
            * Affine::rotate(angle)
            * Affine::scale(size, size);
        let style = self.style_at(at, Some((fill, level.style.stroke)));
        self.area(
            at,
            to,
            Rect::new(-anchor.x, -anchor.y, width, height),
            &style,
        )
    }

    /// Fills `path` with the pattern at `at`. Nothing is drawn if it would take too many tiles.
    pub(super) fn fill_pattern(
        &mut self,
        at: usize,
        path: &Path,
        level: &Level,
    ) -> Result<(), SvgIconError> {
        let document = self.document;
        let (Some(node), Some(bounds)) = (document.node(at), tight_bounds(path)) else {
            return Ok(());
        };
        if self.depth >= MAX_DEPTH {
            return Ok(());
        }
        let of_shape = |name: &str, otherwise: bool| match node.attr(name).map(str::trim) {
            Some("objectBoundingBox") => true,
            Some("userSpaceOnUse") => false,
            _ => otherwise,
        };
        let fractions = of_shape("patternUnits", true);
        let side = |name: &str, whole: f32, shape: f32| {
            let value = node.attr(name).unwrap_or("0");
            if fractions {
                parse_length(value, 1.0).unwrap_or(0.0) * shape
            } else {
                parse_length(value, whole).unwrap_or(0.0)
            }
        };
        let whole = level.viewport;
        let mut tile = Rect::new(
            side("x", whole.width, bounds.width),
            side("y", whole.height, bounds.height),
            side("width", whole.width, bounds.width),
            side("height", whole.height, bounds.height),
        );
        if fractions {
            tile = tile.translate(Point::new(bounds.x, bounds.y));
        }
        let own = node.attr("patternTransform").and_then(parse_transform);
        let own = own.unwrap_or(Affine::IDENTITY);
        let Some(back) = own
            .inverse()
            .filter(|_| tile.width > 0.0 && tile.height > 0.0)
        else {
            return Ok(());
        };
        // The tiles that can show.
        let shown = back.transform_rect(bounds);
        let run = |from: f32, to: f32, start: f32, step: f32| {
            let first = ((from - start) / step + 1e-4).floor();
            let last = ((to - start) / step - 1e-4).ceil();
            (first, (last - first).max(0.0) as usize)
        };
        let (left, across) = run(shown.x, shown.right(), tile.x, tile.width);
        let (top, down) = run(shown.y, shown.bottom(), tile.y, tile.height);

        let to = level.to * own;
        let (content, viewport) = match node.attr("viewBox").and_then(parse_view_box) {
            Some(b) => {
                let aspect = node.attr("preserveAspectRatio");
                let fitted = fit(b, tile.width, tile.height, aspect);
                let place = Affine::translate(tile.x, tile.y) * fitted;
                (place, Size::new(b.width, b.height))
            }
            None if of_shape("patternContentUnits", false) => (
                Affine::translate(bounds.x, bounds.y) * Affine::scale(bounds.width, bounds.height),
                Size::new(1.0, 1.0),
            ),
            None => (Affine::IDENTITY, whole),
        };

        let clip = SvgClip {
            path: Arc::new(moved(path, level.to)),
            rule: level.style.fill_rule,
        };
        let group = self.open_group(level.style.fill_opacity, Some(clip));
        let (first, first_group) = (self.shapes.len(), self.groups.len());
        let inner = Level {
            end: node.end,
            style: self.style_at(at, None),
            to: to * content,
            viewport,
            group: None,
        };
        self.depth += 1;
        let read = self.walk(at + 1, inner);
        self.depth -= 1;
        read?;

        let shapes = self.shapes.split_off(first);
        let groups = self.groups.split_off(first_group);
        let (shapes, groups) = if inside(&shapes, to, tile) {
            (shapes, groups)
        } else {
            let cut = shapes.iter().flat_map(|shape| cut_shape(shape, to, tile));
            // Each shape has become two.
            let groups = groups.into_iter().map(|group| SvgGroup {
                shapes: group.shapes.start * 2 - first..group.shapes.end * 2 - first,
                ..group
            });
            (cut.collect(), groups.collect::<Vec<_>>())
        };
        let points: usize = shapes.iter().map(|shape| shape.path.verbs().len()).sum();
        let tiles = across.saturating_mul(down);
        if tiles > 0 && self.repeat(tiles.saturating_mul(points + shapes.len())) {
            let [a, b, c, d, _, _] = to.0;
            let places: Vec<Affine> = (0..down)
                .flat_map(|j| (0..across).map(move |i| (i as f32, j as f32)))
                .map(|(i, j)| ((left + i) * tile.width, (top + j) * tile.height))
                .map(|(x, y)| Affine::translate(a * x + c * y, b * x + d * y))
                .collect();
            // The tiles do not overlap, so each shape can be drawn in all of them at once.
            self.groups.extend(groups.into_iter().map(|group| SvgGroup {
                clip: group.clip.map(|clip| SvgClip {
                    path: Arc::new(spread(&clip.path, &places)),
                    ..clip
                }),
                ..group
            }));
            self.shapes.extend(shapes.iter().map(|shape| SvgShape {
                path: Arc::new(spread(&shape.path, &places)),
                ..shape.clone()
            }));
        }
        self.close_group(group);
        Ok(())
    }
}

/// `path` in all of the `places`.
fn spread(path: &Path, places: &[Affine]) -> Path {
    let mut out = Path::new();
    for place in places {
        append(&mut out, path, *place);
    }
    out.set_hard_edges(path.hard_edges());
    out
}
