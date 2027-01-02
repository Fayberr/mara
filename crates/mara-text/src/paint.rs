//! Collects glyph runs, decorations, boxes and line boxes once, so painting is a cheap copy.

use crate::decoration::{Decoration, DecorationSource, Kind};
use crate::fonts::FontRegistry;
use crate::frame::Frame;
use crate::outline::OutlineCache;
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
#[derive(Clone, Debug)]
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

/// How long the lists of a [`PaintList`] were after a line.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Added {
    tints: usize,
    runs: usize,
    decorations: usize,
    missing: usize,
    boxes: usize,
}

/// What to look out for while collecting styled text.
#[derive(Default)]
pub(crate) struct Note<'a> {
    /// Some text is raised or lowered, so its extent is wanted.
    pub raised: bool,
    /// Gets what the lists hold after each line.
    pub added: Option<&'a mut Vec<Added>>,
    /// Leads from the shaped text to the one that was passed in, if they can differ.
    #[cfg(feature = "pdf")]
    pub words: Option<crate::recorded::Words<'a>>,
}

#[derive(Debug, Default)]
pub(crate) struct PaintList {
    pub tints: Vec<Tint>,
    pub runs: Vec<PaintRun>,
    pub decorations: Vec<Decoration>,
    /// Glyph extent for raised or lowered text that can reach past a tight line box.
    pub shifted_bounds: Rect,
    pub missing: Vec<MissingBox>,
    /// Inline boxes in physical pixels.
    pub boxes: Vec<(u64, Rect)>,
}

impl PaintList {
    pub fn collect<const STYLED: bool>(
        layout: &ParleyLayout,
        visible: usize,
        text: &str,
        fonts: &mut FontRegistry,
        decoration: Option<DecorationSource<'_>>,
        outlines: &mut Option<Box<OutlineCache>>,
        note: Note<'_>,
    ) -> Self {
        let Note {
            raised,
            mut added,
            #[cfg(feature = "pdf")]
            words,
        } = note;
        let mut list = Self::default();
        for line in layout.lines().take(visible) {
            let line_range = line.text_range();
            let (left, right) = if STYLED {
                let m = line.metrics();
                // Where the line's ink can be, without the whitespace hanging off its end.
                let left = m.offset + m.inline_min_coord;
                let hanging = m.hanging_advance;
                if layout.is_rtl() {
                    (left + hanging, left + m.advance)
                } else {
                    (left, left + m.advance - hanging)
                }
            } else {
                (0.0, 0.0)
            };
            let first_decoration = list.decorations.len();
            let first_run = list.runs.len();
            let first_tint = list.tints.len();
            #[cfg(feature = "pdf")]
            let mut taken = crate::recorded::Taken::default();
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        if STYLED && raised {
                            let metrics = run.run().font_metrics();
                            let overhang = run.run().font_size() * 0.25 + 2.0;
                            let region = Rect::new(
                                run.offset(),
                                run.baseline() - metrics.ascent,
                                run.advance(),
                                metrics.ascent + metrics.descent,
                            )
                            .outset(overhang);
                            list.shifted_bounds = list.shifted_bounds.union(region);
                        }
                        if STYLED {
                            list.tint(&run, left, right, first_tint);
                        }
                        #[cfg(feature = "pdf")]
                        if let Some(recording) = &mut fonts.recording {
                            let run = crate::recorded::words(&run, text, words, &mut taken);
                            recording.pending = Some(run);
                        }
                        list.push_run(&run, text, &line_range, fonts);
                        #[cfg(feature = "pdf")]
                        if let Some(recording) = &mut fonts.recording {
                            // A run without glyphs did not take it.
                            recording.pending = None;
                        }
                    }
                    PositionedLayoutItem::InlineBox(b) => {
                        list.boxes
                            .push((b.id, Rect::new(b.x, b.y, b.width, b.height)));
                    }
                }
            }
            if STYLED && let Some(source) = &decoration {
                source.line(&line, left, right, &mut list.decorations);
                for d in &mut list.decorations[first_decoration..] {
                    if d.skips_ink() {
                        d.avoid_ink(
                            &list.runs[first_run..],
                            outlines.get_or_insert_default(),
                            fonts,
                        );
                    }
                }
            }
            if STYLED && let Some(added) = &mut added {
                added.push(list.added());
            }
        }
        list.runs.shrink_to_fit();
        list
    }

    fn added(&self) -> Added {
        Added {
            tints: self.tints.len(),
            runs: self.runs.len(),
            decorations: self.decorations.len(),
            missing: self.missing.len(),
            boxes: self.boxes.len(),
        }
    }

    /// Moves what each line added to where the line shows.
    pub fn reframe(&mut self, frame: &Frame, added: &[Added]) {
        let mut from = Added::default();
        let mut bounds = Rect::default();
        for (line, to) in added.iter().enumerate() {
            let by = frame.shift(line);
            for t in &mut self.tints[from.tints..to.tints] {
                (t.x0, t.x1, t.baseline) = (t.x0 + by.x, t.x1 + by.x, t.baseline + by.y);
            }
            for run in &mut self.runs[from.runs..to.runs] {
                run.baseline += by.y;
                for g in run.glyphs.iter_mut().filter(|_| by.x != 0.0) {
                    *g = Glyph::new(g.id, g.x + by.x, g.y);
                }
            }
            for d in &mut self.decorations[from.decorations..to.decorations] {
                d.move_by(by);
            }
            for m in &mut self.missing[from.missing..to.missing] {
                (m.x, m.baseline) = (m.x + by.x, m.baseline + by.y);
            }
            for (_, rect) in &mut self.boxes[from.boxes..to.boxes] {
                *rect = rect.translate(by);
            }
            if self.shifted_bounds != Rect::default() {
                // Which line it came from is not known, so it may be any.
                bounds = bounds.union(self.shifted_bounds.translate(by));
            }
            from = *to;
        }
        self.shifted_bounds = bounds;
    }

    pub(crate) fn append_shifted(&mut self, paint: &Self, by: Point) {
        self.runs.extend(paint.runs.iter().cloned().map(|mut run| {
            run.baseline += by.y;
            for glyph in &mut run.glyphs {
                glyph.x += by.x;
            }
            run
        }));
        self.missing
            .extend(paint.missing.iter().map(|missing| MissingBox {
                x: missing.x + by.x,
                baseline: missing.baseline + by.y,
                ..*missing
            }));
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
        // Growing leaves room for nearly as many again, and layouts are kept.
        glyphs.shrink_to_fit();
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
        self.decorate_scene(false, origin, snap, out);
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
        self.decorate_scene(true, origin, snap, out);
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

    fn decorate_scene(&self, strike: bool, origin: Point, snap: bool, out: &mut Out<'_>) {
        for d in self
            .decorations
            .iter()
            .filter(|d| (d.kind == Kind::Strikethrough) == strike)
        {
            d.draw(origin, snap, |op| out.push(op, SpanPaint::of(d.group)));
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
