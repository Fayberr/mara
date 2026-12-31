//! Decoration geometry is resolved after shaping and keeps its phase in layout coordinates.

use crate::TextOptions;
use crate::options::{DecorationStyle, TextDecoration};
use crate::outline::{GlyphShape, OutlineCache};
use crate::paint::PaintRun;
use crate::shape::Ink;
use crate::source::{BOX_CHAR, BoxMap, Cuts, Source};
use mara_scene::{GlyphRun, Op, Path, PathOp, PathPaint, PathVerb, RectOp, Shape};
use mara_types::{Color, Point, Rect};
use std::ops::Range;
use std::sync::Arc;

const MAX_REPEATS: f32 = 4096.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Underline,
    Overline,
    Strikethrough,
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
    pub fn bounds(&self) -> Rect {
        let thick = self.thickness;
        let y = self.baseline + self.top;
        let (top, height) = match self.spec.style {
            DecorationStyle::Double => (y, 3.0 * thick),
            DecorationStyle::Wavy => (y - thick, 3.0 * thick),
            _ => (y, thick),
        };
        Rect::new(self.x0, top, self.x1 - self.x0, height).outset(1.0)
    }

    pub fn draw(&self, origin: Point, snap: bool, mut emit: impl FnMut(Op)) {
        let round = |v: f32| if snap { (v + 0.5_f32).floor() } else { v };
        let baseline = round(origin.y + self.baseline);
        let y = baseline + round(self.top);
        let t = self.thickness;
        let start = round(origin.x + self.x0);
        let end = round(origin.x + self.x1);
        let mut x = start;
        let mut pattern = Path::new();
        let mut shape = |shape| emit(Op::Rect(RectOp::new(shape, self.color)));
        for gap in self.gaps.iter().chain(std::iter::once(&(self.x1..self.x1))) {
            let stop = round(origin.x + gap.start).min(end);
            if stop > x {
                match self.spec.style {
                    DecorationStyle::Solid | DecorationStyle::Double => {
                        shape(Shape::rect(Rect::new(x, y, stop - x, t)));
                        if self.spec.style == DecorationStyle::Double {
                            shape(Shape::rect(Rect::new(x, y + t * 2.0, stop - x, t)));
                        }
                    }
                    DecorationStyle::Dotted => {
                        let step = (t * 2.5).max((end - start) / MAX_REPEATS);
                        let mut dot = start + ((x - start) / step).ceil() * step;
                        for _ in 0..=MAX_REPEATS as u32 {
                            if dot + t > stop {
                                break;
                            }
                            shape(Shape::rounded(Rect::new(dot, y, t, t), t * 0.5));
                            dot += step;
                        }
                    }
                    DecorationStyle::Dashed => {
                        let step = (t * 5.0).max((end - start) / MAX_REPEATS);
                        let mut dash = start + ((x - start) / step).floor() * step;
                        for _ in 0..=MAX_REPEATS as u32 {
                            if dash >= stop {
                                break;
                            }
                            let a = dash.max(x);
                            let b = (dash + step * 0.6).min(stop);
                            if b > a {
                                shape(Shape::rect(Rect::new(a, y, b - a, t)));
                            }
                            dash += step;
                        }
                    }
                    DecorationStyle::Wavy => {
                        let period = (t * 5.0).max((end - start) / MAX_REPEATS);
                        wave(&mut pattern, start, x..stop, y, t, period);
                    }
                    DecorationStyle::None => {}
                }
            }
            x = x.max(round(origin.x + gap.end));
        }
        if !pattern.is_empty() {
            emit(Op::Path(PathOp::new(
                Arc::new(pattern),
                PathPaint::Fill(Default::default()),
                self.color,
            )));
        }
    }

    pub fn skips_ink(&self) -> bool {
        self.kind == Kind::Underline && self.spec.skip_ink
    }

    pub fn avoid_ink(
        &mut self,
        runs: &[PaintRun],
        cache: &mut OutlineCache,
        fonts: &crate::fonts::FontRegistry,
    ) {
        let bounds = self.bounds();
        let band = Rect::from_ltrb(
            bounds.x,
            bounds.y + 0.75,
            bounds.right(),
            bounds.bottom() - 0.75,
        );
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
                    let pad = self.thickness.clamp(1.0, 3.0) * 0.65;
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

fn wave(path: &mut Path, start: f32, range: Range<f32>, y: f32, t: f32, period: f32) {
    let count = ((range.end - range.start) / (period / 12.0)).ceil() as u32;
    let point = |i, bottom| {
        let x = range.start + (range.end - range.start) * i as f32 / count as f32;
        let phase = (x - start) * std::f32::consts::TAU / period;
        Point::new(x, y + t * (phase.sin() + bottom))
    };
    path.move_to(point(0, 0.0));
    for i in 1..=count {
        path.line_to(point(i, 0.0));
    }
    for i in (0..=count).rev() {
        path.line_to(point(i, 1.0));
    }
    path.close();
}

pub(crate) struct DecorationSource<'a> {
    pub source: &'a Source,
    pub base: Option<&'a TextOptions>,
    pub cuts: &'a Cuts,
    pub map: &'a BoxMap,
    pub scale: f32,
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
            let metrics = run.font_metrics();
            let size = run.font_size();
            let baselines: Vec<_> = line
                .items()
                .filter_map(|item| match item {
                    parley::PositionedLayoutItem::GlyphRun(g) if g.run().index() == run.index() => {
                        Some((g.style_index(), g.baseline()))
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
                let span = self.source.style_at_ref(full_index);
                let mut specs = self.base.map_or([None; 3], TextOptions::decorations);
                if let Some(span) = span {
                    for (n, flag) in [(0, span.underline), (2, span.strikethrough)] {
                        if let Some(on) = flag {
                            specs[n] = Some(if on {
                                TextDecoration::default()
                            } else {
                                TextDecoration::new(DecorationStyle::None)
                            });
                        }
                    }
                    if let Some(options) = &span.options {
                        for (base, local) in specs.iter_mut().zip(options.decorations()) {
                            *base = local.or(*base);
                        }
                    }
                }
                let ink = cluster.style().brush;
                let baseline = baselines
                    .iter()
                    .find(|(i, _)| *i == cluster.style_index())
                    .map_or(m.baseline, |(_, baseline)| *baseline);
                for (n, (spec, kind)) in specs
                    .into_iter()
                    .zip([Kind::Underline, Kind::Overline, Kind::Strikethrough])
                    .enumerate()
                {
                    let Some(spec) = spec.filter(|s| s.style != DecorationStyle::None) else {
                        continue;
                    };
                    let (offset, thickness) = match n {
                        0 => (-metrics.underline_offset, metrics.underline_size),
                        1 => (-metrics.ascent, metrics.underline_size),
                        _ => (-metrics.strikethrough_offset, metrics.strikethrough_size),
                    };
                    let d = Decoration {
                        kind,
                        x0,
                        x1,
                        baseline,
                        top: spec
                            .offset
                            .filter(|v| v.is_finite())
                            .map_or(offset, |v| (v * self.scale).clamp(-1.0e6, 1.0e6)),
                        thickness: spec
                            .thickness
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .map_or(
                                if thickness > 0.0 {
                                    thickness
                                } else {
                                    size / 14.0
                                },
                                |v| v * self.scale,
                            )
                            .round()
                            .clamp(1.0, 4096.0),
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
        assert_eq!(a.translate(Point::new(11.0, 8.0)), b);
    }
}
