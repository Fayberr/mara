//! Where an inline box stands: its baseline, derived from the font around it.

use crate::shape::Shaper;
use crate::source::BoxAt;
use crate::types::{BoxAlign, SpanStyle};
use parley::VerticalAlign;
use skrifa::MetadataProvider;
use std::collections::HashMap;

/// The metrics of a line of one style, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LineBox {
    /// From the baseline to the top of the line.
    pub over: f32,
    /// From the baseline to the bottom of the line.
    pub under: f32,
    pub x_height: f32,
    pub cap_height: f32,
}

/// What a style's line box depends on.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct LineKey {
    family: Option<String>,
    size: u32,
    weight: u16,
    italic: bool,
    line_height: (u8, u32),
    scale: u32,
}

pub(crate) type LineBoxes = HashMap<LineKey, LineBox>;

/// Apps that animate font sizes must not grow this without end.
const MAX_STYLES: usize = 64;

impl Shaper<'_> {
    /// The baseline below the box's top, in physical pixels, and how parley should place it.
    pub(crate) fn place_box(
        &mut self,
        b: &BoxAt,
        around: &SpanStyle,
    ) -> (Option<f32>, VerticalAlign) {
        let height = b.height * self.scale;
        let line = match b.align {
            BoxAlign::Raised { baseline, by } => {
                let ascent = ((baseline + by) * self.scale).round();
                return (Some(ascent), VerticalAlign::BASELINE);
            }
            BoxAlign::Middle => {
                let ascent = ((height + self.line_box(around).x_height) / 2.0).round();
                return (Some(ascent), VerticalAlign::BASELINE);
            }
            BoxAlign::Top => return (None, VerticalAlign::TOP),
            BoxAlign::Bottom => return (None, VerticalAlign::BOTTOM),
            _ => self.line_box(around),
        };
        let wanted = match b.align {
            BoxAlign::OwnBaseline(at) => at * self.scale,
            BoxAlign::XHeight => (height + line.x_height) / 2.0,
            BoxAlign::CapHeight => (height + line.cap_height) / 2.0,
            _ => height,
        };
        // Between these the box either stays inside the line, or, when it is taller, covers it
        // and so makes it no taller than the box itself.
        let (a, z) = (line.over, height - line.under);
        let ascent = wanted.round().max(a.min(z)).min(a.max(z));
        (Some(ascent), VerticalAlign::BASELINE)
    }

    pub(crate) fn line_box(&mut self, around: &SpanStyle) -> LineBox {
        let style = self.style;
        let key = LineKey {
            family: around.family.as_ref().map(|f| f.as_str().to_owned()),
            size: around.size.unwrap_or(style.size).to_bits(),
            weight: around.weight.unwrap_or(style.weight),
            italic: around.italic.unwrap_or(style.italic),
            line_height: style.line_height.bits(),
            scale: self.scale.to_bits(),
        };
        if let Some(line) = self.lines.get(&key) {
            return *line;
        }
        let line = self.measure_line(around);
        if self.lines.len() >= MAX_STYLES {
            self.lines.clear();
        }
        self.lines.insert(key, line);
        line
    }

    /// Lays out one letter, so that the numbers are exactly the ones text lines get.
    fn measure_line(&mut self, around: &SpanStyle) -> LineBox {
        let layout = self.probe("x", around);
        let size = around.size.unwrap_or(self.style.size) * self.scale;
        // Only reached without any font at all.
        let mut line_box = LineBox {
            over: size,
            under: size * 0.25,
            x_height: size * 0.5,
            cap_height: size * 0.7,
        };
        let Some(line) = layout.get(0) else {
            return line_box;
        };
        let m = line.metrics();
        line_box.over = m.baseline - m.block_min_coord;
        line_box.under = m.block_max_coord - m.baseline;
        if let Some(run) = line.runs().next() {
            let font = run.font();
            let coords: Vec<_> = run.normalized_coords().to_vec();
            if let Ok(face) = skrifa::FontRef::from_index(font.data.as_ref(), font.index) {
                let coords: Vec<skrifa::instance::NormalizedCoord> = coords
                    .iter()
                    .map(|c| skrifa::instance::NormalizedCoord::from_bits(c.to_bits()))
                    .collect();
                let metrics = face.metrics(
                    skrifa::instance::Size::new(run.font_size()),
                    skrifa::instance::LocationRef::new(&coords),
                );
                // The same estimates browsers use for fonts that do not say.
                line_box.x_height = metrics.x_height.unwrap_or(metrics.ascent * 0.56);
                line_box.cap_height = metrics.cap_height.unwrap_or(metrics.ascent * 0.73);
            }
        }
        line_box
    }
}
