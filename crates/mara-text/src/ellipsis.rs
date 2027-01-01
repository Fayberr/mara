//! Cuts text that does not fit and ends it with an ellipsis or what the style asks for
//! instead, the mark.
//!
//! Candidates are shaped and broken for real, so what is accepted is known to fit: an ellipsis
//! changes kerning, joining and line breaks, which no estimate from the uncut layout covers.

use crate::shape::{ParleyLayout, Shaper};
use crate::source::{Cuts, Mark, Segment, Source};
use crate::types::{SpanStyle, TextWrap};
use icu_segmenter::GraphemeClusterSegmenter;
use parley::{BaseDirection, Cursor};

/// Slack for float noise when comparing widths, in physical pixels.
pub(crate) const FIT_EPSILON: f32 = 0.01;

pub(crate) struct Truncated {
    pub layout: ParleyLayout,
    pub cuts: Cuts,
    /// Not even a lone ellipsis fits, so nothing should be painted.
    pub hidden: bool,
}

/// The width of a line without trailing whitespace.
pub(crate) fn line_width(layout: &ParleyLayout, line: usize) -> f32 {
    layout.get(line).map_or(0.0, |line| {
        let m = line.metrics();
        m.advance - m.hanging_advance + m.indent.max(0.0)
    })
}

/// Returns `None` when everything fits.
pub(crate) fn truncate(
    shaper: &mut Shaper<'_>,
    source: &Source,
    full: &ParleyLayout,
    max_width: Option<f32>,
    max_lines: Option<usize>,
) -> Option<Truncated> {
    let limit = max_lines.unwrap_or(usize::MAX);
    let too_wide = |width: f32| max_width.is_some_and(|max| width > max + FIT_EPSILON);
    let more_lines = full.len() > limit;
    let hang = shaper
        .extras
        .map_or(Default::default(), |extras| extras.hang);
    let overflows = full.lines().take(limit).enumerate().any(|(i, line)| {
        let (left, right) = hang.sides(
            i == 0,
            line.text_range().contains(&hang.last_byte),
            full.is_rtl(),
        );
        too_wide(line_width(full, i) - left - right)
    });
    let direction = if full.is_rtl() {
        BaseDirection::Rtl
    } else {
        BaseDirection::Ltr
    };
    match shaper.style.wrap {
        TextWrap::Wrap if more_lines => Some(clamp_lines(
            shaper, source, full, max_width, limit, direction,
        )),
        TextWrap::NoWrap if more_lines || overflows => {
            Some(per_line(shaper, source, max_width, limit, direction))
        }
        _ => None,
    }
}

/// Wrapped text: one cut so that the prefix and its ellipsis take at most `limit` lines.
fn clamp_lines(
    shaper: &mut Shaper<'_>,
    source: &Source,
    full: &ParleyLayout,
    max_width: Option<f32>,
    limit: usize,
    direction: BaseDirection,
) -> Truncated {
    let mark = Mark::of(shaper.style.options.as_deref());
    let last = full.get(limit - 1);
    // Part of the first word that moved on may still fit with the ellipsis.
    let end = full
        .get(limit)
        .map_or(source.text.len(), |line| line.text_range().end);
    let estimate = last.map_or(end, |line| {
        let m = line.metrics();
        let ellipsis = shaper.style.size * shaper.scale;
        let x = max_width.map_or(f32::MAX, |w| (w - ellipsis).max(0.0));
        let y = (m.block_min_coord + m.block_max_coord) * 0.5;
        Cursor::from_point(full, x, y).index()
    });
    let boundaries = graphemes(&source.text[..end]);
    let mut candidate = |cut: usize| {
        let cut = source.text[..cut].trim_end().len();
        let slice = source.slice(0..cut, Some(mark));
        let mut layout = shaper.shape(&slice, direction);
        shaper.break_source(&mut layout, &slice, max_width);
        let fits = layout.len() <= limit
            && max_width.is_none_or(|max| {
                (0..layout.len()).all(|i| line_width(&layout, i) <= max + FIT_EPSILON)
            });
        fits.then_some((cut, layout))
    };
    match longest_fit(&boundaries, estimate, &mut candidate) {
        Some((cut, layout)) => Truncated {
            layout,
            cuts: Cuts(vec![(cut..source.text.len(), mark.text.len())]),
            hidden: false,
        },
        None => {
            let part = source.slice(0..0, Some(mark));
            let mut layout = shaper.shape(&part, direction);
            shaper.break_source(&mut layout, &part, max_width);
            Truncated {
                layout,
                cuts: Cuts(vec![(0..source.text.len(), mark.text.len())]),
                hidden: true,
            }
        }
    }
}

/// Unwrapped text: every line that overflows gets its own ellipsis, and so does the last line
/// kept when more follow.
fn per_line(
    shaper: &mut Shaper<'_>,
    source: &Source,
    max_width: Option<f32>,
    limit: usize,
    direction: BaseDirection,
) -> Truncated {
    let mark = Mark::of(shaper.style.options.as_deref());
    let mut out = Source::default();
    let mut cuts = Vec::new();
    let mut start = 0;
    let mut number = 0;
    let mut any_shown = false;
    loop {
        let newline = source.text[start..].find('\n').map(|i| start + i);
        let end = newline.unwrap_or(source.text.len());
        let last = number + 1 >= limit && newline.is_some_and(|n| n + 1 < source.text.len());
        let whole = source.slice(start..end, None);
        let mut uncut = shaper.shape(&whole, direction);
        shaper.break_source(&mut uncut, &whole, max_width);
        let too_wide = max_width.is_some_and(|max| line_width(&uncut, 0) > max + FIT_EPSILON);

        if last || too_wide {
            let line_end = start + source.text[start..end].trim_end().len();
            let boundaries: Vec<usize> = graphemes(&source.text[start..line_end])
                .into_iter()
                .map(|i| i + start)
                .collect();
            let estimate = match max_width {
                Some(max) if too_wide => {
                    let x = (max - shaper.style.size * shaper.scale).max(0.0);
                    let y = uncut.height() * 0.5;
                    start + Cursor::from_point(&uncut, x, y).index()
                }
                _ => line_end,
            };
            let mut candidate = |cut: usize| {
                let cut = start + source.text[start..cut].trim_end().len();
                let part = source.slice(start..cut, Some(mark));
                let mut layout = shaper.shape(&part, direction);
                shaper.break_source(&mut layout, &part, max_width);
                max_width
                    .is_none_or(|max| line_width(&layout, 0) <= max + FIT_EPSILON)
                    .then_some((cut, part))
            };
            let removed_to = if last { source.text.len() } else { end };
            match longest_fit(&boundaries, estimate, &mut candidate) {
                Some((cut, part)) => {
                    out.append(part);
                    cuts.push((cut..removed_to, mark.text.len()));
                    any_shown = true;
                }
                None => cuts.push((start..removed_to, 0)),
            }
        } else {
            out.append(whole);
            any_shown = true;
        }

        match newline {
            Some(n) if !last && number + 1 < limit => {
                let at = out.text.len();
                out.text.push('\n');
                out.segments.push(Segment {
                    range: at..at + 1,
                    style: style_at(source, n),
                });
                start = n + 1;
                number += 1;
            }
            _ => break,
        }
    }
    let mut layout = shaper.shape(&out, direction);
    shaper.break_source(&mut layout, &out, max_width);
    Truncated {
        layout,
        cuts: Cuts(cuts),
        hidden: !any_shown,
    }
}

fn style_at(source: &Source, index: usize) -> SpanStyle {
    source
        .segments
        .iter()
        .find(|s| s.range.contains(&index))
        .map(|s| s.style.clone())
        .unwrap_or_default()
}

fn graphemes(text: &str) -> Vec<usize> {
    GraphemeClusterSegmenter::new().segment_str(text).collect()
}

/// The longest of the sorted `cuts` that `try_cut` accepts, assuming that shorter ones fit
/// whenever longer ones do. Starts near `estimate` to keep the number of shaping passes small.
fn longest_fit<T>(
    cuts: &[usize],
    estimate: usize,
    try_cut: &mut impl FnMut(usize) -> Option<T>,
) -> Option<T> {
    let top = cuts.len().checked_sub(1)?;
    let start = cuts.partition_point(|&c| c <= estimate).saturating_sub(1);
    // `good` fits, everything from `bad` on does not.
    let (mut good, mut found, mut bad);
    let mut step = 1;
    if let Some(value) = try_cut(cuts[start]) {
        (good, found, bad) = (start, value, top + 1);
        while good < top {
            let next = (good + step).min(top);
            match try_cut(cuts[next]) {
                Some(value) => (good, found) = (next, value),
                None => {
                    bad = next;
                    break;
                }
            }
            step *= 2;
        }
    } else {
        bad = start;
        loop {
            if bad == 0 {
                return None;
            }
            let next = bad.saturating_sub(step);
            match try_cut(cuts[next]) {
                Some(value) => {
                    (good, found) = (next, value);
                    break;
                }
                None => bad = next,
            }
            step *= 2;
        }
    }
    while bad - good > 1 {
        let middle = good + (bad - good) / 2;
        match try_cut(cuts[middle]) {
            Some(value) => (good, found) = (middle, value),
            None => bad = middle,
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::longest_fit;

    #[test]
    fn finds_the_longest_fit_from_any_estimate() {
        let cuts: Vec<usize> = (0..50).collect();
        for limit in [0, 1, 7, 33, 49] {
            for estimate in [0, 5, 30, 49, 90] {
                let mut calls = 0;
                let found = longest_fit(&cuts, estimate, &mut |c| {
                    calls += 1;
                    (c <= limit).then_some(c)
                });
                assert_eq!(found, Some(limit), "limit {limit} from {estimate}");
                assert!(calls <= 14);
            }
        }
        assert_eq!(longest_fit(&cuts, 10, &mut |_| None::<usize>), None);
    }
}
