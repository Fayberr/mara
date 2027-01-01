//! The result of laying out a paragraph, and the questions a UI asks it.

use crate::frame::Frame;
use crate::paint::{PaintList, SpanPaint};
use crate::paragraphs::Stack;
use crate::shape::ParleyLayout;
use crate::source::{BoxMap, Cuts};
use crate::types::{Affinity, LineInfo, PlacedBox, RichText, TextPosition, TextStyle};
use mara_scene::Scene;
use mara_types::{Point, Rect, SharedStr, Size};
use parley::{Cluster, Cursor, Selection};
use std::num::NonZeroU8;
use std::ops::Range;
use std::sync::Arc;

/// Laid out text: one paragraph, or several stacked by
/// [`TextSystem::layout_paragraphs`](crate::TextSystem::layout_paragraphs). Cloning is cheap.
///
/// Coordinates are logical pixels from the top left of the box given by
/// `Constraints::max_width` (or the longest line without one), so alignment is included.
/// Byte indices always refer to the text that was passed in, also when it was truncated.
#[derive(Clone, Debug)]
pub struct TextLayout(pub(crate) Repr);

#[derive(Clone, Debug)]
pub(crate) enum Repr {
    One(Arc<LayoutData>),
    Stack(Arc<Stack>),
}

#[derive(Debug)]
pub(crate) struct LayoutData {
    pub layout: ParleyLayout,
    pub text: SharedStr,
    /// The text with its spans and boxes, if it has any.
    pub input: Option<Box<RichText>>,
    pub style: TextStyle,
    pub boxes_map: BoxMap,
    pub cuts: Cuts,
    /// Lines shown; the rest is cut off.
    pub visible: usize,
    pub size: Size,
    pub min_content_width: f32,
    pub truncated: bool,
    pub hidden: bool,
    /// Empty text is shaped as a space to get line metrics.
    pub empty: bool,
    pub scale: f32,
    pub paint: PaintList,
    pub boxes: Vec<PlacedBox>,
    pub lines: Vec<LineInfo>,
    /// In physical pixels, unrounded.
    pub min_content: f32,
    /// `layout` holds a cut version of the paragraph, so it cannot be broken again.
    pub cut: bool,
    /// Which set of fonts the text was shaped with.
    pub fonts: u32,
    /// Only when lines show elsewhere than where `layout` has them.
    pub frame: Option<Box<Frame>>,
}

/// Width of the rectangle returned for a caret, in logical pixels.
const CARET_WIDTH: f32 = 1.0;

/// The corner radius of backgrounds, in logical pixels.
const TINT_CORNER: f32 = 3.0;

/// A part of what [`TextLayout::paint`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintLayer {
    /// The tints of [`SpanStyle::background`](crate::SpanStyle::background).
    Backgrounds,
    /// Glyphs, underlines and strikethroughs.
    Text,
}

impl TextLayout {
    /// Bounds of decorations and shifted glyphs, in logical pixels relative to the layout origin.
    pub fn ink_overflow_bounds(&self) -> Rect {
        match &self.0 {
            Repr::One(data) => {
                let r = data
                    .paint
                    .decorations
                    .iter()
                    .map(|d| d.bounds())
                    .fold(data.paint.shifted_bounds, Rect::union);
                Rect::new(
                    r.x / data.scale,
                    r.y / data.scale,
                    r.width / data.scale,
                    r.height / data.scale,
                )
            }
            Repr::Stack(stack) => stack.parts.iter().fold(Rect::default(), |bounds, part| {
                bounds.union(
                    part.layout
                        .ink_overflow_bounds()
                        .translate(Point::new(0.0, part.top)),
                )
            }),
        }
    }

    /// The extent of the content: the widest line without trailing whitespace, and the height
    /// of all shown lines. Passing the width back as `max_width` gives the same line breaks.
    pub fn size(&self) -> Size {
        match &self.0 {
            Repr::One(data) => data.size,
            Repr::Stack(stack) => stack.size,
        }
    }

    /// The width below which words would have to be broken.
    pub fn min_content_width(&self) -> f32 {
        match &self.0 {
            Repr::One(data) => data.min_content_width,
            Repr::Stack(stack) => stack.min_content_width,
        }
    }

    /// Distance from the top to the first baseline.
    pub fn first_baseline(&self) -> f32 {
        self.lines().first().map_or(0.0, |l| l.baseline)
    }

    /// Whether any text was cut off.
    pub fn is_truncated(&self) -> bool {
        match &self.0 {
            Repr::One(data) => data.truncated,
            Repr::Stack(_) => false,
        }
    }

    /// The shown lines that end where text was cut off, by index, for drawing a
    /// [`TextEnding::Fade`](crate::TextEnding::Fade).
    pub fn cut_lines(&self) -> Vec<usize> {
        match &self.0 {
            Repr::One(data) => data.cut_lines(),
            Repr::Stack(_) => Vec::new(),
        }
    }

    /// The left and right edge of the room that a line has to itself: its column, or what the
    /// boxes at the sides leave. `None` if that is the whole width.
    pub fn line_room(&self, line: usize) -> Option<(f32, f32)> {
        match &self.0 {
            Repr::One(data) => {
                let (left, right) = data.frame.as_ref()?.room(line)?;
                Some((left / data.scale, right / data.scale))
            }
            Repr::Stack(_) => None,
        }
    }

    /// Whether lines stand beside each other in columns.
    pub fn has_columns(&self) -> bool {
        match &self.0 {
            Repr::One(data) => data.frame.as_ref().is_some_and(|f| f.has_columns()),
            Repr::Stack(_) => false,
        }
    }

    /// The text this layout was made from.
    pub fn text(&self) -> &str {
        match &self.0 {
            Repr::One(data) => &data.text,
            Repr::Stack(stack) => &stack.text,
        }
    }

    /// The shown visual lines.
    pub fn lines(&self) -> &[LineInfo] {
        match &self.0 {
            Repr::One(data) => &data.lines,
            Repr::Stack(stack) => &stack.lines,
        }
    }

    /// Whether the base direction of the (first) paragraph is right to left.
    pub fn is_rtl(&self) -> bool {
        self.is_rtl_at(0)
    }

    /// Whether the paragraph holding byte `index` runs right to left. Stacked paragraphs
    /// each have a direction of their own.
    pub fn is_rtl_at(&self, index: usize) -> bool {
        match &self.0 {
            Repr::One(data) => data.layout.is_rtl(),
            Repr::Stack(stack) => stack.part_at(index).layout.is_rtl(),
        }
    }

    pub fn scale(&self) -> f32 {
        match &self.0 {
            Repr::One(data) => data.scale,
            Repr::Stack(stack) => stack.scale,
        }
    }

    /// Where the inline boxes ended up. Boxes that were cut off are absent.
    pub fn boxes(&self) -> &[PlacedBox] {
        match &self.0 {
            Repr::One(data) => &data.boxes,
            Repr::Stack(stack) => &stack.boxes,
        }
    }

    /// Appends backgrounds, glyph runs and decorations with the layout's top left at
    /// `origin_px`, in physical pixels. Inline boxes are left to the caller, see
    /// [`Self::boxes`].
    pub fn paint(&self, origin_px: Point, out: &mut Scene) {
        self.paint_as(origin_px, true, None, PaintLayer::Backgrounds, out, None);
        self.paint_as(origin_px, true, None, PaintLayer::Text, out, None);
    }

    /// [`Self::paint`] or [`Self::paint_unsnapped`], appending to `marks` one entry for each
    /// operation appended to `out`.
    pub fn paint_marked(
        &self,
        origin_px: Point,
        snap: bool,
        out: &mut Scene,
        marks: &mut Vec<SpanPaint>,
    ) {
        for layer in [PaintLayer::Backgrounds, PaintLayer::Text] {
            self.paint_as(origin_px, snap, None, layer, out, Some(marks));
        }
    }

    /// The box around the text of a [`SpanStyle::paint_group`](crate::SpanStyle::paint_group):
    /// across its runs, and from their font's ascent to its descent, as a browser's inline
    /// box. `None` if nothing of the group is shown.
    pub fn group_rect(&self, group: NonZeroU8) -> Option<Rect> {
        match &self.0 {
            Repr::One(data) => data.group_rect(group.get()),
            Repr::Stack(stack) => stack
                .parts
                .iter()
                .filter_map(|p| {
                    let mut r = p.layout.group_rect(group)?;
                    r.y += p.top;
                    Some(r)
                })
                .reduce(Rect::union),
        }
    }

    /// Like [`Self::paint`], but baselines and decoration edges stay where they fall
    /// between pixels, so that text inside a running animation moves smoothly.
    pub fn paint_unsnapped(&self, origin_px: Point, out: &mut Scene) {
        self.paint_as(origin_px, false, None, PaintLayer::Backgrounds, out, None);
        self.paint_as(origin_px, false, None, PaintLayer::Text, out, None);
    }

    /// One layer of [`Self::paint`] for a view that shows only the rows between `top` and `bottom`, in
    /// logical pixels of the layout. Paragraphs far outside are skipped, so that a long
    /// scrolled text costs little to paint. Painting the layers apart lets a text field put
    /// its selection between them.
    pub fn paint_rows(
        &self,
        origin_px: Point,
        top: f32,
        bottom: f32,
        layer: PaintLayer,
        out: &mut Scene,
    ) {
        self.paint_as(origin_px, true, Some((top, bottom)), layer, out, None);
    }

    fn paint_as(
        &self,
        origin_px: Point,
        snap: bool,
        rows: Option<(f32, f32)>,
        layer: PaintLayer,
        out: &mut Scene,
        mut marks: Option<&mut Vec<SpanPaint>>,
    ) {
        match &self.0 {
            Repr::One(data) => match layer {
                PaintLayer::Backgrounds => {
                    let corner = (TINT_CORNER * data.scale).round();
                    data.paint.paint_tints(origin_px, snap, corner, out, marks);
                }
                PaintLayer::Text => data.paint.paint(origin_px, snap, out, marks),
            },
            Repr::Stack(stack) => {
                for part in stack.rows(rows) {
                    let at = Point::new(origin_px.x, origin_px.y + part.top * stack.scale);
                    part.layout
                        .paint_as(at, snap, None, layer, out, marks.as_deref_mut());
                }
            }
        }
    }

    /// The caret position closest to a point.
    pub fn hit_test(&self, p: Point) -> TextPosition {
        match &self.0 {
            Repr::One(data) => data.hit_test(p),
            Repr::Stack(stack) => stack.hit_test(p),
        }
    }

    /// The rectangle of a caret at `pos`, one logical pixel wide, starting at the position.
    pub fn caret_rect(&self, pos: TextPosition) -> Rect {
        match &self.0 {
            Repr::One(data) => data.caret_rect(pos),
            Repr::Stack(stack) => stack.caret_rect(pos),
        }
    }

    /// The rectangles covering a byte range, one or more per line.
    pub fn selection_rects(&self, range: Range<usize>) -> Vec<Rect> {
        match &self.0 {
            Repr::One(data) => data.selection_rects(range),
            Repr::Stack(stack) => stack.selection_rects(range),
        }
    }

    /// The `link` id of the styled text under a point.
    pub fn link_at(&self, p: Point) -> Option<u64> {
        match &self.0 {
            Repr::One(data) => data.link_at(p),
            Repr::Stack(stack) => stack.link_at(p),
        }
    }

    /// The position one step to the left or right on screen.
    pub(crate) fn visual_step(&self, pos: TextPosition, right: bool) -> TextPosition {
        match &self.0 {
            Repr::One(data) => data.visual_step(pos, right),
            Repr::Stack(stack) => stack.visual_step(pos, right),
        }
    }
}

impl LayoutData {
    fn hit_test(&self, p: Point) -> TextPosition {
        if self.empty {
            return TextPosition::default();
        }
        let (x, y) = self.to_physical(p);
        self.to_user(Cursor::from_point(&self.layout, x, y))
    }

    fn cut_lines(&self) -> Vec<usize> {
        if self.hidden {
            return Vec::new();
        }
        let mut lines: Vec<usize> = self
            .cuts
            .0
            .iter()
            .filter_map(|(cut, _)| {
                let at = self.cuts.to_shown(cut.start);
                let shown = self.layout.lines().take(self.visible);
                shown
                    .enumerate()
                    .find(|(_, l)| at <= l.text_range().end)
                    .map(|(n, _)| n)
            })
            .collect();
        lines.dedup();
        lines
    }

    fn group_rect(&self, group: u8) -> Option<Rect> {
        let scale = self.scale;
        self.layout
            .lines()
            .take(self.visible)
            .enumerate()
            .flat_map(|(n, line)| {
                let by = self.frame.as_ref().map_or(Point::ZERO, |f| f.shift(n));
                line.items().map(move |item| (by, item))
            })
            .filter_map(|(by, item)| {
                let parley::PositionedLayoutItem::GlyphRun(run) = item else {
                    return None;
                };
                if self.empty || run.style().brush.group != group {
                    return None;
                }
                let m = run.run().font_metrics();
                Some(Rect::new(
                    (run.offset() + by.x) / scale,
                    (run.baseline() + by.y - m.ascent) / scale,
                    run.advance() / scale,
                    (m.ascent + m.descent) / scale,
                ))
            })
            .reduce(Rect::union)
    }

    fn caret_rect(&self, pos: TextPosition) -> Rect {
        let cursor = self.cursor(pos);
        let mut b = cursor.geometry(&self.layout, 0.0);
        // A position in a line that is not shown is drawn at the end of the last shown one.
        if let Some(last) = self.layout.get(self.visible.saturating_sub(1))
            && b.y0 >= f64::from(last.metrics().block_max_coord)
        {
            let end = Cursor::from_byte_index(
                &self.layout,
                last.text_range().end.saturating_sub(1),
                Affinity::Downstream.into(),
            );
            b = end.geometry(&self.layout, 0.0);
        }
        let scale = self.scale;
        let middle = (b.y0 + b.y1) as f32 * 0.5;
        let by = self
            .frame
            .as_ref()
            .map_or(Point::ZERO, |f| f.shift_at(middle));
        let x = if self.empty {
            self.lines.first().map_or(0.0, |l| l.x)
        } else {
            (b.x0 as f32 + by.x) / scale
        };
        Rect::new(
            x,
            (b.y0 as f32 + by.y) / scale,
            CARET_WIDTH,
            (b.y1 - b.y0) as f32 / scale,
        )
    }

    fn selection_rects(&self, range: Range<usize>) -> Vec<Rect> {
        let len = self.text.len();
        let (start, end) = (range.start.min(len), range.end.min(len));
        if self.empty || start >= end {
            return Vec::new();
        }
        let start = self.cursor(TextPosition::upstream(start));
        let end = self.cursor(TextPosition {
            index: end,
            // The end of the text takes trailing boxes with it.
            affinity: if end == len {
                Affinity::Downstream
            } else {
                Affinity::Upstream
            },
        });
        let selection = Selection::new(start, end);
        let scale = self.scale;
        let mut rects = Vec::new();
        selection.geometry_with(&self.layout, |b, line| {
            if line < self.visible && b.x1 > b.x0 {
                let by = self.frame.as_ref().map_or(Point::ZERO, |f| f.shift(line));
                rects.push(Rect::new(
                    (b.x0 as f32 + by.x) / scale,
                    (b.y0 as f32 + by.y) / scale,
                    (b.x1 - b.x0) as f32 / scale,
                    (b.y1 - b.y0) as f32 / scale,
                ));
            }
        });
        rects
    }

    fn link_at(&self, p: Point) -> Option<u64> {
        if self.empty || p.y < 0.0 || p.y >= self.size.height {
            return None;
        }
        let (x, y) = self.to_physical(p);
        let (cluster, _) = Cluster::from_point_exact(&self.layout, x, y)?;
        cluster.style().brush.link
    }

    fn visual_step(&self, pos: TextPosition, right: bool) -> TextPosition {
        let mut cursor = self.cursor(pos);
        let synthetic_positions = !self.boxes_map.display.is_empty()
            || self
                .boxes_map
                .extras
                .as_ref()
                .is_some_and(|e| !e.ruby.is_empty());
        loop {
            let next = if right {
                cursor.next_visual(&self.layout)
            } else {
                cursor.previous_visual(&self.layout)
            };
            let shown = self.to_user(next);
            if !synthetic_positions || shown.index != pos.index || next == cursor {
                return shown;
            }
            cursor = next;
        }
    }

    fn to_physical(&self, p: Point) -> (f32, f32) {
        let at = (p.x * self.scale, p.y * self.scale);
        let (x, mut y) = self.frame.as_ref().map_or(at, |f| f.to_flat(at.0, at.1));
        if let Some(last) = self.layout.get(self.visible.saturating_sub(1)) {
            y = y.min(last.metrics().block_max_coord - 0.5);
        }
        (x, y)
    }

    fn cursor(&self, pos: TextPosition) -> Cursor {
        let index = self
            .text
            .floor_char_boundary(pos.index.min(self.text.len()));
        let index = if self.empty {
            0
        } else {
            self.cuts
                .to_shown(self.boxes_map.to_full(index, pos.affinity))
        };
        Cursor::from_byte_index(&self.layout, index, pos.affinity.into())
    }

    fn to_user(&self, cursor: Cursor) -> TextPosition {
        if self.empty {
            return TextPosition::default();
        }
        let affinity = match cursor.affinity() {
            parley::Affinity::Downstream => Affinity::Downstream,
            parley::Affinity::Upstream => Affinity::Upstream,
        };
        let full = self
            .cuts
            .to_full(TextPosition::new(cursor.index(), affinity));
        TextPosition::new(
            self.boxes_map.to_user(full.index).min(self.text.len()),
            full.affinity,
        )
    }
}

impl From<Affinity> for parley::Affinity {
    fn from(affinity: Affinity) -> Self {
        match affinity {
            Affinity::Downstream => Self::Downstream,
            Affinity::Upstream => Self::Upstream,
        }
    }
}
