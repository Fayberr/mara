//! Ruby uses two internal inline boxes to reserve room. Parley still owns the
//! base glyphs and their caret positions.

use crate::casing;
use crate::paint::{Note, PaintList};
use crate::shape::{ParleyLayout, Shaper};
use crate::source::{BOX_CHAR, BoxMap, Source, prepare};
use crate::{BoxAlign, InlineBox, RichText, SpanStyle, TextOptions};
use mara_types::{Point, Rect, SharedStr};
use parley::{BaseDirection, PositionedLayoutItem};
use std::ops::Range;
use std::sync::Arc;

/// Which side of horizontal base text carries its reading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RubyPosition {
    /// Above the base.
    #[default]
    Over,
    /// Below the base.
    Under,
}

/// A reading drawn at half the size of the first letter of its base.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ruby {
    /// A single line of reading text.
    pub text: SharedStr,
    /// Where the reading sits.
    pub position: RubyPosition,
}

impl Ruby {
    /// Places a reading above the base.
    pub fn new(text: impl Into<SharedStr>) -> Self {
        Self {
            text: text.into(),
            position: RubyPosition::Over,
        }
    }

    /// Places the reading below the base.
    pub fn under(mut self) -> Self {
        self.position = RubyPosition::Under;
        self
    }
}

impl From<&'static str> for Ruby {
    fn from(text: &'static str) -> Self {
        Self::new(text)
    }
}

impl From<String> for Ruby {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl RichText {
    /// Adds a reading to a base range using original UTF-8 byte positions.
    pub fn with_ruby(self, range: Range<usize>, reading: impl Into<Ruby>) -> Self {
        self.with_span(
            range,
            SpanStyle {
                options: Some(Arc::new(TextOptions {
                    ruby: Some(reading.into()),
                    ..Default::default()
                })),
                ..Default::default()
            },
        )
    }

    /// Readings in source order. The first reading wins when ranges overlap.
    /// Each base must be a nonempty single-line range of whole graphemes without inline boxes.
    pub fn ruby_readings(&self) -> Vec<(Range<usize>, &Ruby)> {
        let mut readings: Vec<_> = self
            .spans
            .iter()
            .filter_map(|s| Some((s.range.clone(), s.style.options.as_ref()?.ruby.as_ref()?)))
            .collect();
        if readings.is_empty() {
            return readings;
        }
        let boundaries: Vec<_> = icu_segmenter::GraphemeClusterSegmenter::new()
            .segment_str(&self.text)
            .collect();
        readings.sort_by_key(|(r, _)| r.start);
        let mut end = 0;
        readings.retain(|(range, ruby)| {
            let valid = range.start >= end
                && range.start < range.end
                && boundaries.binary_search(&range.start).is_ok()
                && boundaries.binary_search(&range.end).is_ok()
                && !self.text[range.clone()]
                    .contains(['\n', '\r', '\u{2028}', '\u{2029}', '\t', BOX_CHAR])
                && !ruby.text.trim().is_empty()
                && !ruby
                    .text
                    .contains(['\n', '\r', '\u{2028}', '\u{2029}', BOX_CHAR])
                && !self
                    .boxes
                    .iter()
                    .any(|b| range.contains(&b.index) && b.index != range.start);
            if valid {
                end = range.end;
            }
            valid
        });
        readings
    }
}

#[derive(Debug)]
pub(crate) struct Slot {
    /// Start and end, numbered downwards from the last unused box ID.
    pub boxes: [InlineBox; 2],
    reading: ParleyLayout,
    text: SharedStr,
    /// Reading baseline relative to the paragraph baseline, both in physical pixels.
    baseline: f32,
}

/// Measures the annotations and inserts the private boxes. BoxMap already knows how to
/// skip such insertions when converting between Parley and source positions.
pub(crate) fn prepare_slots(
    shaper: &mut Shaper<'_>,
    input: &RichText,
    source: &mut Source,
    map: &mut BoxMap,
    direction: BaseDirection,
) -> Vec<Slot> {
    use crate::Affinity::{Downstream, Upstream};
    let readings = input.ruby_readings();
    if readings.is_empty() {
        return Vec::new();
    }
    let mut augmented = input.clone();
    let mut next = (0..=u64::MAX)
        .rev()
        .filter(|id| !input.boxes.iter().any(|b| b.id == *id));
    let mut slots = Vec::with_capacity(readings.len());
    let mut measure_style = shaper.style.clone();
    if let Some(options) = &mut measure_style.options {
        Arc::make_mut(options).indent = None;
    }
    for (range, ruby) in readings {
        let start = map.to_full(range.start, Downstream);
        let end = map.to_full(range.end, Upstream);
        if start >= end {
            continue;
        }
        let mut base_source = source.slice(start..end, None);
        let around = base_source.style_at(0);
        let mut probe = Shaper {
            style: &measure_style,
            fcx: shaper.fcx,
            lcx: shaper.lcx,
            lines: shaper.lines,
            scale: shaper.scale,
            extras: None,
            placed: Default::default(),
        };
        let mut base = probe.shape(&base_source, direction);
        probe.small_caps(&mut base_source, direction, &mut base);
        base.break_all_lines(None);
        let Some(line) = base.get(0) else { continue };
        let m = line.metrics();
        let base_ascent = m.baseline - m.block_min_coord;
        let base_descent = m.block_max_coord - m.baseline;
        let mut reading_style = around;
        let size = reading_style.size.unwrap_or(shaper.style.size);
        reading_style.size = Some(if size.is_finite() { size * 0.5 } else { 8.0 });
        reading_style.background = None;
        reading_style.link = None;
        let opts = reading_style.options.get_or_insert_with(Default::default);
        Arc::make_mut(opts).baseline = Some(crate::TextBaseline::Normal);
        let reading_root = crate::TextStyle {
            size: reading_style.size.unwrap_or(8.0),
            line_height: crate::LineHeight::Normal,
            ..measure_style.clone()
        };
        let reading = Shaper {
            style: &reading_root,
            ..probe
        }
        .probe(&ruby.text, &reading_style);
        let rise = reading.first_baseline().unwrap_or(0.0);
        let fall = (reading.height() - rise).max(0.0);
        let gap = (shaper.scale * 0.5).round();
        let (ascent, descent, baseline) = match ruby.position {
            RubyPosition::Over => (
                base_ascent + gap + rise + fall,
                base_descent,
                -base_ascent - gap - fall,
            ),
            RubyPosition::Under => (
                base_ascent,
                base_descent + gap + rise + fall,
                base_descent + gap + rise,
            ),
        };
        let pad = (reading.width() - base.width()).max(0.0) * 0.5 / shaper.scale;
        let Some(first) = next.next() else { break };
        let Some(last) = next.next() else { break };
        let boxes = [
            InlineBox {
                index: range.start,
                id: first,
                width: pad,
                height: (ascent + descent) / shaper.scale,
                align: BoxAlign::Raised {
                    baseline: ascent / shaper.scale,
                    by: 0.0,
                },
            },
            InlineBox {
                index: range.end,
                id: last,
                width: pad,
                height: 0.0,
                align: BoxAlign::Raised {
                    baseline: 0.0,
                    by: 0.0,
                },
            },
        ];
        augmented.boxes.extend(boxes);
        slots.push(Slot {
            boxes,
            reading,
            baseline,
            text: ruby.text.clone(),
        });
    }

    (*source, *map) = prepare(&augmented);
    for b in &mut source.boxes {
        b.ruby_edge = slots
            .iter()
            .find_map(|s| s.boxes.iter().position(|edge| edge.id == b.id))
            .map(|edge| edge == 0);
    }
    casing::apply(source, map, shaper.style);
    slots
}

/// Appends the readings after the frame has moved the base lines.
pub(crate) fn paint(
    slots: &[Slot],
    layout: &ParleyLayout,
    visible: usize,
    frame: Option<&crate::frame::Frame>,
    fonts: &mut crate::fonts::FontRegistry,
    out: &mut PaintList,
) {
    for (n, line) in layout.lines().take(visible).enumerate() {
        for slot in slots {
            let mut edges = [None; 2];
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(b) = item
                    && let Some(i) = slot.boxes.iter().position(|edge| edge.id == b.id)
                {
                    edges[i] = Some((b.x, b.x + b.width));
                }
            }
            let [Some(a), Some(b)] = edges else { continue };
            let by = frame.map_or(Point::ZERO, |f| f.shift(n));
            let x = by.x + (a.0.min(b.0) + a.1.max(b.1) - slot.reading.width()) * 0.5;
            let y = by.y + line.metrics().baseline + slot.baseline;
            let baseline = slot.reading.first_baseline().unwrap_or(0.0);
            let mut reading = PaintList::collect::<false>(
                &slot.reading,
                1,
                &slot.text,
                fonts,
                None,
                &mut None,
                Note::default(),
            );
            let dy = y - baseline;
            for run in &mut reading.runs {
                run.baseline += dy;
                for glyph in &mut run.glyphs {
                    glyph.x += x;
                }
            }
            for missing in &mut reading.missing {
                missing.baseline += dy;
                missing.x += x;
            }
            out.runs.append(&mut reading.runs);
            out.missing.append(&mut reading.missing);
            let bounds = Rect::new(x, dy, slot.reading.width(), slot.reading.height()).outset(2.0);
            out.shifted_bounds = out.shifted_bounds.union(bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Constraints, Ruby, TextPosition, TextStyle, TextSystem};
    use mara_scene::{Op, Scene};
    use mara_types::{Color, Point};

    fn system() -> TextSystem {
        TextSystem::with_fonts_only(vec![
            include_bytes!("../../../assets/test-fonts/Inter-Regular.ttf").to_vec(),
            include_bytes!("../../../assets/test-fonts/NotoSansHebrew-Regular.ttf").to_vec(),
        ])
    }

    #[test]
    fn ruby_reserves_inline_space_and_uses_source_carets() {
        let mut system = system();
        let style = TextStyle::default();
        for (base, annotated, range) in [("A", "A", 0..1), ("AB", "AB", 0..2), ("אב", "אב", 0..4)]
        {
            let input = annotated.into();
            let plain = system.layout(&input, &style, Constraints::default());
            for reading in [
                Ruby::new("an extended note"),
                Ruby::new("an extended note").under(),
            ] {
                let over = reading.position == super::RubyPosition::Over;
                let layout = system.layout(
                    &input.clone().with_ruby(range.clone(), reading),
                    &style,
                    Constraints::default(),
                );
                assert_eq!(layout.text(), base);
                assert!(layout.size().width > plain.size().width);
                assert!(layout.size().height > plain.size().height);
                assert!(layout.boxes().is_empty());
                assert_eq!(layout.selection_rects(range.clone()).len(), 1);
                let mut scene = Scene::new((160, 64), Color::WHITE);
                layout.paint(Point::ZERO, &mut scene);
                let runs: Vec<_> = scene
                    .ops()
                    .iter()
                    .filter_map(|op| match op {
                        Op::Glyphs(run) => Some(run),
                        _ => None,
                    })
                    .collect();
                assert_eq!(runs.len(), 2);
                assert_eq!(runs[1].size, style.size / 2.0);
                assert_eq!(runs[1].glyphs[0].y < runs[0].glyphs[0].y, over);
            }
        }
        let input = crate::RichText::from("a BC z").with_ruby(2..4, "reading");
        let layout = system.layout(&input, &style, Constraints::width(30.0));
        assert!(
            layout
                .lines()
                .iter()
                .any(|line| line.range.start <= 2 && line.range.end >= 4),
            "{:?}",
            layout.lines()
        );
        let next = layout.visual_step(TextPosition::downstream(2), true);
        assert_eq!(next.index, 3);
    }
}
