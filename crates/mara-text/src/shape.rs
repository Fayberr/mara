//! Feeds a [`Source`] to Parley.

use crate::boxes::LineBoxes;
use crate::lines::{Extras, Guide, Placed, break_guided};
use crate::source::Segment;
use crate::source::Source;
use crate::types::{LineHeight, SpanStyle, TextAlign, TextStyle, TextWrap, WrapStyle};
use crate::{LineBreaks, TextBaseline};
use mara_types::Color;
use parley::layout::IndentOptions;
use parley::setting::Tag;
use parley::{
    Alignment, AlignmentOptions, BaseDirection, Cursor, FontContext, FontFamily, FontFeature,
    FontFeatures, FontStyle, FontVariation, FontVariations, FontWeight, FontWidth, InlineBox,
    LayoutContext, OverflowWrap, RangedBuilder, StyleProperty, TextWrapMode, VerticalAlign,
    WordBreak,
};

const TABULAR_NUMS: &[FontFeature] = &[FontFeature::new(Tag::new(b"tnum"), 1)];
use std::borrow::Cow;

/// What Parley carries per run for us. Runs split wherever it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ink {
    pub color: Color,
    pub background: Option<Color>,
    pub link: Option<u64>,
    /// 0 for the base style, [`OWN_COLOR`] or a [`SpanStyle::paint_group`].
    pub group: u8,
}

/// The [`Ink::group`] of a run whose span chose its own color.
pub(crate) const OWN_COLOR: u8 = u8::MAX;

pub(crate) type ParleyLayout = parley::Layout<Ink>;

/// The largest font size shaped, in physical pixels.
const MAX_SIZE: f32 = 4096.0;

pub(crate) struct Shaper<'a> {
    pub fcx: &'a mut FontContext,
    pub lcx: &'a mut LayoutContext<Ink>,
    pub style: &'a TextStyle,
    pub scale: f32,
    pub lines: &'a mut LineBoxes,
    /// Of the paragraph whose lines are broken.
    pub extras: Option<&'a Extras>,
    /// What the last lines broken stand beside.
    pub placed: Placed,
}

impl<'a> Shaper<'a> {
    /// One line of a letter or sign in the base style, overridden by `around`.
    pub(crate) fn probe(&mut self, letter: &str, around: &SpanStyle) -> ParleyLayout {
        let source = Source {
            text: letter.to_owned(),
            segments: vec![Segment {
                range: 0..letter.len(),
                style: around.clone(),
            }],
            boxes: Vec::new(),
        };
        let mut layout = self.shape(&source, BaseDirection::Auto);
        layout.break_all_lines(None);
        layout
    }

    /// Shapes without breaking lines.
    pub fn shape(&mut self, source: &Source, direction: BaseDirection) -> ParleyLayout {
        // Before the builder takes the font context, since measuring a line needs it too.
        let placed: Vec<_> = source
            .boxes
            .iter()
            .map(|b| {
                if b.tab.is_some() || b.align.is_side() {
                    (Some(0.0), VerticalAlign::BASELINE)
                } else {
                    self.place_box(b, &source.style_at(b.at))
                }
            })
            .collect();
        let style = self.style;
        let scale = self.scale;
        let size = |px: f32| {
            if px.is_finite() {
                px.clamp(0.0, MAX_SIZE / scale)
            } else {
                16.0
            }
        };
        let spacing = |px: f32| if px.is_finite() { px } else { 0.0 };
        let mut builder = self
            .lcx
            .ranged_builder(self.fcx, &source.text, self.scale, true);
        builder.set_base_direction(direction);
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(
            Cow::Borrowed(style.family.as_str()),
        )));
        builder.push_default(StyleProperty::FontSize(size(style.size)));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            style.weight.clamp(1, 1000),
        ))));
        builder.push_default(StyleProperty::FontStyle(italic(style.italic)));
        builder.push_default(StyleProperty::LineHeight(line_height(style.line_height)));
        builder.push_default(StyleProperty::LetterSpacing(spacing(style.letter_spacing)));
        builder.push_default(StyleProperty::Brush(Ink {
            color: style.color,
            background: None,
            link: None,
            group: 0,
        }));
        builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::BreakWord));
        builder.push_default(StyleProperty::TextWrapMode(match style.wrap {
            TextWrap::Wrap => TextWrapMode::Wrap,
            TextWrap::NoWrap => TextWrapMode::NoWrap,
        }));
        if style.tabular_nums {
            builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(
                Cow::Borrowed(TABULAR_NUMS),
            )));
        }

        for segment in &source.segments {
            let s = &segment.style;
            let range = segment.range.clone();
            if let Some(family) = &s.family {
                builder.push(
                    StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(family.as_str()))),
                    range.clone(),
                );
            }
            if style.options.is_some() || s.options.is_some() {
                apply_font_options(&mut builder, s, style, size, range.clone());
            }
            if let Some(breaks) = s
                .options
                .as_ref()
                .and_then(|o| o.breaks)
                .or_else(|| style.options.as_ref().and_then(|o| o.breaks))
            {
                push_breaks(&mut builder, breaks, range.clone());
            }
            if let Some(px) = s
                .options
                .as_ref()
                .and_then(|o| o.word_spacing)
                .or_else(|| style.options.as_ref().and_then(|o| o.word_spacing))
            {
                builder.push(StyleProperty::WordSpacing(spacing(px)), range.clone());
            }
            if crate::emphasis::get(s.options.as_deref(), style.options.as_deref()).is_some() {
                let height =
                    crate::emphasis::height(style.line_height, size(s.size.unwrap_or(style.size)));
                builder.push(StyleProperty::LineHeight(height), range.clone());
            }
            let baseline = s
                .options
                .as_ref()
                .and_then(|o| o.baseline)
                .or_else(|| style.options.as_ref().and_then(|o| o.baseline))
                .unwrap_or_default();
            if let Some((align, factor)) =
                baseline_style(baseline, size(s.size.unwrap_or(style.size)), scale)
            {
                builder.push(StyleProperty::VerticalAlign(align), range.clone());
                builder.push(
                    StyleProperty::FontSize(size(s.size.unwrap_or(style.size) * factor)),
                    range.clone(),
                );
            } else if let Some(px) = s.size {
                builder.push(StyleProperty::FontSize(size(px)), range.clone());
            }
            if let Some(weight) = s.weight {
                let weight = FontWeight::new(f32::from(weight.clamp(1, 1000)));
                builder.push(StyleProperty::FontWeight(weight), range.clone());
            }
            if let Some(on) = s.italic {
                builder.push(StyleProperty::FontStyle(italic(on)), range.clone());
            }
            if let Some(px) = s.letter_spacing {
                builder.push(StyleProperty::LetterSpacing(spacing(px)), range.clone());
            }
            let group = match s.paint_group {
                Some(group) => group.get(),
                None if s.color.is_some() => OWN_COLOR,
                None => 0,
            };
            if s.color.is_some() || s.background.is_some() || s.link.is_some() || group != 0 {
                let ink = Ink {
                    color: s.color.unwrap_or(style.color),
                    background: s.background,
                    link: s.link,
                    group,
                };
                builder.push(StyleProperty::Brush(ink), range);
            }
        }
        // Like other atomic inline content, this group can wrap at its outside edges.
        let mut ruby_start = None;
        for b in &source.boxes {
            match b.ruby_edge {
                Some(true) => ruby_start = Some(b.at),
                Some(false) => {
                    if let Some(start) = ruby_start.take() {
                        builder.push(
                            StyleProperty::TextWrapMode(TextWrapMode::NoWrap),
                            start..b.at,
                        );
                    }
                }
                None => {}
            }
        }
        for (b, (baseline, vertical_align)) in source.boxes.iter().zip(placed) {
            let side = b.align.is_side();
            builder.push_inline_box(InlineBox {
                id: b.id,
                index: b.at,
                // One at the side takes no room in its line.
                width: if side { 0.0 } else { b.width * self.scale },
                height: if side { 0.0 } else { b.height * self.scale },
                baseline,
                vertical_align,
            });
        }
        let mut layout = builder.build(&source.text);
        if let Some(indent) = style.options.as_ref().and_then(|o| o.indent) {
            let (px, hanging) = indent.parts();
            layout.set_text_indent(
                spacing(px) * scale,
                IndentOptions {
                    hanging,
                    ..Default::default()
                },
            );
        }
        layout
    }

    /// Small capitals use the selected face's feature when available. Resolve fallback
    /// after a first shape so that the decision follows font fallback and family overrides.
    pub(crate) fn small_caps(
        &mut self,
        source: &mut Source,
        direction: BaseDirection,
        layout: &mut ParleyLayout,
    ) -> Vec<crate::source::Replacement> {
        if !self
            .style
            .options
            .as_ref()
            .is_some_and(|o| o.small_caps == Some(true))
            && !source.segments.iter().any(|s| {
                s.style
                    .options
                    .as_ref()
                    .is_some_and(|o| o.small_caps == Some(true))
            })
        {
            return Vec::new();
        }

        use skrifa::{FontRef, raw::TableProvider};
        let native = |font: &parley::FontData| {
            FontRef::from_index(font.data.as_ref(), font.index)
                .ok()
                .and_then(|face| face.gsub().ok())
                .and_then(|table| table.feature_list().ok())
                .is_some_and(|list| {
                    list.feature_records()
                        .iter()
                        .any(|r| r.feature_tag() == *b"smcp")
                })
        };
        let mut probe = layout.clone();
        probe.break_all_lines(None);
        let mut synthetic: Vec<_> = probe
            .lines()
            .flat_map(|l| l.runs())
            .filter(|r| !native(r.font()))
            .map(|r| r.text_range())
            .collect();
        synthetic.sort_unstable_by_key(|r| r.start);
        let is_synthetic = |at| {
            let i = synthetic.partition_point(|r| r.end <= at);
            synthetic.get(i).is_some_and(|r| r.contains(&at))
        };
        let mut changed = false;
        let base = self.style;
        let map = source.rewrite(|at, ch, span| {
            let enabled = span
                .options
                .as_ref()
                .and_then(|o| o.small_caps)
                .or_else(|| base.options.as_ref().and_then(|o| o.small_caps))
                .unwrap_or(false);
            if enabled && ch.is_lowercase() && is_synthetic(at) {
                changed = true;
                Some((
                    ch.to_uppercase().collect(),
                    Some(span.size.unwrap_or(base.size) * 0.7),
                ))
            } else {
                None
            }
        });
        if changed {
            *layout = self.shape(source, direction);
        }
        map
    }

    /// Breaks and aligns in place. `max_width` is in physical pixels.
    pub fn break_lines(&mut self, layout: &mut ParleyLayout, max_width: Option<f32>) {
        let align = match self.style.align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
            TextAlign::Left => Alignment::Left,
            TextAlign::Right => Alignment::Right,
            TextAlign::Justify => Alignment::Justify,
        };
        layout.set_alignment(align, AlignmentOptions::default());
        match self.guide() {
            Some(guide) => self.placed = break_guided(layout, guide, max_width, |_| None),
            None => layout.break_all_lines(max_width),
        }
    }

    fn guide(&mut self) -> Option<Guide<'a>> {
        let extras = self.extras.filter(|e| e.guides_lines())?;
        let mut guide = Guide {
            extras,
            line: 0.0,
            capitals: None,
        };
        if !extras.sides.is_empty() {
            let line = self.line_box(&SpanStyle::default());
            guide.line = line.over + line.under;
            let trim = self.style.options.as_ref().and_then(|o| o.trim);
            guide.capitals = trim.is_some_and(|t| t.top()).then_some(line.cap_height);
        }
        Some(guide)
    }

    /// Breaks a freshly shaped candidate, including any tabs that survived the cut.
    pub fn break_source(
        &mut self,
        layout: &mut ParleyLayout,
        source: &Source,
        max_width: Option<f32>,
    ) {
        self.break_lines(layout, max_width);
        if source.boxes.iter().any(|b| b.tab.is_some()) {
            self.adjust_tabs(layout, max_width, &source.tab_stops());
        }
    }

    /// Fits invisible tab objects to their visual positions using the shaped advances.
    /// Rebreaks only the lines when a tab moves a following word across a wrap.
    pub(crate) fn adjust_tabs(
        &mut self,
        layout: &mut ParleyLayout,
        max: Option<f32>,
        tabs: &[(u64, f32)],
    ) {
        if tabs.is_empty() {
            return;
        }
        let search = |id| tabs.binary_search_by_key(&id, |t| t.0).ok();
        let rtl = layout.is_rtl();
        let mut widths = vec![None; tabs.len()];
        // Near a wrap boundary, moving a tab can change its line. Keep the work
        // bounded even for paragraphs whose candidate breaks alternate.
        for _ in 0..8 {
            widths.fill(None);
            for line in layout.lines() {
                let metrics = line.metrics();
                let mut boxes: Vec<_> = line
                    .items()
                    .filter_map(|item| match item {
                        parley::PositionedLayoutItem::InlineBox(b) => search(b.id).map(|i| (i, b)),
                        _ => None,
                    })
                    .collect();
                if rtl {
                    boxes.reverse();
                }
                let mut correction = 0.0;
                for (i, b) in boxes {
                    let step = (tabs[i].1 * self.scale).max(0.01);
                    let left = metrics.offset + metrics.inline_min_coord;
                    let prefix = if rtl {
                        left + metrics.advance - b.x - b.width
                    } else {
                        b.x - left
                    };
                    let at = prefix + metrics.indent + correction;
                    let mut width = step - at.rem_euclid(step);
                    if width < 0.01 {
                        width = step;
                    }
                    correction += width - b.width;
                    if (width - b.width).abs() >= 0.01 {
                        widths[i] = Some(width);
                    }
                }
            }
            if widths.iter().all(Option::is_none) {
                break;
            }
            let edits: Vec<_> = layout
                .inline_boxes()
                .enumerate()
                .filter_map(|(i, b)| Some((i, widths[search(b.id)?]?)))
                .collect();
            for (i, width) in edits {
                layout.edit_inline_box(i, |b| b.width = width);
            }
            self.break_lines(layout, max);
        }
    }

    /// Refines greedy line breaks for [`WrapStyle::Balance`] and [`WrapStyle::Pretty`].
    /// `outer` and `min_content` are in physical pixels.
    pub fn apply_wrap_style(
        &mut self,
        layout: &mut ParleyLayout,
        text: &str,
        outer: f32,
        min_content: f32,
    ) {
        // Lines beside something have no common width to even out.
        if self.style.wrap != TextWrap::Wrap
            || layout.len() < 2
            || self.extras.is_some_and(|e| !e.sides.is_empty())
        {
            return;
        }
        match self.style.wrap_style {
            WrapStyle::Normal => {}
            WrapStyle::Balance => {
                balance_lines(layout, outer, min_content, self.style.align, self.guide());
            }
            WrapStyle::Pretty => {
                pretty_lines(layout, text, outer, self.style.align, self.guide());
            }
        }
    }
}

fn aligned_line_x(outer: f32, line_max: f32, align: TextAlign, rtl: bool) -> f32 {
    let slack = (outer - line_max).max(0.0);
    match align {
        TextAlign::Center => slack * 0.5,
        TextAlign::Right => slack,
        TextAlign::End if !rtl => slack,
        TextAlign::Start if rtl => slack,
        _ => 0.0,
    }
}

/// Breaks lines using `line_max` for wrapping while preserving alignment within `outer`.
fn break_within(
    layout: &mut ParleyLayout,
    outer: f32,
    line_max: f32,
    align: TextAlign,
    guide: Option<Guide<'_>>,
) {
    if let Some(guide) = guide {
        break_guided(layout, guide, Some(outer), |_| Some(line_max));
        return;
    }
    let line_x = aligned_line_x(outer, line_max, align, layout.is_rtl());
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(outer);
    while !breaker.is_done() {
        breaker.state_mut().set_line_x(line_x);
        breaker.state_mut().set_line_max_advance(line_max);
        if breaker.break_next().is_none() {
            break;
        }
    }
    breaker.finish();
}

/// Finds the narrowest wrapping width that keeps the greedy line count, aligning to `outer`.
fn balance_lines(
    layout: &mut ParleyLayout,
    outer: f32,
    min_content: f32,
    align: TextAlign,
    guide: Option<Guide<'_>>,
) {
    const MAX_BALANCED_LINES: usize = 8;
    let target = layout.len();
    if target > MAX_BALANCED_LINES || align == TextAlign::Justify {
        return;
    }
    let mut total = 0.0_f32;
    let mut widest = 0.0_f32;
    for line in layout.lines() {
        let m = line.metrics();
        let w = (m.advance - m.hanging_advance).max(0.0);
        total += w;
        widest = widest.max(w);
    }
    let mut lo = (total / target as f32).max(min_content).max(1.0);
    let mut hi = widest.min(outer);
    if hi <= lo + 1.0 {
        return;
    }
    let mut best = hi;
    let mut trial = layout.clone();
    // Up to 10 halvings lands within ~1 px on typical widths without stalling on long runs.
    for _ in 0..10 {
        if hi - lo <= 1.0 {
            break;
        }
        let mid = (lo + hi) * 0.5;
        trial.clone_from(layout);
        break_within(&mut trial, outer, mid, align, guide);
        if trial.len() <= target && trial_fits(&trial, mid) {
            best = mid;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if best < widest - 0.5 {
        break_within(layout, outer, best, align, guide);
    }
}

fn trial_fits(layout: &ParleyLayout, limit: f32) -> bool {
    layout.lines().all(|line| {
        let m = line.metrics();
        (m.advance - m.hanging_advance) <= limit + 0.5
    })
}

/// Pulls the last word of the penultimate line onto the last line when the last line
/// holds only a single word, without increasing the line count.
fn pretty_lines(
    layout: &mut ParleyLayout,
    text: &str,
    outer: f32,
    align: TextAlign,
    guide: Option<Guide<'_>>,
) {
    if layout.is_rtl() {
        return;
    }
    let target = layout.len();
    let (Some(prev_line), Some(last_line)) = (layout.get(target - 2), layout.get(target - 1))
    else {
        return;
    };
    let last_range = last_line.text_range();
    let prev_range = prev_line.text_range();
    let Some(last_slice) = text.get(last_range) else {
        return;
    };
    let Some(prev_slice) = text.get(prev_range.clone()) else {
        return;
    };
    let last_trimmed = last_slice.trim();
    if last_trimmed.is_empty() || last_trimmed.contains(char::is_whitespace) {
        return;
    }
    if prev_slice.ends_with('\n') {
        return;
    }
    let prev_trimmed = prev_slice.trim_end();
    let Some(split_pos) = prev_trimmed.rfind(char::is_whitespace) else {
        return;
    };
    let before_last_word = prev_trimmed[..split_pos].trim_end();
    if before_last_word.is_empty() {
        return;
    }
    let split_byte = prev_range.start + before_last_word.len();
    let cursor = Cursor::from_byte_index(layout, split_byte, parley::Affinity::Upstream);
    let geo = cursor.geometry(layout, 0.0);
    let prev_m = prev_line.metrics();
    let target_w = (geo.x0 as f32 - prev_m.offset).max(1.0) + 1.0;
    if target_w >= (prev_m.advance - prev_m.hanging_advance) - 0.5 {
        return;
    }
    let mut trial = layout.clone();
    if let Some(guide) = guide {
        break_guided(&mut trial, guide, Some(outer), |line| {
            (line + 2 == target).then_some(target_w)
        });
    } else {
        let mut breaker = trial.break_lines();
        breaker.state_mut().set_layout_max_advance(outer);
        for i in 0..target {
            let line_max = if i + 2 == target { target_w } else { outer };
            let line_x = aligned_line_x(outer, line_max, align, false);
            breaker.state_mut().set_line_x(line_x);
            breaker.state_mut().set_line_max_advance(line_max);
            if breaker.break_next().is_none() {
                break;
            }
        }
        breaker.finish();
    }
    if trial.len() != target {
        return;
    }
    let Some(new_last) = trial.get(target - 1) else {
        return;
    };
    let Some(new_last_slice) = text.get(new_last.text_range()) else {
        return;
    };
    let new_last_trimmed = new_last_slice.trim();
    if new_last_trimmed.contains(char::is_whitespace) {
        *layout = trial;
    }
}

fn push_breaks(
    builder: &mut RangedBuilder<'_, Ink>,
    breaks: LineBreaks,
    range: std::ops::Range<usize>,
) {
    let (word, overflow) = match breaks {
        LineBreaks::Words => (WordBreak::Normal, OverflowWrap::BreakWord),
        LineBreaks::Anywhere => (WordBreak::BreakAll, OverflowWrap::Anywhere),
        LineBreaks::KeepWords => (WordBreak::KeepAll, OverflowWrap::Normal),
        LineBreaks::Never => {
            let property = StyleProperty::TextWrapMode(TextWrapMode::NoWrap);
            return builder.push(property, range);
        }
    };
    builder.push(StyleProperty::WordBreak(word), range.clone());
    builder.push(StyleProperty::OverflowWrap(overflow), range);
}

fn italic(on: bool) -> FontStyle {
    if on {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }
}

fn line_height(height: LineHeight) -> parley::LineHeight {
    match height {
        LineHeight::Factor(f) if f.is_finite() => parley::LineHeight::FontSizeRelative(f.max(0.0)),
        LineHeight::Px(px) if px.is_finite() => parley::LineHeight::Absolute(px.max(0.0)),
        _ => parley::LineHeight::NORMAL,
    }
}

/// The shift and the size factor. Raised and lowered text moves by a part of the text size
/// plus one physical pixel, as in browsers.
fn baseline_style(baseline: TextBaseline, size: f32, scale: f32) -> Option<(VerticalAlign, f32)> {
    match baseline {
        TextBaseline::Shift(px) if px.is_finite() && px != 0.0 => {
            Some((VerticalAlign::length(px.clamp(-MAX_SIZE, MAX_SIZE)), 1.0))
        }
        TextBaseline::Superscript => {
            Some((VerticalAlign::length(size / 3.0 + 1.0 / scale), 5.0 / 6.0))
        }
        TextBaseline::Subscript => {
            Some((VerticalAlign::length(-size / 5.0 - 1.0 / scale), 5.0 / 6.0))
        }
        _ => None,
    }
}

fn apply_font_options(
    builder: &mut RangedBuilder<'_, Ink>,
    span: &SpanStyle,
    base: &TextStyle,
    size: impl Fn(f32) -> f32,
    range: std::ops::Range<usize>,
) {
    let own = span.options.as_deref();
    let inherited = base.options.as_deref();
    let option = |get: fn(&crate::TextOptions) -> Option<bool>| {
        own.and_then(get)
            .or_else(|| inherited.and_then(get))
            .unwrap_or(false)
    };
    if let Some(width) = own
        .and_then(|o| o.font_width)
        .or_else(|| inherited.and_then(|o| o.font_width))
        .filter(|w| w.is_finite() && *w > 0.0)
    {
        builder.push(
            StyleProperty::FontWidth(FontWidth::from_ratio(width)),
            range.clone(),
        );
    }
    let small_caps = option(|o| o.small_caps);
    if let Some(settings) = own
        .and_then(|o| o.font_features.as_deref())
        .or_else(|| inherited.and_then(|o| o.font_features.as_deref()))
        .or_else(|| small_caps.then_some(&[]))
    {
        let mut features = Vec::new();
        if base.tabular_nums {
            features.extend_from_slice(TABULAR_NUMS);
        }
        if small_caps {
            features.push(FontFeature::new(Tag::new(b"smcp"), 1));
        }
        for (tag, value) in settings {
            let tag = Tag::new(tag);
            features.retain(|f| f.tag != tag);
            features.push(FontFeature::new(tag, *value));
        }
        builder.push(
            StyleProperty::FontFeatures(FontFeatures::List(Cow::Owned(features))),
            range.clone(),
        );
    }

    let optical = option(|o| o.optical_sizing);
    let axes = own
        .and_then(|o| o.font_variations.as_deref())
        .or_else(|| inherited.and_then(|o| o.font_variations.as_deref()));
    if optical || axes.is_some() {
        let mut axes: Vec<_> = axes
            .into_iter()
            .flatten()
            .filter(|(_, v)| v.is_finite())
            .map(|(tag, value)| FontVariation::new(Tag::new(tag), *value))
            .collect();
        if optical && !axes.iter().any(|a| a.tag == Tag::new(b"opsz")) {
            let baseline = own
                .and_then(|o| o.baseline)
                .or_else(|| inherited.and_then(|o| o.baseline));
            let factor = baseline
                .and_then(|b| baseline_style(b, 0.0, 1.0))
                .map_or(1.0, |(_, factor)| factor);
            axes.push(FontVariation::new(
                Tag::new(b"opsz"),
                size(span.size.unwrap_or(base.size) * factor),
            ));
        }
        builder.push(
            StyleProperty::FontVariations(FontVariations::List(Cow::Owned(axes))),
            range,
        );
    }
}

#[cfg(test)]
mod font_option_tests {
    use crate::{Constraints, RichText, TextOptions, TextStyle, TextSystem};
    use std::sync::Arc;

    fn system() -> TextSystem {
        let font = include_bytes!("../../../assets/test-fonts/InterVariable.ttf");
        TextSystem::with_fonts_only(vec![font.to_vec()])
    }

    #[test]
    fn features_axes_and_optical_sizing_invalidate_shaping() {
        let mut system = system();
        let style = TextStyle {
            family: "Inter".into(),
            size: 28.0,
            ..Default::default()
        };
        let text = RichText::from("AV 3/4");
        let c = Constraints::default();
        let original = system.layout(&text, &style, c);
        for options in [
            TextOptions {
                font_features: Some(Arc::from([(*b"frac", 1)])),
                ..Default::default()
            },
            TextOptions {
                font_variations: Some(Arc::from([(*b"opsz", 30.0)])),
                ..Default::default()
            },
            TextOptions {
                optical_sizing: Some(true),
                ..Default::default()
            },
        ] {
            let custom = TextStyle {
                options: Some(Arc::new(options)),
                ..style.clone()
            };
            let next = system.relayout(original.clone(), &text, &custom, c);
            assert_ne!(original.size().width, next.size().width);
        }
        assert_eq!(system.shaped_count(), 4);
    }

    #[test]
    fn synthetic_small_caps_keep_the_source_for_selection() {
        let mut system = system();
        let style = TextStyle {
            family: "Inter".into(),
            options: Some(Arc::new(TextOptions {
                small_caps: Some(true),
                ..Default::default()
            })),
            ..Default::default()
        };
        let layout = system.layout(&"Aßz".into(), &style, Constraints::default());
        let crate::layout::Repr::One(data) = &layout.0 else {
            unreachable!()
        };
        assert_eq!(layout.text(), "Aßz");
        assert_eq!(data.paint.runs.len(), 2);
        assert!(data.paint.runs[1].size < data.paint.runs[0].size);
        assert!(layout.selection_rects(1..3)[0].width > 10.0);
    }
}
