//! Paragraphs laid out one by one and stacked, so that an edit shapes only the paragraph
//! it is in. Each paragraph is shaped through the same cache as any other text.

use crate::cache::Part as Mode;
use crate::layout::{Repr, TextLayout};
use crate::system::{TextSystem, usable};
use crate::types::{
    Constraints, InlineBox, LineInfo, PlacedBox, RichText, Span, TextAlign, TextPosition, TextStyle,
};
use mara_types::{Point, Rect, SharedStr, Size};
use std::ops::Range;
use std::sync::Arc;

/// One paragraph of a [`Stack`].
#[derive(Debug)]
pub(crate) struct Part {
    pub layout: TextLayout,
    /// Where the paragraph starts in the whole text.
    pub start: usize,
    /// Its length without the newline that ends it.
    pub len: usize,
    /// In logical pixels from the top; a whole number of physical ones.
    pub top: f32,
}

/// Paragraphs under each other, answering the questions one layout does.
#[derive(Debug)]
pub(crate) struct Stack {
    pub text: SharedStr,
    /// Never empty.
    pub parts: Vec<Part>,
    pub size: Size,
    pub min_content_width: f32,
    pub scale: f32,
    pub lines: Vec<LineInfo>,
    pub boxes: Vec<PlacedBox>,
}

impl TextSystem {
    /// Like [`layout`](Self::layout), but each paragraph is shaped on its own and cached, so
    /// that changing one costs what that one costs. Meant for editing long text. Each
    /// paragraph also gets a direction of its own.
    ///
    /// With `max_lines`, `ellipsis`, columns or trimming set, this is the same as [`layout`](Self::layout).
    ///
    /// ```
    /// use mara_text::{Constraints, TextStyle, TextSystem};
    /// let mut system = TextSystem::new();
    /// let style = TextStyle::default();
    /// let layout =
    ///     system.layout_paragraphs(&"one\ntwo".into(), &style, Constraints::width(200.0));
    /// assert_eq!(layout.lines().len(), 2);
    /// ```
    pub fn layout_paragraphs(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        c: Constraints,
    ) -> TextLayout {
        if style.max_lines.is_some()
            || style.ellipsis
            || !text.text.contains('\n')
            || style.options.as_ref().is_some_and(|o| o.frames())
        {
            return self.layout(text, style, c);
        }
        let paragraphs = split(text);
        let mut layouts = self.layout_each(&paragraphs, style, c);
        if c.max_width.is_none() && !matches!(style.align, TextAlign::Left) {
            // Alignment is relative to the longest line of all of them.
            let widest = layouts.iter().fold(0.0_f32, |w, l| w.max(l.size().width));
            let fitted = Constraints {
                max_width: Some(widest),
                ..c
            };
            layouts = self.layout_each(&paragraphs, style, fitted);
        }
        stack(text, &paragraphs, layouts)
    }

    fn layout_each(
        &mut self,
        paragraphs: &[Paragraph],
        style: &TextStyle,
        c: Constraints,
    ) -> Vec<TextLayout> {
        let (max_width, scale) = usable(c);
        let mut rtl = false;
        let laid: Vec<(Mode, TextLayout)> = paragraphs
            .iter()
            .map(|p| {
                let mode = Mode {
                    hard_end: p.hard_end,
                    // An empty line goes the way of the text above it.
                    rtl: rtl && p.len == 0,
                };
                let kept = self.cache.paragraph(&p.text, style, max_width, scale, mode);
                let layout = kept.unwrap_or_else(|| self.layout_part(&p.text, style, c, mode));
                rtl = layout.is_rtl();
                (mode, layout)
            })
            .collect();
        self.cache.remember_document(
            paragraphs
                .iter()
                .zip(&laid)
                .map(|(p, (mode, layout))| (&p.text, *mode, layout.clone())),
            style,
            max_width,
            scale,
        );
        laid.into_iter().map(|(_, layout)| layout).collect()
    }
}

/// A paragraph cut out of a [`RichText`].
struct Paragraph {
    /// With its newline, spans and boxes relative to its start.
    text: RichText,
    start: usize,
    len: usize,
    hard_end: bool,
    /// The caller's ids of the boxes, which are numbered within the paragraph so that
    /// boxes coming or going elsewhere do not make it a different paragraph.
    ids: Vec<u64>,
}

fn split(rich: &RichText) -> Vec<Paragraph> {
    let text = rich.text.as_str();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        ranges.push(start..at + 1);
        start = at + 1;
    }
    ranges.push(start..text.len());

    // The paragraph a byte belongs to; the end of the text belongs to the last one.
    let holding = |index: usize| {
        ranges
            .partition_point(|r| r.start <= index)
            .saturating_sub(1)
    };
    let mut spans: Vec<Vec<Span>> = vec![Vec::new(); ranges.len()];
    for span in &rich.spans {
        let end = span.range.end.min(text.len());
        if span.range.start >= end {
            continue;
        }
        for i in holding(span.range.start)..=holding(end - 1) {
            let r = &ranges[i];
            spans[i].push(Span {
                range: span.range.start.max(r.start) - r.start..end.min(r.end) - r.start,
                style: span.style.clone(),
            });
        }
    }
    let mut boxes: Vec<(Vec<InlineBox>, Vec<u64>)> = vec![Default::default(); ranges.len()];
    let mut sorted: Vec<&InlineBox> = rich.boxes.iter().collect();
    sorted.sort_by_key(|b| b.index);
    for b in sorted {
        let index = b.index.min(text.len());
        let i = holding(index);
        let (inside, ids) = &mut boxes[i];
        inside.push(InlineBox {
            index: index - ranges[i].start,
            id: ids.len() as u64,
            ..*b
        });
        ids.push(b.id);
    }

    let count = ranges.len();
    ranges
        .into_iter()
        .zip(spans)
        .zip(boxes)
        .enumerate()
        .map(|(i, ((range, spans), (boxes, ids)))| {
            let hard_end = i + 1 < count;
            Paragraph {
                text: RichText {
                    text: SharedStr::from(text[range.clone()].to_owned()),
                    spans,
                    boxes,
                },
                start: range.start,
                len: range.len() - usize::from(hard_end),
                hard_end,
                ids,
            }
        })
        .collect()
}

fn stack(rich: &RichText, paragraphs: &[Paragraph], layouts: Vec<TextLayout>) -> TextLayout {
    let scale = layouts.first().map_or(1.0, TextLayout::scale);
    let mut parts = Vec::with_capacity(paragraphs.len());
    let (mut lines, mut boxes) = (Vec::new(), Vec::new());
    let (mut width, mut min_content, mut top_px) = (0.0_f32, 0.0_f32, 0.0_f32);
    for (p, layout) in paragraphs.iter().zip(layouts) {
        let top = top_px / scale;
        let size = layout.size();
        width = width.max(size.width);
        min_content = min_content.max(layout.min_content_width());
        lines.extend(layout.lines().iter().map(|line| LineInfo {
            range: line.range.start + p.start..line.range.end + p.start,
            top: line.top + top,
            baseline: line.baseline + top,
            ..line.clone()
        }));
        boxes.extend(layout.boxes().iter().filter_map(|b| {
            let id = *p.ids.get(usize::try_from(b.id).ok()?)?;
            let rect = Rect::new(b.rect.x, b.rect.y + top, b.rect.width, b.rect.height);
            Some(PlacedBox { id, rect })
        }));
        // Line boxes are whole physical pixels; rounding only undoes the division.
        top_px += (size.height * scale).round();
        parts.push(Part {
            layout,
            start: p.start,
            len: p.len,
            top,
        });
    }
    TextLayout(Repr::Stack(Arc::new(Stack {
        text: rich.text.clone(),
        parts,
        size: Size::new(width, top_px / scale),
        min_content_width: min_content,
        scale,
        lines,
        boxes,
    })))
}

impl Stack {
    fn index_at(&self, index: usize) -> usize {
        self.parts
            .partition_point(|p| p.start <= index)
            .saturating_sub(1)
    }

    fn index_at_y(&self, y: f32) -> usize {
        self.parts.partition_point(|p| p.top <= y).saturating_sub(1)
    }

    pub fn part_at(&self, index: usize) -> &Part {
        &self.parts[self.index_at(index)]
    }

    /// The paragraphs that can show between two heights, or all of them.
    pub fn rows(&self, rows: Option<(f32, f32)>) -> &[Part] {
        let Some((top, bottom)) = rows else {
            return &self.parts;
        };
        // One more on either side, since glyphs may reach past their line.
        let first = self.index_at_y(top).saturating_sub(1);
        let last = (self.index_at_y(bottom) + 2).min(self.parts.len());
        &self.parts[first..last.max(first)]
    }

    fn local(&self, pos: TextPosition) -> (usize, TextPosition) {
        let i = self.index_at(pos.index);
        let index = pos.index - self.parts[i].start;
        (i, TextPosition::new(index, pos.affinity))
    }

    /// A position inside a paragraph as one in the whole text.
    fn global(&self, i: usize, pos: TextPosition) -> TextPosition {
        let part = &self.parts[i];
        TextPosition::new(part.start + pos.index.min(part.len), pos.affinity)
    }

    pub fn hit_test(&self, p: Point) -> TextPosition {
        let i = self.index_at_y(p.y);
        let part = &self.parts[i];
        let at = Point::new(p.x, p.y - part.top);
        self.global(i, part.layout.hit_test(at))
    }

    pub fn caret_rect(&self, pos: TextPosition) -> Rect {
        let (i, local) = self.local(pos);
        let part = &self.parts[i];
        let mut rect = part.layout.caret_rect(local);
        rect.y += part.top;
        rect
    }

    pub fn selection_rects(&self, range: Range<usize>) -> Vec<Rect> {
        let end = range.end.min(self.text.len());
        if range.start >= end {
            return Vec::new();
        }
        let (first, last) = (self.index_at(range.start), self.index_at(end));
        let mut rects = Vec::new();
        for part in &self.parts[first..=last] {
            let local = range.start.saturating_sub(part.start)..end.saturating_sub(part.start);
            rects.extend(part.layout.selection_rects(local).into_iter().map(|mut r| {
                r.y += part.top;
                r
            }));
        }
        rects
    }

    pub fn link_at(&self, p: Point) -> Option<u64> {
        let part = &self.parts[self.index_at_y(p.y)];
        part.layout.link_at(Point::new(p.x, p.y - part.top))
    }

    /// One step left or right on screen, crossing into the neighbor at either end.
    pub fn visual_step(&self, pos: TextPosition, right: bool) -> TextPosition {
        let (i, local) = self.local(pos);
        let part = &self.parts[i];
        let next = part.layout.visual_step(local, right);
        if next.index != local.index && next.index <= part.len {
            return self.global(i, next);
        }
        let forward = right != part.layout.is_rtl();
        match forward {
            true if i + 1 < self.parts.len() => TextPosition::downstream(self.parts[i + 1].start),
            false if i > 0 => {
                let before = &self.parts[i - 1];
                TextPosition::upstream(before.start + before.len)
            }
            _ => self.global(i, local),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::system::TextSystem;
    use crate::types::{Constraints, TextStyle};

    fn system() -> TextSystem {
        let font = include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf");
        TextSystem::with_fonts_only(vec![font.to_vec()])
    }

    /// How many texts `lay_out` shaped.
    fn shaped(system: &mut TextSystem, lay_out: impl FnOnce(&mut TextSystem)) -> usize {
        let before = system.shaped_count;
        lay_out(system);
        system.shaped_count - before
    }

    /// An editor holding a pasted file: far more text and lines than the
    /// shared cache keeps.
    #[test]
    fn editing_a_long_document_shapes_only_the_edited_paragraph() {
        let mut system = system();
        let style = TextStyle::default();
        let width = Constraints::width(400.0);
        let mut text: String = (0..3000)
            .map(|i| format!("line {i} of a long pasted document\n"))
            .collect();
        system.layout_paragraphs(&text.clone().into(), &style, width);
        let again = shaped(&mut system, |s| {
            s.layout_paragraphs(&text.clone().into(), &style, width);
        });
        assert_eq!(again, 0, "nothing changed");
        text.insert(5, 'x');
        let edited = shaped(&mut system, |s| {
            s.layout_paragraphs(&text.into(), &style, width);
        });
        assert_eq!(edited, 1, "one paragraph changed");
    }

    /// One paragraph past the cache's size, and any other text beside it, must
    /// not throw each other out.
    #[test]
    fn a_huge_paragraph_is_shaped_once_beside_other_text() {
        let mut system = system();
        let style = TextStyle::default();
        let huge: crate::types::RichText = "tide and harbor ".repeat(8000).into();
        let count = shaped(&mut system, |s| {
            for _ in 0..4 {
                s.layout(&huge, &style, Constraints::width(400.0));
                s.layout(&"Ag".into(), &style, Constraints::default());
            }
        });
        assert_eq!(count, 2, "each text once");
    }
}
