//! What a text node draws: the selection band, then the glyphs, with their fill, outline and
//! shadows, and again in a readable color where a selection needs it.

use super::brush::brush_for;
use super::fragment::{Geometry, blend_over, contrast_ratio};
use super::geom::snap_rect;
use crate::style::{Background, Inherited, Shadow, TextStroke};
use crate::text::{TextLayout, TextSystem};
use mara_scene::{
    Brush, Clip, Filter, Glyph, GlyphRun, GradientStop, Layer, LineCap, LineJoin, LinearGradient,
    Mask, MaskMode, Op, Path, PathOp, PathPaint, PathVerb, RectOp, Scene, Shape, Stroke,
};
use mara_text::{GlyphShape, SpanPaint, TextEnding};
use mara_types::{Color, Point, Rect, Size};
use std::num::NonZeroU8;
use std::sync::Arc;

pub(super) struct TextPaint<'a> {
    pub system: &'a mut TextSystem,
    pub layout: TextLayout,
    pub inherited: &'a Inherited,
    pub geometry: Geometry,
    /// The fills of spans, by paint group, counted from 1.
    pub span_fills: &'a [Background],
}

impl TextPaint<'_> {
    pub fn build(mut self, selected: Option<(usize, usize)>, ops: &mut Vec<Op>) {
        let s = self.geometry.scale;
        let content = self.geometry.content;
        let inherited = self.inherited;
        let selection = inherited.look.selection_color();
        let mut snapped_selection: Vec<Rect> = Vec::new();
        // Behind the glyphs. An element copied as a whole is covered instead, after its
        // children. An inline child of a selected paragraph already sits on the
        // paragraph's continuous band.
        if !self.geometry.covered_by_text
            && let Some((from, to)) = selected
        {
            for area in selection_bands(&self.layout, from..to, content.origin(), s) {
                ops.push(Op::Rect(RectOp::new(Shape::rect(area), selection)));
                snapped_selection.push(area);
            }
        }
        let origin = Point::new(content.x * s, content.y * s);
        let drawn = if inherited.look.styles_text() || !self.span_fills.is_empty() {
            Drawn::Styled(self.style(origin))
        } else {
            let mut scene = Scene::new((0, 0), Color::TRANSPARENT);
            if self.geometry.snap {
                self.layout.paint(origin, &mut scene);
            } else {
                self.layout.paint_unsnapped(origin, &mut scene);
            }
            Drawn::Plain(scene)
        };
        // Selected text has to stay readable on the highlight.
        let readable = self.geometry.selection_surface.map(|surface| Readable {
            on: blend_over(selection, surface),
            instead: inherited.look.selection_text(),
        });
        let bands = self.fades(origin);
        if self.geometry.covered_by_text {
            faded(&bands, ops, |ops| drawn.emit(readable.as_ref(), ops));
            return;
        }
        faded(&bands, ops, |ops| drawn.emit(None, ops));
        // When any selected glyph run falls below 4.5:1 on the composited selection
        // highlight, repaint that slice with `selection_text` inside an exact clip.
        if !snapped_selection.is_empty()
            && let Some(readable) = readable
            && drawn.any_low(&readable)
        {
            for area in snapped_selection {
                let mut layer = Layer::new(area);
                layer.clip = Some(Clip::Shape(Shape::rect(area)));
                ops.push(Op::PushLayer(layer));
                ops.push(Op::Rect(RectOp::new(Shape::rect(area), readable.on)));
                faded(&bands, ops, |ops| drawn.emit(Some(&readable), ops));
                ops.push(Op::PopLayer);
            }
        }
    }

    /// The rows the text is drawn in when cut lines fade out, from top to bottom.
    fn fades(&self, origin: Point) -> Vec<Row> {
        let ending = self.inherited.text.options.as_ref();
        let Some(TextEnding::Fade(width)) = ending.and_then(|o| o.ending.as_ref()) else {
            return Vec::new();
        };
        let cut = self.layout.cut_lines();
        if cut.is_empty() || width.is_nan() || *width <= 0.0 {
            return Vec::new();
        }
        let s = self.geometry.scale;
        let content = self.geometry.content;
        let size = self.inherited.text.size;
        // Letters and shadows may reach past the lines.
        let shadows = self.inherited.look.shadows.iter().flat_map(|l| l.0.iter());
        let reach = shadows.fold(size, |reach, sh| {
            let far = sh.offset.x.abs().max(sh.offset.y.abs());
            reach.max(size + far + 1.5 * sh.blur.max(0.0))
        });
        let block = Size::new(
            content.width.max(self.layout.size().width),
            self.layout.size().height,
        );
        let area = whole(
            Rect::new(origin.x, origin.y, block.width * s, block.height * s).outset(reach * s),
        );
        let rtl = self.layout.is_rtl();
        let lines = self.layout.lines();
        // Where a line fades from, and to nothing.
        let fade = |n: usize| {
            let line = &lines[n];
            // A full line fades to the edge of its room, whatever letter came last.
            let (left, right) = (line.x, line.x + line.width);
            let (start, end) = self.layout.line_room(n).unwrap_or((0.0, content.width));
            let (edge, by) = if rtl {
                (if left - start < size { start } else { left }, *width)
            } else {
                (if end - right < size { end } else { right }, -*width)
            };
            let at = |x: f32| origin.x + x * s;
            (at(edge + by), at(edge))
        };
        if self.layout.has_columns() {
            return beside(area, &cut, fade, |n| {
                let line = &lines[n];
                let (left, right) = self.layout.line_room(n).unwrap_or((0.0, content.width));
                Rect::from_ltrb(
                    (origin.x + left * s).floor(),
                    (origin.y + line.top * s).round(),
                    (origin.x + right * s).ceil(),
                    (origin.y + (line.top + line.height) * s).round(),
                )
            });
        }
        let mut rows: Vec<Row> = Vec::new();
        for (n, line) in lines.iter().enumerate() {
            let fade = cut.contains(&n).then(|| fade(n));
            let top = (origin.y + line.top * s).round();
            match rows.last_mut() {
                Some(row) if row.fade == fade => {}
                last => {
                    let top = if last.is_none() { area.y } else { top };
                    if let Some(row) = last {
                        row.area.height = top - row.area.y;
                    }
                    let height = area.bottom() - top;
                    rows.push(Row {
                        area: Rect::new(area.x, top, area.width, height),
                        fade,
                    });
                }
            }
        }
        rows
    }

    /// Gives every operation of the layout its fill, and makes the outlines and shadows.
    fn style(&mut self, origin: Point) -> Styled {
        let s = self.geometry.scale;
        let snap = self.geometry.snap;
        let mut scene = Scene::new((0, 0), Color::TRANSPARENT);
        let mut marks = Vec::new();
        self.layout
            .paint_marked(origin, snap, &mut scene, &mut marks);
        let mut ops = scene.into_ops();
        // Outlines are made from the glyph positions that will be drawn.
        if snap {
            super::ops::quantize(&mut ops);
        }
        let look = &self.inherited.look;
        // Gradients and pictures fit the element's padding box.
        let element = self.geometry.rect.inset(self.geometry.border);
        let content = self.geometry.content.origin();
        let mut fills: Vec<(NonZeroU8, Brush)> = Vec::new();
        let base = look.fill.as_ref().map(|f| brush_for(f, element, s));
        let stroke = look
            .stroke
            .as_ref()
            .filter(|stroke| stroke.width > 0.0 && stroke.width.is_finite());
        let outline = stroke.map(|stroke| (stroke, brush_for(&stroke.paint, element, s)));
        let mut items = Vec::with_capacity(ops.len());
        for (mut op, mark) in ops.into_iter().zip(marks) {
            let fill = match mark {
                SpanPaint::Tint => {
                    items.push(Item::tint(op));
                    continue;
                }
                SpanPaint::Own => None,
                SpanPaint::Base => base.clone(),
                SpanPaint::Group(group) => match fills.iter().find(|(g, _)| *g == group) {
                    Some((_, brush)) => Some(brush.clone()),
                    None => {
                        let span = self.span_fills.get(usize::from(group.get() - 1));
                        let brush = span.zip(self.layout.group_rect(group)).map(|(fill, r)| {
                            let r = snap_rect(r.translate(content), s);
                            brush_for(fill, r, s)
                        });
                        let brush = brush.or_else(|| base.clone());
                        if let Some(brush) = &brush {
                            fills.push((group, brush.clone()));
                        }
                        brush
                    }
                },
            };
            if let Some(fill) = fill {
                match &mut op {
                    Op::Glyphs(run) => run.brush = fill,
                    Op::Rect(rect) => rect.brush = fill,
                    Op::Path(path) => path.brush = fill,
                    _ => {}
                }
            }
            let mut item = Item::new(op);
            if let Op::Glyphs(run) = &item.op {
                if let Some((stroke, brush)) = &outline {
                    item.stroke = self.outline(run, stroke, brush);
                }
                item.color = look.shadows.is_some()
                    && run
                        .glyphs
                        .iter()
                        .any(|g| matches!(self.system.glyph_shape(run, g.id), GlyphShape::Color));
            }
            items.push(item);
        }
        // How far anything may reach past the text block, in physical pixels.
        let size = self.layout.size();
        let block = Rect::new(
            origin.x,
            origin.y,
            size.width.max(self.geometry.content.width) * s,
            size.height * s,
        );
        let reach = stroke.map_or(0.0, |stroke| stroke.width * s * 0.5);
        let largest = items
            .iter()
            .filter_map(|item| match &item.op {
                Op::Glyphs(run) => Some(run.size),
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        Styled {
            items,
            behind: stroke.is_some_and(|stroke| stroke.behind),
            shadows: look.shadows.clone().map_or_else(Default::default, |l| l.0),
            block: block.outset(largest * 0.5 + reach).union({
                let r = self.layout.ink_overflow_bounds();
                Rect::new(
                    origin.x + r.x * s,
                    origin.y + r.y * s,
                    r.width * s,
                    r.height * s,
                )
            }),
            scale: s,
        }
    }

    /// The glyphs of a run as one stroked path.
    fn outline(&mut self, run: &GlyphRun, stroke: &TextStroke, brush: &Brush) -> Option<PathOp> {
        if matches!(brush, Brush::Solid(c) if c.a <= 0.0) {
            return None;
        }
        let mut path = Path::new();
        for glyph in run.glyphs.iter() {
            if let GlyphShape::Path(shape) = self.system.glyph_shape(run, glyph.id) {
                append(&mut path, &shape, glyph);
            }
        }
        if path.is_empty() {
            return None;
        }
        let mut line = Stroke::new(stroke.width * self.geometry.scale);
        line.join = LineJoin::Round;
        line.cap = LineCap::Round;
        Some(PathOp::new(
            Arc::new(path),
            PathPaint::Stroke(line),
            brush.clone(),
        ))
    }
}

/// A stretch of lines, in physical pixels, and where across they fade from full to nothing.
struct Row {
    area: Rect,
    fade: Option<(f32, f32)>,
}

/// The cut lines of text in columns, and the parts of `area` around them.
fn beside(
    area: Rect,
    cut: &[usize],
    fade: impl Fn(usize) -> (f32, f32),
    place: impl Fn(usize) -> Rect,
) -> Vec<Row> {
    let mut rest = vec![area];
    let mut rows = Vec::new();
    for &n in cut {
        let line = place(n);
        rows.push(Row {
            area: line,
            fade: Some(fade(n)),
        });
        rest = rest
            .into_iter()
            .flat_map(|r| {
                let (top, bottom) = (line.y.clamp(r.y, r.bottom()), line.bottom());
                let bottom = bottom.clamp(top, r.bottom());
                let left = line.x.clamp(r.x, r.right());
                let right = line.right().clamp(left, r.right());
                [
                    Rect::from_ltrb(r.x, r.y, r.right(), top),
                    Rect::from_ltrb(r.x, top, left, bottom),
                    Rect::from_ltrb(right, top, r.right(), bottom),
                    Rect::from_ltrb(r.x, bottom, r.right(), r.bottom()),
                ]
            })
            .filter(|r| r.width > 0.0 && r.height > 0.0)
            .collect();
    }
    rows.extend(rest.into_iter().map(|area| Row { area, fade: None }));
    rows
}

/// Draws all of it, or row by row if any of it fades.
fn faded(rows: &[Row], ops: &mut Vec<Op>, draw: impl Fn(&mut Vec<Op>)) {
    if rows.is_empty() {
        return draw(ops);
    }
    for row in rows {
        let mut layer = Layer::new(row.area);
        layer.clip = Some(Clip::Shape(Shape::rect(row.area)));
        if let Some((from, to)) = row.fade {
            let stops = [
                GradientStop::new(0.0, Color::BLACK),
                GradientStop::new(1.0, Color::BLACK.with_alpha(0.0)),
            ];
            let across = LinearGradient::new(Point::new(from, 0.0), Point::new(to, 0.0), stops);
            layer.mask = Some(Mask::new(Brush::Linear(Arc::new(across)), MaskMode::Alpha));
        }
        ops.push(Op::PushLayer(layer));
        draw(ops);
        ops.push(Op::PopLayer);
    }
}

fn append(path: &mut Path, shape: &Path, at: &Glyph) {
    let t = |p: Point| Point::new(p.x + at.x, p.y + at.y);
    for verb in shape.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => path.move_to(t(p)),
            PathVerb::LineTo(p) => path.line_to(t(p)),
            PathVerb::QuadTo(c, p) => path.quad_to(t(c), t(p)),
            PathVerb::CubicTo(a, b, p) => path.cubic_to(t(a), t(b), t(p)),
            PathVerb::Close => path.close(),
        };
    }
}

/// The highlight of each selected line, in physical pixels.
fn selection_bands(
    layout: &TextLayout,
    range: std::ops::Range<usize>,
    origin: Point,
    s: f32,
) -> impl Iterator<Item = Rect> {
    let mut snapped: Vec<(Rect, Rect)> = layout
        .selection_rects(range)
        .into_iter()
        .map(|area| {
            let logical = area.translate(origin);
            (logical, snap_rect(logical, s))
        })
        .collect();
    // Snap touching or nearly touching lines to a shared physical y edge so fractional
    // scales like 1.25 never leave a 1 px seam or double-blend.
    for i in 1..snapped.len() {
        let prev_raw = snapped[i - 1].0;
        let cur_raw = snapped[i].0;
        let gap_px = (cur_raw.y - prev_raw.bottom()) * s;
        if gap_px.abs() <= 1.5 && (cur_raw.y - prev_raw.y) * s > 1.0 {
            let seam = ((prev_raw.bottom() + cur_raw.y) * 0.5 * s).round();
            let prev = &mut snapped[i - 1].1;
            if seam > prev.y {
                prev.height = seam - prev.y;
            }
            let cur = &mut snapped[i].1;
            let cur_bottom = cur.bottom();
            if cur_bottom > seam {
                cur.y = seam;
                cur.height = cur_bottom - seam;
            }
        }
    }
    snapped.into_iter().map(|(_, area)| area)
}

/// The highlight that selected text stands on and the color that stands in for text
/// which would not be readable on it.
struct Readable {
    on: Color,
    instead: Color,
}

impl Readable {
    /// The contrast of the hardest to read part of a brush.
    fn contrast(&self, brush: &Brush) -> f32 {
        let against = |c: Color| contrast_ratio(blend_over(c, self.on), self.on);
        let stops = |stops: &[mara_scene::GradientStop]| {
            // Halfway colors count too: a gradient can pass the background's lightness.
            stops
                .windows(2)
                .map(|w| against(w[0].color.mix(w[1].color, 0.5)))
                .chain(stops.iter().map(|stop| against(stop.color)))
                .fold(21.0_f32, f32::min)
        };
        match brush {
            Brush::Solid(color) => against(*color),
            Brush::Linear(g) => stops(&g.stops),
            Brush::Radial(g) => stops(&g.stops),
            Brush::Conic(g) => stops(&g.stops),
            Brush::Image(pattern) => {
                // A sample of the picture; its few hardest pixels do not count.
                let pixels = &pattern.image.pixels;
                let step = (pixels.len() / 61).max(1);
                let mut found: Vec<f32> = pixels
                    .iter()
                    .step_by(step)
                    .map(|&p| against(unpremultiplied(p)))
                    .collect();
                found.sort_by(f32::total_cmp);
                found.get(found.len() / 8).copied().unwrap_or(1.0)
            }
        }
    }

    fn low(&self, brush: &Brush) -> bool {
        let contrast = self.contrast(brush);
        contrast < 4.5 && contrast_ratio(self.instead, self.on) > contrast
    }

    /// Whether a run cannot be read by its fill, nor by an outline of at least a pixel.
    fn lost(&self, item: &Item) -> bool {
        let brush = match &item.op {
            Op::Glyphs(run) => &run.brush,
            Op::Rect(rect) => &rect.brush,
            Op::Path(path) => &path.brush,
            _ => return false,
        };
        let outlined = item.stroke.as_ref().is_some_and(|op| {
            matches!(&op.paint, PathPaint::Stroke(line) if line.width >= 1.0)
                && self.contrast(&op.brush) >= 4.5
        });
        !outlined && self.low(brush)
    }

    fn replace(&self, op: &mut Op) {
        match op {
            Op::Glyphs(run) => run.brush = Brush::Solid(self.instead),
            Op::Rect(rect) => rect.brush = Brush::Solid(self.instead),
            Op::Path(path) => path.brush = Brush::Solid(self.instead),
            _ => {}
        }
    }
}

fn unpremultiplied(pixel: u32) -> Color {
    let [b, g, r, a] = pixel.to_le_bytes();
    if a == 0 {
        return Color::TRANSPARENT;
    }
    let channel = |v: u8| (f32::from(v) / f32::from(a)).min(1.0);
    Color::new(channel(r), channel(g), channel(b), f32::from(a) / 255.0)
}

/// One operation of the layout with what was made for it.
struct Item {
    op: Op,
    stroke: Option<PathOp>,
    /// A tint behind a span, which is not part of the letters.
    tint: bool,
    /// A run of color glyphs.
    color: bool,
}

impl Item {
    fn new(op: Op) -> Self {
        Self {
            op,
            stroke: None,
            tint: false,
            color: false,
        }
    }

    fn tint(op: Op) -> Self {
        Self {
            tint: true,
            ..Self::new(op)
        }
    }
}

/// The smallest rect of whole pixels around `r`.
fn whole(r: Rect) -> Rect {
    Rect::from_ltrb(
        r.x.floor(),
        r.y.floor(),
        r.right().ceil(),
        r.bottom().ceil(),
    )
}

struct Styled {
    items: Vec<Item>,
    behind: bool,
    shadows: Arc<[Shadow]>,
    /// Where the letters can be, in physical pixels.
    block: Rect,
    scale: f32,
}

enum Drawn {
    Plain(Scene),
    Styled(Styled),
}

impl Drawn {
    fn any_low(&self, readable: &Readable) -> bool {
        match self {
            Drawn::Plain(scene) => scene.ops().iter().any(|op| match op {
                Op::Glyphs(g) => readable.low(&g.brush),
                Op::Rect(r) => readable.low(&r.brush),
                Op::Path(p) => readable.low(&p.brush),
                _ => false,
            }),
            Drawn::Styled(styled) => styled.items.iter().any(|item| readable.lost(item)),
        }
    }

    /// Appends the text, with what cannot be read on a highlight repainted if one is given.
    fn emit(&self, readable: Option<&Readable>, ops: &mut Vec<Op>) {
        match self {
            Drawn::Plain(scene) => ops.extend(scene.ops().iter().map(|op| {
                let mut op = op.clone();
                if let Some(readable) = readable {
                    let low = match &op {
                        Op::Glyphs(g) => readable.low(&g.brush),
                        Op::Rect(r) => readable.low(&r.brush),
                        Op::Path(p) => readable.low(&p.brush),
                        _ => false,
                    };
                    if low {
                        readable.replace(&mut op);
                    }
                }
                op
            })),
            Drawn::Styled(styled) => styled.emit(readable, ops),
        }
    }
}

impl Styled {
    fn emit(&self, readable: Option<&Readable>, ops: &mut Vec<Op>) {
        let lost: Vec<bool> = self
            .items
            .iter()
            .map(|item| readable.is_some_and(|r| r.lost(item)))
            .collect();
        ops.extend(self.items.iter().filter(|i| i.tint).map(|i| i.op.clone()));
        // The first shadow is on top, so it is painted last.
        for shadow in self.shadows.iter().rev() {
            self.shadow(shadow, &lost, ops);
        }
        let text = self.items.iter().zip(&lost).filter(|(i, _)| !i.tint);
        let fill = |item: &Item, lost: bool| {
            let mut op = item.op.clone();
            if lost && let Some(readable) = readable {
                readable.replace(&mut op);
            }
            op
        };
        let strokes = || {
            text.clone()
                .filter(|(_, lost)| !**lost)
                .filter_map(|(item, _)| item.stroke.clone().map(Op::Path))
        };
        // Outlines go under or over all the letters, so that a neighbor in another run
        // does not cover them. A line through the text stays on top.
        let last = text
            .clone()
            .enumerate()
            .filter(|(_, (i, _))| matches!(i.op, Op::Glyphs(_)))
            .last()
            .map_or(0, |(n, _)| n + 1);
        let first = text
            .clone()
            .position(|(i, _)| matches!(i.op, Op::Glyphs(_)))
            .unwrap_or(0);
        for (n, (item, lost)) in text.clone().enumerate() {
            if n == if self.behind { first } else { last } {
                ops.extend(strokes());
            }
            ops.push(fill(item, *lost));
        }
        // Nothing but glyphs, with the outlines over them.
        if !self.behind && last == text.clone().count() {
            ops.extend(strokes());
        }
    }

    /// The silhouette of the letters and their outlines in one shadow's color. It is one
    /// group of its own, so no shadow casts another.
    fn shadow(&self, shadow: &Shadow, lost: &[bool], ops: &mut Vec<Op>) {
        let s = self.scale;
        let color = shadow.color;
        if color.a <= 0.0 {
            return;
        }
        let blur = (shadow.blur * s).max(0.0);
        let stroked = self.items.iter().any(|i| i.stroke.is_some());
        // Where an outline lies on its letter, a see-through color must not count twice.
        let grouped = blur > 0.0 || (color.a < 1.0 && stroked);
        let paint = if grouped {
            color.with_alpha(1.0)
        } else {
            color
        };
        let by = Point::new(shadow.offset.x * s, shadow.offset.y * s);
        let block = self.block.translate(by);
        if grouped {
            // Three times sigma, which is half the radius.
            let area = block.outset(blur * 1.5 + 2.0);
            let area = whole(area);
            let mut layer = Layer::new(area);
            layer.opacity = color.a;
            if blur > 0.0 {
                layer.filters = Arc::from([Filter::Blur(blur * 0.5)]);
            }
            ops.push(Op::PushLayer(layer));
        }
        let start = ops.len();
        let mut colored = Vec::new();
        for (item, &lost) in self.items.iter().zip(lost) {
            if item.tint || lost {
                continue;
            }
            let mut op = item.op.clone();
            match &mut op {
                Op::Glyphs(run) => run.brush = Brush::Solid(paint),
                Op::Rect(rect) => rect.brush = Brush::Solid(paint),
                Op::Path(path) => path.brush = Brush::Solid(paint),
                _ => {}
            }
            if item.color {
                colored.push(op);
            } else {
                ops.push(op);
            }
            if let Some(stroke) = &item.stroke {
                let mut stroke = stroke.clone();
                stroke.brush = Brush::Solid(paint);
                ops.push(Op::Path(stroke));
            }
        }
        super::ops::translate_all(&mut ops[start..], by);
        // A color glyph keeps its own colors whatever brush it has. Its shadow is that of
        // a copy drawn out of sight, well past anything a turn could bring back.
        if !colored.is_empty() {
            let away = 2.0 * (block.width + block.height) + 8.0;
            let mut shown = Layer::new(whole(block));
            shown.clip = Some(Clip::Shape(Shape::rect(whole(block))));
            ops.push(Op::PushLayer(shown));
            let mut cast = Layer::new(whole(block.union(block.translate(Point::new(-away, 0.0)))));
            cast.filters = Arc::from([Filter::DropShadow {
                offset: Point::new(away, 0.0),
                blur: 0.0,
                color: paint,
            }]);
            ops.push(Op::PushLayer(cast));
            let start = ops.len();
            ops.extend(colored);
            super::ops::translate_all(&mut ops[start..], Point::new(by.x - away, by.y));
            ops.push(Op::PopLayer);
            ops.push(Op::PopLayer);
        }
        if grouped {
            ops.push(Op::PopLayer);
        }
    }
}
