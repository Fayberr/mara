//! Turns a [`RichText`] into the string Parley shapes, and maps byte indices back.
//!
//! Three index spaces exist: the caller's text ("user"), the text with one object replacement
//! character per inline box ("full"), and that text after ellipsis truncation ("shown").

use crate::TextEnding;
use crate::lines::Extras;
use crate::types::{Affinity, BoxAlign, RichText, SpanStyle, TextPosition};
use std::ops::Range;

/// Placeholder Parley requires at every inline box.
pub(crate) const BOX_CHAR: char = '\u{FFFC}';
const BOX_LEN: usize = BOX_CHAR.len_utf8();
pub(crate) const ELLIPSIS: &str = "\u{2026}";

/// What stands where text was cut off.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark<'a> {
    pub text: &'a str,
    /// Laid over the style of the character before it.
    pub style: Option<&'a SpanStyle>,
}

impl<'a> Mark<'a> {
    pub fn of(options: Option<&'a crate::TextOptions>) -> Self {
        match options.and_then(|o| o.ending.as_ref()) {
            Some(TextEnding::Text(text, style)) => Mark {
                // It ends one line and has only that.
                text: text.split('\n').next().unwrap_or_default(),
                style: Some(style),
            },
            Some(TextEnding::Fade(_)) => Mark {
                text: "",
                style: None,
            },
            None => Mark {
                text: ELLIPSIS,
                style: None,
            },
        }
    }

    /// The style of the mark behind text in `before`.
    pub fn over(&self, mut before: SpanStyle) -> SpanStyle {
        if let Some(style) = self.style {
            merge(&mut before, style);
        }
        before
    }
}

/// A run of bytes with one effective style.
#[derive(Clone, Debug)]
pub(crate) struct Segment {
    pub range: Range<usize>,
    pub style: SpanStyle,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BoxAt {
    pub at: usize,
    pub id: u64,
    pub width: f32,
    pub height: f32,
    pub align: BoxAlign,
    pub tab: Option<f32>,
    pub ruby_edge: Option<bool>,
}

/// Text ready to shape: segments are sorted, disjoint and cover all of it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Source {
    pub text: String,
    pub segments: Vec<Segment>,
    /// Sorted by position.
    pub boxes: Vec<BoxAt>,
}

/// Maps between user and full byte indices.
#[derive(Clone, Debug, Default)]
pub(crate) struct BoxMap {
    /// User indices of the boxes, sorted.
    user: Vec<usize>,
    pub(crate) display: Vec<Vec<Replacement>>,
    pub(crate) extras: Option<std::sync::Arc<Extras>>,
}

impl BoxMap {
    /// Ids and intervals of the boxes that stand for tabs, sorted by id.
    pub fn tabs(&self) -> &[(u64, f32)] {
        self.extras.as_ref().map_or(&[], |e| &e.tabs)
    }

    /// Whether this box stands at a side of the paragraph.
    pub fn is_side(&self, id: u64) -> bool {
        let extras = self.extras.as_ref();
        extras.is_some_and(|e| e.sides.iter().any(|s| s.id == id))
    }

    pub fn to_full(&self, index: usize, affinity: Affinity) -> usize {
        let before = match affinity {
            Affinity::Downstream => self.user.partition_point(|&at| at <= index),
            Affinity::Upstream => self.user.partition_point(|&at| at < index),
        };
        self.display
            .iter()
            .fold(index + before * BOX_LEN, |i, map| to_display(map, i))
    }

    pub fn to_user(&self, index: usize) -> usize {
        let index = self.untransform(index);
        // The box number n sits at full index user[n] + n * BOX_LEN.
        let mut before = 0;
        for (n, &at) in self.user.iter().enumerate() {
            if at + n * BOX_LEN < index {
                before = n + 1;
            }
        }
        index.saturating_sub(before * BOX_LEN)
    }

    pub(crate) fn untransform(&self, index: usize) -> usize {
        self.display.iter().rev().fold(index, |index, map| {
            let i = map.partition_point(|r| r.shown.end <= index);
            if let Some(r) = map.get(i)
                && r.shown.contains(&index)
            {
                return r.original.start;
            }
            let prior = i.checked_sub(1).map(|p| &map[p]);
            prior.map_or(index, |r| r.original.end + index - r.shown.end)
        })
    }

    pub(crate) fn push_display(&mut self, map: Vec<Replacement>) {
        if !map.is_empty() {
            self.display.push(map);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Replacement {
    original: Range<usize>,
    shown: Range<usize>,
}

fn to_display(changes: &[Replacement], index: usize) -> usize {
    let i = changes.partition_point(|r| r.original.end <= index);
    if let Some(r) = changes.get(i)
        && r.original.contains(&index)
    {
        return r.shown.start;
    }
    let prior = i.checked_sub(1).map(|p| &changes[p]);
    prior.map_or(index, |r| r.shown.end + index - r.original.end)
}

/// Builds the full text from caller input, clamping every index to a character boundary.
pub(crate) fn prepare(rich: &RichText) -> (Source, BoxMap) {
    let text = rich.text.as_str();
    if rich.spans.is_empty() && rich.boxes.is_empty() {
        let segments = if text.is_empty() {
            Vec::new()
        } else {
            vec![Segment {
                range: 0..text.len(),
                style: SpanStyle::default(),
            }]
        };
        return (
            Source {
                text: text.to_owned(),
                segments,
                boxes: Vec::new(),
            },
            BoxMap::default(),
        );
    }
    let clamp = |i: usize| text.floor_char_boundary(i.min(text.len()));

    let mut sorted: Vec<usize> = (0..rich.boxes.len()).collect();
    sorted.sort_by_key(|&i| clamp(rich.boxes[i].index));
    // A box at an object replacement character takes its place; others add one.
    let mut order = Vec::with_capacity(sorted.len());
    let mut taken = None;
    for i in sorted {
        let at = clamp(rich.boxes[i].index);
        let replaces = taken != Some(at) && text[at..].starts_with(BOX_CHAR);
        if replaces {
            taken = Some(at);
        }
        order.push((i, at, replaces));
    }
    let map = BoxMap {
        user: order
            .iter()
            .filter(|(_, _, replaces)| !replaces)
            .map(|&(_, at, _)| at)
            .collect(),
        ..BoxMap::default()
    };

    let mut full = String::with_capacity(text.len() + order.len() * BOX_LEN);
    let mut boxes = Vec::with_capacity(order.len());
    let mut copied = 0;
    for (i, at, replaces) in order {
        full.push_str(&text[copied..at]);
        copied = if replaces { at + BOX_LEN } else { at };
        let b = &rich.boxes[i];
        boxes.push(BoxAt {
            at: full.len(),
            id: b.id,
            width: sane(b.width),
            height: sane(b.height),
            tab: None,
            ruby_edge: None,
            align: match b.align {
                BoxAlign::OwnBaseline(at) => BoxAlign::OwnBaseline(sane(at)),
                BoxAlign::Raised { baseline, by } => BoxAlign::Raised {
                    baseline: sane(baseline),
                    by: if by.is_finite() {
                        by.clamp(-4096.0, 4096.0)
                    } else {
                        0.0
                    },
                },
                other => other,
            },
        });
        full.push(BOX_CHAR);
    }
    full.push_str(&text[copied..]);

    let spans: Vec<(Range<usize>, &SpanStyle)> = rich
        .spans
        .iter()
        .filter_map(|span| {
            let (start, end) = (clamp(span.range.start), clamp(span.range.end));
            (start < end).then(|| {
                let start = map.to_full(start, Affinity::Downstream);
                let end = map.to_full(end, Affinity::Upstream);
                (start..end.max(start), &span.style)
            })
        })
        .collect();

    let mut bounds = vec![0, full.len()];
    bounds.extend(spans.iter().flat_map(|(r, _)| [r.start, r.end]));
    bounds.sort_unstable();
    bounds.dedup();
    let segments = bounds
        .windows(2)
        .map(|w| {
            let mut style = SpanStyle::default();
            for (range, over) in &spans {
                if range.start <= w[0] && w[1] <= range.end {
                    merge(&mut style, over);
                }
            }
            Segment {
                range: w[0]..w[1],
                style,
            }
        })
        .collect();

    (
        Source {
            text: full,
            segments,
            boxes,
        },
        map,
    )
}

fn sane(length: f32) -> f32 {
    if length.is_finite() {
        length.max(0.0)
    } else {
        0.0
    }
}

fn merge(base: &mut SpanStyle, over: &SpanStyle) {
    base.color = over.color.or(base.color);
    base.background = over.background.or(base.background);
    base.weight = over.weight.or(base.weight);
    base.italic = over.italic.or(base.italic);
    base.size = over.size.or(base.size);
    base.family = over.family.clone().or(base.family.take());
    base.underline = over.underline.or(base.underline);
    base.strikethrough = over.strikethrough.or(base.strikethrough);
    base.letter_spacing = over.letter_spacing.or(base.letter_spacing);
    base.link = over.link.or(base.link);
    base.paint_group = over.paint_group.or(base.paint_group);
    if let Some(options) = &mut base.options {
        if over.underline.is_some() && options.underline.is_some() {
            std::sync::Arc::make_mut(options).underline = None;
        }
        if over.strikethrough.is_some() && options.strikethrough.is_some() {
            std::sync::Arc::make_mut(options).strikethrough = None;
        }
    }
    base.options = crate::TextOptions::inherit(&base.options, &over.options);
}

impl Source {
    pub(crate) fn space_after(&mut self, gaps: Vec<(Range<usize>, f32)>) {
        if gaps.is_empty() {
            return;
        }
        let mut gaps = gaps.into_iter().peekable();
        let mut segments = Vec::with_capacity(self.segments.len());
        for mut segment in std::mem::take(&mut self.segments) {
            while let Some((gap, spacing)) = gaps.next_if(|(gap, _)| gap.start < segment.range.end)
            {
                if segment.range.start < gap.start {
                    segments.push(Segment {
                        range: segment.range.start..gap.start,
                        style: segment.style.clone(),
                    });
                }
                let end = gap.end.min(segment.range.end);
                let mut style = segment.style.clone();
                style.letter_spacing = Some(spacing);
                segments.push(Segment {
                    range: gap.start..end,
                    style,
                });
                segment.range.start = end;
            }
            if !segment.range.is_empty() {
                segments.push(segment);
            }
        }
        self.segments = segments;
    }

    /// Rewrites displayed characters while keeping source positions and inline boxes aligned.
    pub(crate) fn rewrite(
        &mut self,
        mut change: impl FnMut(usize, char, &SpanStyle) -> Option<(String, Option<f32>)>,
    ) -> Vec<Replacement> {
        let mut output = String::with_capacity(self.text.len());
        let mut segments: Vec<Segment> = Vec::new();
        let mut changes = Vec::new();
        for segment in &self.segments {
            for (relative, ch) in self.text[segment.range.clone()].char_indices() {
                let index = segment.range.start + relative;
                let start = output.len();
                let mut style = segment.style.clone();
                if let Some((replacement, size)) = change(index, ch, &style) {
                    output.push_str(&replacement);
                    if ch.len_utf8() != replacement.len() || replacement.chars().count() != 1 {
                        changes.push(Replacement {
                            original: index..index + ch.len_utf8(),
                            shown: start..output.len(),
                        });
                    }
                    style.size = size.or(style.size);
                } else {
                    output.push(ch);
                }
                if let Some(previous) = segments.last_mut()
                    && previous.style == style
                {
                    previous.range.end = output.len();
                } else {
                    segments.push(Segment {
                        range: start..output.len(),
                        style,
                    });
                }
            }
        }
        for b in &mut self.boxes {
            b.at = to_display(&changes, b.at);
        }
        self.text = output;
        self.segments = segments;
        changes
    }

    /// Creates invisible inline objects for set-width tabs and returns their stop intervals.
    pub(crate) fn prepare_tabs(&mut self, base: &crate::TextStyle, map: &mut BoxMap) {
        if !self.text.contains('\t') {
            return;
        }
        let default = base.options.as_ref().and_then(|o| o.tab_width);
        let mut tabs = Vec::new();
        let used: std::collections::HashSet<_> = self.boxes.iter().map(|b| b.id).collect();
        let mut ids = (0..=u64::MAX).rev().filter(|id| !used.contains(id));
        let changes = self.rewrite(|at, ch, span| {
            let width = span
                .options
                .as_ref()
                .and_then(|o| o.tab_width)
                .or(default)?;
            if ch != '\t' || !width.is_finite() || width <= 0.0 {
                return None;
            }
            tabs.push((at, ids.next()?, width.clamp(1.0, 4096.0)));
            Some((BOX_CHAR.to_string(), None))
        });
        self.boxes
            .extend(tabs.into_iter().map(|(at, id, width)| BoxAt {
                at: to_display(&changes, at),
                id,
                width,
                height: 0.0,
                align: BoxAlign::Baseline,
                tab: Some(width),
                ruby_edge: None,
            }));
        self.boxes.sort_unstable_by_key(|b| b.at);
        map.push_display(changes);
    }

    pub(crate) fn tab_stops(&self) -> Vec<(u64, f32)> {
        let mut tabs: Vec<_> = self
            .boxes
            .iter()
            .filter_map(|b| Some((b.id, b.tab?)))
            .collect();
        tabs.sort_unstable_by_key(|&(id, _)| id);
        tabs
    }

    /// The part of the source in `range`, optionally followed by a mark, which takes
    /// the style of the character before it and its own over that.
    pub fn slice(&self, range: Range<usize>, mark: Option<Mark<'_>>) -> Source {
        let mut text = self.text[range.clone()].to_owned();
        let kept = text.len();
        let mark = mark.filter(|m| !m.text.is_empty());
        if let Some(mark) = mark {
            text.push_str(mark.text);
        }
        let mut segments: Vec<Segment> = self
            .segments
            .iter()
            .filter_map(|s| {
                let start = s.range.start.max(range.start);
                let end = s.range.end.min(range.end);
                (start < end).then(|| Segment {
                    range: start - range.start..end - range.start,
                    style: s.style.clone(),
                })
            })
            .collect();
        if let Some(mark) = mark {
            match segments.last_mut() {
                Some(last) if mark.style.is_none() => last.range.end = text.len(),
                last => {
                    let before =
                        last.map_or_else(|| self.style_at(range.start), |s| s.style.clone());
                    segments.push(Segment {
                        range: kept..text.len(),
                        style: mark.over(before),
                    });
                }
            }
        }
        let boxes = self
            .boxes
            .iter()
            .filter(|b| b.at >= range.start && b.at < range.end)
            .map(|b| BoxAt {
                at: b.at - range.start,
                ..*b
            })
            .collect();
        Source {
            text,
            segments,
            boxes,
        }
    }

    pub(crate) fn style_at(&self, index: usize) -> SpanStyle {
        self.style_at_ref(index).cloned().unwrap_or_default()
    }

    pub(crate) fn style_at_ref(&self, index: usize) -> Option<&SpanStyle> {
        let n = self.segments.partition_point(|s| s.range.end <= index);
        self.segments
            .get(n)
            .or(self.segments.last())
            .map(|s| &s.style)
    }

    /// Appends another source, keeping its styles and boxes.
    pub fn append(&mut self, other: Source) {
        let offset = self.text.len();
        self.text.push_str(&other.text);
        self.segments
            .extend(other.segments.into_iter().map(|mut s| {
                s.range = s.range.start + offset..s.range.end + offset;
                s
            }));
        self.boxes.extend(other.boxes.into_iter().map(|mut b| {
            b.at += offset;
            b
        }));
    }
}

/// Byte ranges of the full text that were removed, sorted, and the length of the mark that
/// stands in.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cuts(pub Vec<(Range<usize>, usize)>);

impl Cuts {
    pub fn to_shown(&self, index: usize) -> usize {
        let (mut removed, mut added) = (0, 0);
        for &(ref cut, mark) in &self.0 {
            if index <= cut.start {
                break;
            }
            if index < cut.end {
                return cut.start + added - removed;
            }
            removed += cut.len();
            added += mark;
        }
        index + added - removed
    }

    /// Whether the shown byte `index` belongs to a mark.
    pub fn in_mark(&self, index: usize) -> bool {
        self.0.iter().any(|(cut, mark)| {
            let start = self.to_shown(cut.start);
            (start..start + mark).contains(&index)
        })
    }

    pub fn paint_index(&self, index: usize) -> usize {
        let (mut removed, mut added) = (0, 0);
        for &(ref cut, mark) in &self.0 {
            let start = cut.start + added - removed;
            let len = mark;
            if index < start {
                break;
            }
            if index < start + len {
                return cut.start.saturating_sub(1);
            }
            removed += cut.len();
            added += len;
        }
        index + removed - added
    }

    pub fn to_full(&self, position: TextPosition) -> TextPosition {
        let index = position.index;
        let (mut removed, mut added) = (0, 0);
        for &(ref cut, mark) in &self.0 {
            let start = cut.start + added - removed;
            let length = mark;
            if index <= start {
                break;
            }
            if index < start + length {
                return TextPosition::downstream(cut.start);
            }
            if index == start + length {
                return TextPosition::upstream(cut.end);
            }
            removed += cut.len();
            added += length;
        }
        TextPosition::new(index + removed - added, position.affinity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_indices_round_trip() {
        let rich = RichText::new("abcd").with_box(2, 1, 4.0, 4.0);
        let (source, map) = prepare(&rich);
        assert_eq!(source.text, "ab\u{FFFC}cd");
        for index in 0..=4 {
            for affinity in [Affinity::Downstream, Affinity::Upstream] {
                assert_eq!(map.to_user(map.to_full(index, affinity)), index);
            }
        }
        assert_eq!(map.to_full(2, Affinity::Upstream), 2);
        assert_eq!(map.to_full(2, Affinity::Downstream), 5);
    }

    #[test]
    fn cuts_map_both_ways() {
        let cuts = Cuts(vec![(2..6, 3), (8..20, 3)]);
        assert_eq!(cuts.to_shown(1), 1);
        assert_eq!(cuts.to_shown(4), 2);
        assert_eq!(cuts.to_shown(6), 5);
        assert_eq!(cuts.to_shown(8), 7);
        assert_eq!(cuts.to_shown(20), 10);
        assert_eq!(cuts.to_full(TextPosition::downstream(6)).index, 7);
        assert_eq!(cuts.to_full(TextPosition::upstream(10)).index, 20);
    }

    #[test]
    fn later_spans_win_and_the_ellipsis_keeps_the_last_style() {
        let bold = SpanStyle {
            weight: Some(700),
            ..Default::default()
        };
        let italic = SpanStyle {
            italic: Some(true),
            weight: Some(300),
            ..Default::default()
        };
        let rich = RichText::new("abcdef")
            .with_span(0..4, bold)
            .with_span(2..99, italic);
        let (source, _) = prepare(&rich);
        let weights: Vec<_> = source.segments.iter().map(|s| s.style.weight).collect();
        assert_eq!(weights, [Some(700), Some(300), Some(300)]);
        let cut = source.slice(0..2, Some(Mark::of(None)));
        assert_eq!(cut.text, "ab\u{2026}");
        assert_eq!(cut.segments.len(), 1);
        assert_eq!(cut.segments[0].range, 0..5);
        assert_eq!(cut.segments[0].style.weight, Some(700));
    }
}
