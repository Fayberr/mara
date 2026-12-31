//! Collects glyph runs, decorations, boxes and line boxes once, so painting is a cheap copy.

use crate::fonts::FontRegistry;
use crate::shape::{Ink, OWN_COLOR, ParleyLayout};
use mara_scene::{FontId, Glyph, GlyphRun, Op, RectOp, Scene};
use mara_types::{Color, Point, Rect};
use parley::{GlyphRun as ParleyRun, PositionedLayoutItem};
use std::num::NonZeroU8;
use std::ops::Range;
use std::sync::Arc;

/// Where an operation of [`TextLayout::paint_marked`](crate::TextLayout::paint_marked) comes
/// from, which tells a caller how it may repaint it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanPaint {
    /// The tint behind a span.
    Tint,
    /// Text in the color of the whole paragraph.
    Base,
    /// Text of a span that chose its own color.
    Own,
    /// Text of a span with a [`paint_group`](crate::SpanStyle::paint_group).
    Group(NonZeroU8),
}

impl SpanPaint {
    fn of(group: u8) -> Self {
        match NonZeroU8::new(group) {
            None => Self::Base,
            Some(_) if group == OWN_COLOR => Self::Own,
            Some(group) => Self::Group(group),
        }
    }
}

/// Appends to the scene, and notes where each operation came from if that is wanted.
struct Out<'a> {
    scene: &'a mut Scene,
    marks: Option<&'a mut Vec<SpanPaint>>,
}

impl Out<'_> {
    fn push(&mut self, op: Op, mark: SpanPaint) {
        self.scene.push(op);
        if let Some(marks) = &mut self.marks {
            marks.push(mark);
        }
    }
}

/// Glyphs relative to the layout origin horizontally and to their baseline vertically.
#[derive(Debug)]
pub(crate) struct PaintRun {
    pub group: u8,
    pub font: FontId,
    pub size: f32,
    pub color: Color,
    pub coords: Arc<[i16]>,
    pub skew: f32,
    pub embolden: bool,
    pub baseline: f32,
    pub glyphs: Vec<Glyph>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DecorKind {
    Underline,
    Strikethrough,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decor {
    pub group: u8,
    pub kind: DecorKind,
    pub x0: f32,
    pub x1: f32,
    pub baseline: f32,
    /// Top edge below the baseline.
    pub top: f32,
    pub thickness: f32,
    pub font_size: f32,
    pub color: Color,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MissingBox {
    pub group: u8,
    pub x: f32,
    pub baseline: f32,
    pub advance: f32,
    pub font_size: f32,
    pub color: Color,
}

/// The tint behind a stretch of one line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tint {
    pub x0: f32,
    pub x1: f32,
    pub baseline: f32,
    /// Above and below the baseline.
    pub ascent: f32,
    pub descent: f32,
    pub color: Color,
}

#[derive(Debug, Default)]
pub(crate) struct PaintList {
    pub tints: Vec<Tint>,
    pub runs: Vec<PaintRun>,
    pub decorations: Vec<Decor>,
    pub missing: Vec<MissingBox>,
    /// Inline boxes in physical pixels.
    pub boxes: Vec<(u64, Rect)>,
}

impl PaintList {
    pub fn collect(
        layout: &ParleyLayout,
        visible: usize,
        text: &str,
        fonts: &mut FontRegistry,
    ) -> Self {
        let mut list = Self::default();
        for line in layout.lines().take(visible) {
            let m = line.metrics();
            let line_range = line.text_range();
            // Where the line's ink can be, without the whitespace hanging off its end.
            let left = m.offset + m.inline_min_coord;
            let hanging = m.hanging_advance;
            let (left, right) = if layout.is_rtl() {
                (left + hanging, left + m.advance)
            } else {
                (left, left + m.advance - hanging)
            };
            let first_decoration = list.decorations.len();
            let first_tint = list.tints.len();
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        list.tint(&run, left, right, first_tint);
                        list.decorate(&run, left, right, first_decoration);
                        list.push_run(&run, text, &line_range, fonts);
                    }
                    PositionedLayoutItem::InlineBox(b) => {
                        list.boxes
                            .push((b.id, Rect::new(b.x, b.y, b.width, b.height)));
                    }
                }
            }
        }
        list
    }

    fn push_run(
        &mut self,
        glyph_run: &ParleyRun<'_, Ink>,
        text: &str,
        line_range: &Range<usize>,
        fonts: &mut FontRegistry,
    ) {
        let run = glyph_run.run();
        let baseline = glyph_run.baseline();
        let size = run.font_size();
        let color = glyph_run.style().brush.color;
        let mut glyphs = Vec::new();
        let mut saw_missing = false;
        for g in glyph_run.positioned_glyphs() {
            if g.id == 0 {
                saw_missing = true;
                self.missing.push(MissingBox {
                    group: glyph_run.style().brush.group,
                    x: g.x,
                    baseline,
                    advance: g.advance,
                    font_size: size,
                    color,
                });
            } else {
                glyphs.push(Glyph::new(g.id, g.x, g.y - baseline));
            }
        }
        if saw_missing {
            warn_missing_chars(glyph_run, text, line_range);
        }
        if glyphs.is_empty() {
            return;
        }
        let synthesis = run.synthesis();
        self.runs.push(PaintRun {
            group: glyph_run.style().brush.group,
            font: fonts.id(run.font()),
            size,
            color,
            coords: run
                .normalized_coords()
                .iter()
                .map(|c| c.to_bits())
                .collect(),
            skew: synthesis
                .skew()
                .map_or(0.0, |degrees| degrees.to_radians().tan()),
            embolden: synthesis.embolden(),
            baseline,
            glyphs,
        });
    }

    fn tint(&mut self, glyph_run: &ParleyRun<'_, Ink>, left: f32, right: f32, first: usize) {
        let Some(color) = glyph_run.style().brush.background else {
            return;
        };
        let x0 = glyph_run.offset().max(left);
        let x1 = (glyph_run.offset() + glyph_run.advance()).min(right);
        if x1 <= x0 {
            return;
        }
        let metrics = glyph_run.run().font_metrics();
        let (ascent, descent) = (metrics.ascent, metrics.descent);
        // Runs that touch, as when a fallback font takes over, make one tint.
        let joined = self
            .tints
            .iter_mut()
            .skip(first)
            .find(|t| t.color == color && (t.x1 - x0).abs() < 0.5);
        match joined {
            Some(t) => {
                t.x1 = x1;
                t.ascent = t.ascent.max(ascent);
                t.descent = t.descent.max(descent);
            }
            None => self.tints.push(Tint {
                x0,
                x1,
                baseline: glyph_run.baseline(),
                ascent,
                descent,
                color,
            }),
        }
    }

    fn decorate(&mut self, glyph_run: &ParleyRun<'_, Ink>, left: f32, right: f32, first: usize) {
        let style = glyph_run.style();
        let metrics = glyph_run.run().font_metrics();
        let size = glyph_run.run().font_size();
        let x0 = glyph_run.offset().max(left);
        let x1 = (glyph_run.offset() + glyph_run.advance()).min(right);
        if x1 <= x0 {
            return;
        }
        let decorations = [
            (
                DecorKind::Underline,
                &style.underline,
                metrics.underline_offset,
                metrics.underline_size,
            ),
            (
                DecorKind::Strikethrough,
                &style.strikethrough,
                metrics.strikethrough_offset,
                metrics.strikethrough_size,
            ),
        ];
        for (kind, decoration, offset, thickness) in decorations {
            let Some(decoration) = decoration else {
                continue;
            };
            // Parley measures offsets upwards from the baseline.
            let offset = decoration.offset.unwrap_or(offset);
            let thickness = decoration.size.unwrap_or(thickness);
            // Fonts without the metrics still get a visible line.
            let (top, thickness) = if thickness > 0.0 {
                (-offset, thickness)
            } else if kind == DecorKind::Underline {
                (size * 0.1, size / 14.0)
            } else {
                (-size * 0.3, size / 14.0)
            };
            let color = decoration.brush.color;
            let group = decoration.brush.group;
            // A fallback font inside a decorated word must not make the line jump.
            let joined = self.decorations.iter_mut().skip(first).find(|d| {
                d.kind == kind
                    && d.color == color
                    && d.group == group
                    && d.font_size == size
                    && (d.x1 - x0).abs() < 0.5
            });
            match joined {
                Some(previous) => previous.x1 = x1,
                None => self.decorations.push(Decor {
                    group,
                    kind,
                    x0,
                    x1,
                    baseline: glyph_run.baseline(),
                    top,
                    thickness,
                    font_size: size,
                    color,
                }),
            }
        }
    }

    /// The tints, which go under everything else. `corner` is their radius in pixels.
    pub fn paint_tints(
        &self,
        origin: Point,
        snap: bool,
        corner: f32,
        out: &mut Scene,
        mut marks: Option<&mut Vec<SpanPaint>>,
    ) {
        for t in &self.tints {
            let baseline = snapped(origin.y + t.baseline, snap);
            let x0 = snapped(origin.x + t.x0, snap);
            let x1 = snapped(origin.x + t.x1, snap);
            let top = baseline - snapped(t.ascent, snap);
            let height = snapped(t.ascent, snap) + snapped(t.descent, snap);
            let rect = Rect::new(x0, top, x1 - x0, height);
            let shape = mara_scene::Shape::rounded(rect, corner.min(rect.width / 2.0));
            out.push(Op::Rect(RectOp::new(shape, t.color)));
            if let Some(marks) = &mut marks {
                marks.push(SpanPaint::Tint);
            }
        }
    }

    /// Appends ops with the layout's origin at `origin`, in physical pixels. With `snap`,
    /// baselines and decoration edges land on whole pixels; horizontal glyph positions
    /// always stay fractional.
    pub fn paint(
        &self,
        origin: Point,
        snap: bool,
        scene: &mut Scene,
        marks: Option<&mut Vec<SpanPaint>>,
    ) {
        let out = &mut Out { scene, marks };
        self.decorate_scene(DecorKind::Underline, origin, snap, out);
        for run in &self.runs {
            let baseline = snapped(origin.y + run.baseline, snap);
            let glyphs: Arc<[Glyph]> = run
                .glyphs
                .iter()
                .map(|g| Glyph::new(g.id, origin.x + g.x, baseline + g.y))
                .collect();
            let mut scene_run = GlyphRun::new(run.font, run.size, run.color, glyphs);
            scene_run.coords = run.coords.clone();
            scene_run.skew = run.skew;
            scene_run.embolden = run.embolden;
            out.push(Op::Glyphs(scene_run), SpanPaint::of(run.group));
        }
        self.paint_missing(origin, snap, out);
        self.decorate_scene(DecorKind::Strikethrough, origin, snap, out);
    }

    fn paint_missing(&self, origin: Point, snap: bool, out: &mut Out<'_>) {
        for m in &self.missing {
            let stroke = (m.font_size / 14.0).round().max(1.0);
            let pad = (m.font_size * 0.08).max(1.0);
            let width = (m.advance - pad * 2.0).max(m.font_size * 0.45);
            let height = (m.font_size * 0.72).max(stroke * 3.0);
            let x = snapped(origin.x + m.x + pad, snap);
            let y = snapped(origin.y + m.baseline - height, snap);
            let edges = [
                Rect::new(x, y, width, stroke),
                Rect::new(x, y + height - stroke, width, stroke),
                Rect::new(x, y + stroke, stroke, (height - stroke * 2.0).max(0.0)),
                Rect::new(
                    x + width - stroke,
                    y + stroke,
                    stroke,
                    (height - stroke * 2.0).max(0.0),
                ),
            ];
            for rect in edges {
                if rect.width > 0.0 && rect.height > 0.0 {
                    let op = RectOp::new(mara_scene::Shape::rect(rect), m.color);
                    out.push(Op::Rect(op), SpanPaint::of(m.group));
                }
            }
        }
    }

    fn decorate_scene(&self, kind: DecorKind, origin: Point, snap: bool, out: &mut Out<'_>) {
        for d in self.decorations.iter().filter(|d| d.kind == kind) {
            let baseline = snapped(origin.y + d.baseline, snap);
            let x0 = snapped(origin.x + d.x0, snap);
            let x1 = snapped(origin.x + d.x1, snap);
            let top = baseline + snapped(d.top, snap);
            let rect = Rect::new(x0, top, x1 - x0, d.thickness.round().max(1.0));
            let op = RectOp::new(mara_scene::Shape::rect(rect), d.color);
            out.push(Op::Rect(op), SpanPaint::of(d.group));
        }
    }
}

/// Halves go up also below zero, so text does not change when it moves by whole pixels.
fn snapped(value: f32, snap: bool) -> f32 {
    if snap { (value + 0.5).floor() } else { value }
}

#[cfg(debug_assertions)]
fn warn_missing_chars(glyph_run: &ParleyRun<'_, Ink>, text: &str, line_range: &Range<usize>) {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};

    static WARNED: OnceLock<Mutex<HashSet<char>>> = OnceLock::new();
    let warned = WARNED.get_or_init(|| Mutex::new(HashSet::new()));
    for cluster in glyph_run.run().visual_clusters() {
        let range = cluster.text_range();
        if range.end <= line_range.start || range.start >= line_range.end {
            continue;
        }
        if !cluster.glyphs().any(|g| g.id == 0) {
            continue;
        }
        let Some(slice) = text.get(range) else {
            continue;
        };
        if let Ok(mut seen) = warned.lock() {
            for ch in slice.chars() {
                if !ch.is_control() && seen.insert(ch) {
                    eprintln!("mara-text: missing glyph for U+{:04X} ({ch:?})", ch as u32);
                }
            }
        }
    }
}

#[cfg(not(debug_assertions))]
fn warn_missing_chars(_glyph_run: &ParleyRun<'_, Ink>, _text: &str, _line_range: &Range<usize>) {}
