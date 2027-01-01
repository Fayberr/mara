//! Decoration geometry is resolved after shaping and keeps its phase in layout coordinates.

use crate::TextOptions;
use crate::options::{DecorationStyle, TextDecoration};
use crate::outline::{GlyphShape, OutlineCache};
use crate::paint::PaintRun;
use crate::shape::Ink;
use crate::source::{BOX_CHAR, BoxMap, Cuts, Mark, Source};
use mara_scene::{GlyphRun, Op, Path, PathOp, PathPaint, PathVerb, RectOp, Shape, Stroke};
use mara_types::{Color, Point, Rect};
use std::ops::Range;
use std::sync::Arc;

const MAX_REPEATS: f32 = 4096.0;
/// The most room left beside glyph ink, in pixels.
const MAX_CLEARANCE: f32 = 13.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Underline,
    Overline,
    Strikethrough,
    Emphasis(SignShape),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SignShape {
    Dot,
    Circle,
    Sesame,
}

#[derive(Debug)]
pub(crate) struct Decoration {
    pub kind: Kind,
    pub group: u8,
    pub color: Color,
    x0: f32,
    x1: f32,
    baseline: f32,
    top: f32,
    thickness: f32,
    spec: TextDecoration,
    gaps: Vec<Range<f32>>,
}

impl Decoration {
    pub fn emphasis(shape: SignShape, group: u8, color: Color, center: Point, radius: f32) -> Self {
        Self {
            kind: Kind::Emphasis(shape),
            group,
            color,
            x0: center.x - radius,
            x1: center.x + radius,
            baseline: center.y,
            top: -radius,
            thickness: radius * 2.0,
            spec: TextDecoration::default(),
            gaps: Vec::new(),
        }
    }

    pub fn bounds(&self) -> Rect {
        let thick = self.thickness;
        let y = self.baseline + self.top;
        let (top, bottom) = match self.spec.style {
            DecorationStyle::Double => {
                let second = y + self.second_line();
                (y.min(second), y.max(second) + thick)
            }
            DecorationStyle::Wavy => {
                let middle = y + self.wave_middle();
                let reach = Wave::new(thick).height + thick;
                (middle - reach, middle + reach)
            }
            _ => (y, y + thick),
        };
        Rect::from_ltrb(self.x0, top, self.x1, bottom).outset(1.0)
    }

    /// Where the second line of a double decoration starts, away from the glyphs.
    fn second_line(&self) -> f32 {
        match self.kind {
            Kind::Overline => -(self.thickness + 1.0),
            _ => self.thickness + 1.0,
        }
    }

    /// The middle of the wave below the top of a straight line. The wave under or over
    /// the text moves away from it, the one through it stays centered. The half pixel is
    /// what browsers add.
    fn wave_middle(&self) -> f32 {
        match self.kind {
            Kind::Strikethrough => self.thickness * 0.5,
            _ => self.second_line(),
        }
    }

    /// Runs on under a hyphen that joins the line's text at `from` and takes `advance`.
    pub fn cover(&mut self, from: f32, advance: f32, rtl: bool) {
        if rtl && (self.x0 - from).abs() < 0.5 {
            self.x0 -= advance;
        } else if !rtl && (self.x1 - from).abs() < 0.5 {
            self.x1 += advance;
        }
    }

    pub fn move_by(&mut self, by: Point) {
        self.x0 += by.x;
        self.x1 += by.x;
        self.baseline += by.y;
        for gap in &mut self.gaps {
            *gap = gap.start + by.x..gap.end + by.x;
        }
    }

    /// Whether it belongs to a line between two heights.
    pub fn is_on(&self, line: &Range<f32>) -> bool {
        line.contains(&self.baseline)
    }

    pub fn draw(&self, origin: Point, snap: bool, mut emit: impl FnMut(Op)) {
        let round = |v: f32| if snap { (v + 0.5_f32).floor() } else { v };
        let y = round(origin.y + self.baseline) + round(self.top);
        let t = self.thickness;
        let start = round(origin.x + self.x0);
        let end = round(origin.x + self.x1);
        if let Kind::Emphasis(shape) = self.kind {
            let r = t / 2.0;
            let center = Point::new(
                origin.x + (self.x0 + self.x1) * 0.5,
                origin.y + self.baseline,
            );
            let fill = PathPaint::Fill(Default::default());
            let (path, paint) = match shape {
                SignShape::Dot => (Path::circle(center, r), fill),
                SignShape::Circle => (
                    Path::circle(center, r * 0.88),
                    PathPaint::Stroke(Stroke::new(r * 0.24)),
                ),
                SignShape::Sesame => {
                    let p = |x: f32, y: f32| Point::new(center.x + r * x, center.y + r * y);
                    let mut path = Path::new();
                    path.move_to(p(0.65, -1.0))
                        .cubic_to(p(0.91, -0.5), p(0.3, 0.88), p(-0.15, 0.97))
                        .cubic_to(p(-1.16, 1.21), p(-0.95, 0.09), p(0.65, -1.0))
                        .close();
                    (path, fill)
                }
            };
            emit(Op::Path(PathOp::new(path, paint, self.color)));
            return;
        }
        let pattern = match self.spec.style {
            // Small dots keep whole pixel steps, so that all of them are equally sharp.
            DecorationStyle::Dotted if t <= 3.0 => {
                Some((t, (t * 2.0).max((end - start) / MAX_REPEATS)))
            }
            DecorationStyle::Dotted => Some(repeat(end - start, t, t)),
            DecorationStyle::Dashed if t >= 3.0 => Some(repeat(end - start, t * 2.0, t)),
            DecorationStyle::Dashed => Some(repeat(end - start, t * 3.0, t * 2.0)),
            _ => None,
        };
        let mut x = start;
        let mut waves = Path::new();
        let mut shape = |shape| emit(Op::Rect(RectOp::new(shape, self.color)));
        for gap in self.gaps.iter().chain(std::iter::once(&(self.x1..self.x1))) {
            let stop = round(origin.x + gap.start).min(end);
            if stop > x {
                match (self.spec.style, pattern) {
                    (DecorationStyle::Wavy, _) => {
                        let wave = Wave::new(t);
                        wave.add(&mut waves, start, x..stop, y + self.wave_middle());
                    }
                    (style, Some((mark, step))) => {
                        // Larger dots are round, smaller ones would blur.
                        let round = style == DecorationStyle::Dotted && t > 3.0;
                        let mut at = start + ((x - start) / step).floor() * step;
                        while at < stop {
                            let (a, b) = (at.max(x), (at + mark).min(stop));
                            if round && b - a > mark - 0.01 {
                                shape(Shape::rounded(Rect::new(at, y, mark, t), t * 0.5));
                            } else if !round && b > a {
                                shape(Shape::rect(Rect::new(a, y, b - a, t)));
                            }
                            at += step;
                        }
                    }
                    (style, None) => {
                        shape(Shape::rect(Rect::new(x, y, stop - x, t)));
                        if style == DecorationStyle::Double {
                            let y = y + self.second_line();
                            shape(Shape::rect(Rect::new(x, y, stop - x, t)));
                        }
                    }
                }
            }
            x = x.max(round(origin.x + gap.end));
        }
        if !waves.is_empty() {
            emit(Op::Path(PathOp::new(
                Arc::new(waves),
                PathPaint::Fill(Default::default()),
                self.color,
            )));
        }
    }

    pub fn skips_ink(&self) -> bool {
        self.kind != Kind::Strikethrough && self.spec.skip_ink
    }

    pub fn avoid_ink(
        &mut self,
        runs: &[PaintRun],
        cache: &mut OutlineCache,
        fonts: &crate::fonts::FontRegistry,
    ) {
        let band = self.bounds().outset(-1.0);
        for run in runs {
            let Some(font) = fonts.get(run.font) else {
                continue;
            };
            let mut placed = GlyphRun::new(run.font, run.size, run.color, []);
            placed.coords = run.coords.clone();
            placed.skew = run.skew;
            placed.embolden = run.embolden;
            for glyph in &run.glyphs {
                if glyph.x > self.x1 + run.size || glyph.x < self.x0 - run.size {
                    continue;
                }
                let GlyphShape::Path(path) = cache.shape(font, &placed, glyph.id) else {
                    continue;
                };
                let Some(bounds) = path.bounds() else {
                    continue;
                };
                let at = Point::new(glyph.x, run.baseline + glyph.y);
                if bounds.translate(at).intersect(band).is_some()
                    && let Some(ink) = outline_strip(&path, band.y - at.y..band.bottom() - at.y)
                {
                    let pad = self.thickness.min(MAX_CLEARANCE);
                    let a = (at.x + ink.start - pad).max(self.x0);
                    let b = (at.x + ink.end + pad).min(self.x1);
                    if b > a {
                        self.gaps.push(a..b);
                    }
                }
            }
        }
        self.gaps
            .sort_unstable_by(|a, b| a.start.total_cmp(&b.start));
    }
}

/// Extent of the outline within the stroke band, including only the part of a
/// descender that reaches the underline. Bounding the whole glyph loses the
/// bar beside descenders with wide bowls.
fn outline_strip(path: &Path, band: Range<f32>) -> Option<Range<f32>> {
    let mix = |a: Point, b: Point, t: f32| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    let mut line = |a: Point, b: Point| {
        let dy = b.y - a.y;
        let (lo, hi) = if dy.abs() <= f32::EPSILON {
            if a.y < band.start || a.y > band.end {
                return;
            }
            (0.0, 1.0)
        } else {
            let from = (band.start - a.y) / dy;
            let to = (band.end - a.y) / dy;
            (from.min(to).max(0.0), from.max(to).min(1.0))
        };
        if hi >= lo {
            let a_x = mix(a, b, lo).x;
            let b_x = mix(a, b, hi).x;
            left = left.min(a_x.min(b_x));
            right = right.max(a_x.max(b_x));
        }
    };
    let mut start = Point::ZERO;
    let mut from = start;
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => {
                start = p;
                from = p;
            }
            PathVerb::LineTo(p) => {
                line(from, p);
                from = p;
            }
            PathVerb::Close => {
                line(from, start);
                from = start;
            }
            PathVerb::QuadTo(c, p) => {
                let mut previous = from;
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let next = mix(mix(from, c, t), mix(c, p, t), t);
                    line(previous, next);
                    previous = next;
                }
                from = p;
            }
            PathVerb::CubicTo(c, d, p) => {
                let mut previous = from;
                for i in 1..=16 {
                    let t = i as f32 / 16.0;
                    let middle = mix(c, d, t);
                    let next = mix(
                        mix(mix(from, c, t), middle, t),
                        mix(middle, mix(d, p, t), t),
                        t,
                    );
                    line(previous, next);
                    previous = next;
                }
                from = p;
            }
        }
    }
    (right >= left).then_some(left..right)
}

/// Fits a pattern of marks and gaps to a line so that it starts and ends with a mark.
/// Returns the length of a mark and the distance between two of them.
fn repeat(length: f32, mark: f32, gap: f32) -> (f32, f32) {
    let least = ((length + gap) / (mark + gap)).floor();
    let gap_of = |marks: f32| (length - marks * mark) / (marks - 1.0);
    let (wide, tight) = (gap_of(least), gap_of(least + 1.0));
    let best = if least < 2.0 {
        gap
    } else if tight <= 0.0 || (wide - gap).abs() < (tight - gap).abs() {
        wide
    } else {
        tight
    };
    (mark, (mark + best).max(length / MAX_REPEATS))
}

struct Wave {
    thickness: f32,
    period: f32,
    height: f32,
}

impl Wave {
    /// The proportions browsers use: whole pixel periods that grow with the thickness.
    fn new(thickness: f32) -> Self {
        let control = 0.5 + (3.0 * thickness + 0.5).round();
        Self {
            thickness,
            period: 1.0 + 2.0 * (2.0 * thickness + 0.5).round(),
            // The highest point of a cubic with both control points at this distance.
            height: control * 0.288_675,
        }
    }

    /// Adds the band between two parallel curves, both on the normals of the wave,
    /// with straight ends.
    fn add(&self, path: &mut Path, start: f32, range: Range<f32>, y: f32) {
        let period = self.period.max((range.end - range.start) / MAX_REPEATS);
        let count = ((range.end - range.start) / (period / 12.0))
            .ceil()
            .max(1.0) as u32;
        let turn = std::f32::consts::TAU / period;
        let point = |i, side: f32| {
            let x = range.start + (range.end - range.start) * i as f32 / count as f32;
            let (sin, cos) = ((x - start) * turn).sin_cos();
            let slope = self.height * turn * cos;
            let out = side * self.thickness * 0.5 / (1.0 + slope * slope).sqrt();
            let x = (x - slope * out).clamp(range.start, range.end);
            Point::new(x, y + self.height * sin + out)
        };
        path.move_to(point(0, -1.0));
        for i in 1..=count {
            path.line_to(point(i, -1.0));
        }
        for i in (0..=count).rev() {
            path.line_to(point(i, 1.0));
        }
        path.close();
    }
}

pub(crate) struct DecorationSource<'a> {
    pub source: &'a Source,
    pub base: Option<&'a TextOptions>,
    pub cuts: &'a Cuts,
    pub mark: Mark<'a>,
    pub map: &'a BoxMap,
    pub scale: f32,
    /// Font size of the paragraph in physical pixels.
    pub size: f32,
    /// Ascent of the paragraph's font in physical pixels.
    pub ascent: f32,
}

impl DecorationSource<'_> {
    pub fn line(
        &self,
        line: &parley::Line<'_, Ink>,
        left: f32,
        right: f32,
        out: &mut Vec<Decoration>,
    ) {
        let first = out.len();
        let m = line.metrics();
        let mut x = m.offset + m.inline_min_coord;
        for run in line.runs() {
            let baselines: Vec<_> = line
                .items()
                .filter_map(|item| match item {
                    parley::PositionedLayoutItem::GlyphRun(g) if g.run().index() == run.index() => {
                        Some((g.style_index(), (g.baseline(), g.span_metrics().ascent)))
                    }
                    _ => None,
                })
                .collect();
            for cluster in run.visual_clusters() {
                let x0 = x.max(left);
                x += cluster.advance();
                let x1 = x.min(right);
                if x1 <= x0 {
                    continue;
                }
                let full_index = self
                    .map
                    .untransform(self.cuts.paint_index(cluster.text_range().start));
                if self.source.text[self
                    .source
                    .text
                    .floor_char_boundary(full_index.min(self.source.text.len()))..]
                    .starts_with(BOX_CHAR)
                {
                    continue;
                }
                let marked;
                let mut span = self.source.style_at_ref(full_index);
                if self.mark.style.is_some() && self.cuts.in_mark(cluster.text_range().start) {
                    marked = self.mark.over(span.cloned().unwrap_or_default());
                    span = Some(&marked);
                }
                let mut specs = self.base.map_or([None; 3], TextOptions::decorations);
                let mut own = [false; 3];
                if let Some(span) = span {
                    for (n, flag) in [(0, span.underline), (2, span.strikethrough)] {
                        if let Some(on) = flag {
                            own[n] = true;
                            specs[n] = Some(if on {
                                TextDecoration::default()
                            } else {
                                TextDecoration::new(DecorationStyle::None)
                            });
                        }
                    }
                    if let Some(options) = &span.options {
                        for (n, local) in options.decorations().into_iter().enumerate() {
                            own[n] |= local.is_some();
                            specs[n] = local.or(specs[n]);
                        }
                    }
                }
                let ink = cluster.style().brush;
                let (baseline, ascent) = baselines
                    .iter()
                    .find(|(i, _)| *i == cluster.style_index())
                    .map_or((m.baseline, self.ascent), |(_, place)| *place);
                let raised = self.base.is_some_and(|o| o.baseline.is_some());
                for (n, (spec, kind)) in specs
                    .into_iter()
                    .zip([Kind::Underline, Kind::Overline, Kind::Strikethrough])
                    .enumerate()
                {
                    let Some(spec) = spec.filter(|s| s.style != DecorationStyle::None) else {
                        continue;
                    };
                    // A line that belongs to the paragraph runs straight on past larger, smaller
                    // and raised spans. Its place comes from the text size as in browsers, since
                    // the values in font files vary and some fonts have none.
                    let (baseline, ascent, size) = if own[n] || raised {
                        (baseline, ascent, run.font_size())
                    } else {
                        (m.baseline, self.ascent, self.size)
                    };
                    let thickness = spec
                        .thickness
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .map_or((size * 0.1).max(1.0), |v| (v * self.scale).round())
                        .clamp(1.0, 4096.0);
                    let top = match kind {
                        Kind::Underline => (thickness * 0.5).ceil(),
                        Kind::Overline => -ascent - thickness.floor(),
                        Kind::Strikethrough => -ascent / 3.0 - thickness * 0.5,
                        Kind::Emphasis(_) => continue,
                    };
                    let d = Decoration {
                        kind,
                        x0,
                        x1,
                        baseline,
                        top: spec
                            .offset
                            .filter(|v| v.is_finite())
                            .map_or(top, |v| (v * self.scale).clamp(-1.0e6, 1.0e6)),
                        thickness: thickness.floor(),
                        group: if spec.color.is_some() {
                            crate::shape::OWN_COLOR
                        } else {
                            ink.group
                        },
                        color: spec.color.unwrap_or(ink.color),
                        spec,
                        gaps: Vec::new(),
                    };
                    if let Some(last) = out[first..].iter_mut().rev().take(3).find(|last| {
                        last.kind == d.kind
                            && last.spec == d.spec
                            && last.group == d.group
                            && last.color == d.color
                            && last.baseline == d.baseline
                            && last.top == d.top
                            && last.thickness == d.thickness
                            && (last.x1 - d.x0).abs() < 0.01
                    }) {
                        last.x1 = d.x1;
                    } else {
                        out.push(d);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, RichText, SpanStyle, TextStyle, TextSystem};
    use mara_scene::Scene;

    #[test]
    fn decoration_reuses_shapes_and_joins_spans() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let plain = RichText::from("jump gap");
        let style = TextStyle::default();
        let c = Constraints::default();
        let first = system.layout(&plain, &style, c);
        let mut rich = plain.clone();
        let s = SpanStyle {
            underline: Some(true),
            ..SpanStyle::default()
        };
        rich = rich.with_span(0..4, s.clone()).with_span(4..8, s);
        let decorated = system.relayout(first, &rich, &style, c);
        assert_eq!(system.shaped_count(), 1);
        let crate::layout::Repr::One(data) = decorated.0 else {
            unreachable!()
        };
        assert_eq!(data.paint.decorations.len(), 1);
        assert!(!data.paint.decorations[0].gaps.is_empty());
    }

    #[test]
    fn rtl_wrapping_keeps_one_continuous_line_per_visual_line() {
        let font = include_bytes!("../../../assets/test-fonts/NotoSansHebrew-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let mut rich = RichText::from("שלום עולם שלום עולם");
        let style = TextStyle {
            family: "Noto Sans Hebrew".into(),
            ..TextStyle::default()
        };
        let span = SpanStyle {
            options: Some(Arc::new(TextOptions {
                underline: Some(TextDecoration::new(DecorationStyle::Solid).skip_ink(false)),
                ..Default::default()
            })),
            ..SpanStyle::default()
        };
        let split = rich.text.find(' ').expect("a word break");
        let end = rich.text.len();
        rich = rich
            .with_span(0..split, span.clone())
            .with_span(split..end, span);
        let layout = system.layout(&rich, &style, Constraints::width(70.0));
        assert!(layout.is_rtl() && layout.lines().len() > 1);
        let crate::layout::Repr::One(data) = layout.0 else {
            unreachable!()
        };
        assert_eq!(data.lines.len(), data.paint.decorations.len());
        for (line, decoration) in data.lines.iter().zip(&data.paint.decorations) {
            assert!(decoration.x0 >= 0.0 && decoration.x1 <= 70.01);
            assert!((decoration.x1 - decoration.x0 - line.width).abs() < 0.01);
        }
    }

    #[test]
    fn waves_keep_their_phase_on_whole_pixel_scroll() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let style = TextStyle {
            options: Some(Arc::new(TextOptions {
                underline: Some(TextDecoration::new(DecorationStyle::Wavy).offset(40.0)),
                ..TextOptions::default()
            })),
            ..TextStyle::default()
        };
        let layout = system.layout(&"jump gap".into(), &style, Constraints::default());
        assert!(layout.ink_overflow_bounds().y > layout.size().height);
        let bounds_at = |x, y| {
            let mut scene = Scene::new((100, 100), Color::WHITE);
            layout.paint(Point::new(x, y), &mut scene);
            scene
                .ops()
                .iter()
                .find_map(|op| match op {
                    Op::Path(path) => path.path.bounds(),
                    _ => None,
                })
                .expect("wave")
        };
        let a = bounds_at(0.0, 0.0);
        let b = bounds_at(11.0, 8.0);
        let a = a.translate(Point::new(11.0, 8.0));
        for (a, b) in [
            (a.x, b.x),
            (a.y, b.y),
            (a.right(), b.right()),
            (a.bottom(), b.bottom()),
        ] {
            assert!((a - b).abs() < 0.001, "{a} and {b}");
        }
    }

    #[test]
    fn a_line_under_the_paragraph_runs_straight_past_other_sizes() {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        let mut system = TextSystem::with_fonts_only(vec![font.to_vec()]);
        let line = || {
            Some(Arc::new(TextOptions {
                underline: Some(TextDecoration::new(DecorationStyle::Solid)),
                ..Default::default()
            }))
        };
        let large = SpanStyle {
            size: Some(40.0),
            ..Default::default()
        };
        let raised = SpanStyle {
            options: Some(Arc::new(TextOptions {
                baseline: Some(crate::TextBaseline::Superscript),
                ..Default::default()
            })),
            ..Default::default()
        };
        let rich = RichText::from("one two three")
            .with_span(4..7, large.clone())
            .with_span(8..13, raised);
        let whole = TextStyle {
            options: line(),
            ..Default::default()
        };
        let mut lines = |rich: &RichText, style: &TextStyle| {
            let layout = system.layout(rich, style, Constraints::default());
            let crate::layout::Repr::One(data) = layout.0 else {
                unreachable!()
            };
            let lines = &data.paint.decorations;
            lines.iter().map(|d| d.thickness).collect::<Vec<_>>()
        };
        assert_eq!(lines(&rich, &whole), [1.0]);
        // A span with a line of its own gets one that fits its size.
        let own = SpanStyle {
            options: line(),
            ..large
        };
        let rich = RichText::from("one two").with_span(4..7, own);
        assert_eq!(lines(&rich, &TextStyle::default()), [4.0]);
    }
}
