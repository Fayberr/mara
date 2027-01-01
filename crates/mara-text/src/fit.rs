use crate::cache::Part;
use crate::{Constraints, RichText, TextLayout, TextStyle, TextSystem, TextWrap};
use std::sync::Arc;

/// Bounds for choosing the largest font size that still fits a text box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFit {
    min: f32,
    max: f32,
    lines: u32,
}

impl TextFit {
    pub(crate) fn bits(self) -> (u32, u32, u32) {
        (self.min.to_bits(), self.max.to_bits(), self.lines)
    }

    /// Fits one line. Sizes are logical pixels.
    pub fn new(min: f32, max: f32) -> Self {
        let clean = |px: f32| {
            if px.is_finite() {
                px.clamp(1.0, 4096.0)
            } else {
                16.0
            }
        };
        let min = clean(min);
        Self {
            min,
            max: clean(max).max(min),
            lines: 1,
        }
    }

    /// The most lines that may be used. Zero means one line.
    pub fn lines(mut self, count: u32) -> Self {
        self.lines = count.max(1);
        self
    }
}

impl TextSystem {
    pub(crate) fn fit_text(
        &mut self,
        text: &RichText,
        style: &TextStyle,
        constraints: Constraints,
        part: Part,
        fit: TextFit,
    ) -> TextLayout {
        let mut style = style.clone();
        if let Some(options) = &mut style.options {
            Arc::make_mut(options).fit = None;
        }
        let wrap = if fit.lines == 1 {
            TextWrap::NoWrap
        } else {
            TextWrap::Wrap
        };
        style.wrap = wrap;
        let original = style.size;
        let mut scaled = (!text.spans.is_empty()).then(|| text.clone());
        let mut at = |system: &mut Self, size: f32, measure: bool| {
            style.size = size;
            if let Some(scaled) = &mut scaled {
                let ratio = if original > 0.0 && original.is_finite() {
                    size / original
                } else {
                    1.0
                };
                for (span, initial) in scaled.spans.iter_mut().zip(&text.spans) {
                    span.style.size = initial.style.size.map(|px| px * ratio);
                }
            }
            if measure {
                let probe = TextStyle {
                    wrap,
                    max_lines: None,
                    ellipsis: false,
                    ..style.clone()
                };
                system.layout_part(scaled.as_ref().unwrap_or(text), &probe, constraints, part)
            } else {
                system.layout_part(scaled.as_ref().unwrap_or(text), &style, constraints, part)
            }
        };
        let Some(width) = constraints.max_width else {
            return at(self, fit.max, false);
        };
        let fits = |layout: TextLayout| {
            layout.size().width <= width + 0.01 / constraints.scale
                && layout.lines().len() <= fit.lines as usize
        };
        let size = if fits(at(self, fit.max, true)) {
            fit.max
        } else {
            let (mut lo, mut hi) = (fit.min, fit.max);
            while hi - lo > 1.0 / 64.0 {
                let mid = (lo + hi) * 0.5;
                if fits(at(self, mid, true)) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        at(self, size, false)
    }
}
