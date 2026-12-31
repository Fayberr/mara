//! Line breaking for text that asks for more than words filled into one width: soft hyphens
//! that take room when they show. Plain text never comes here, Parley breaks it in one go.

use crate::paint::PaintRun;
use crate::shape::ParleyLayout;
use parley::layout::BreakReason;
use std::ops::Range;

pub(crate) const SOFT_HYPHEN: char = '\u{AD}';

/// Slack for float noise, in physical pixels.
const NOISE: f32 = 0.005;

/// What a paragraph needs beyond its shaped runs. Most have none of it.
#[derive(Debug, Default)]
pub(crate) struct Extras {
    /// Ids and intervals of the boxes that stand for tabs, sorted by id.
    pub tabs: Vec<(u64, f32)>,
    /// Where each soft hyphen ends in the shaped text, and which of `hyphens` it shows.
    pub soft: Vec<(usize, usize)>,
    /// One for each style that has a soft hyphen in it.
    pub hyphens: Vec<Hyphen>,
}

/// The hyphen of one style, starting at zero.
#[derive(Debug)]
pub(crate) struct Hyphen {
    pub advance: f32,
    pub runs: Vec<PaintRun>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.soft.is_empty()
    }

    /// Whether the lines have to be broken one by one.
    pub fn guides_lines(&self) -> bool {
        !self.soft.is_empty()
    }

    fn hyphen(&self, nth: usize) -> Option<&Hyphen> {
        self.soft.get(nth).and_then(|&(_, h)| self.hyphens.get(h))
    }

    /// The hyphen shown by a line that covers `range` of the shaped text and is not the last.
    pub fn hyphen_after(&self, range: &Range<usize>, reason: BreakReason) -> Option<&Hyphen> {
        if self.soft.is_empty() || reason != BreakReason::Regular {
            return None;
        }
        let nth = self
            .soft
            .binary_search_by_key(&range.end, |&(end, _)| end)
            .ok()?;
        self.hyphen(nth)
    }
}

impl Hyphen {
    /// The runs with the hyphen's left edge at `x`.
    pub fn at(&self, x: f32, baseline: f32) -> impl Iterator<Item = PaintRun> {
        self.runs.iter().map(move |run| {
            let mut run = run.clone();
            run.baseline = baseline;
            for glyph in &mut run.glyphs {
                *glyph = mara_scene::Glyph::new(glyph.id, glyph.x + x, glyph.y);
            }
            run
        })
    }
}

/// How one line is broken: the width it may fill and the room kept beside it for its hyphen.
#[derive(Clone, Copy)]
struct Fit {
    cap: f32,
    room: f32,
}

/// Breaks all lines. `width` is the box the lines are aligned in and `limit` the width each
/// line may fill, by its number; both in physical pixels.
///
/// Where a line ended in the text is only known once all are broken. So this breaks them,
/// makes the first line shorter whose hyphen does not fit, and starts over. Marking the
/// hyphens for the breaker instead would split the shaping there, and with it kerning and
/// joined letters of words that stay whole.
pub(crate) fn break_guided(
    layout: &mut ParleyLayout,
    extras: &Extras,
    width: Option<f32>,
    limit: impl Fn(usize) -> Option<f32>,
) {
    let rtl = layout.is_rtl();
    let outer = width.unwrap_or(f32::MAX);
    let most = |n| limit(n).unwrap_or(outer).min(outer);
    // Of the lines that are settled, and of the one being made shorter.
    let mut fits: Vec<Fit> = Vec::new();
    // That line before: its width and where it ended.
    let mut before: Option<(Fit, usize)> = None;
    loop {
        let mut breaker = layout.break_lines();
        breaker.state_mut().set_layout_max_advance(outer);
        let mut number = 0;
        while !breaker.is_done() {
            let cap = most(number);
            let fit = fits.get(number).copied().unwrap_or(Fit { cap, room: 0.0 });
            let state = breaker.state_mut();
            state.set_line_x(if rtl { fit.room } else { 0.0 });
            state.set_line_max_advance(fit.cap);
            if breaker.break_next().is_none() {
                break;
            }
            if width.is_some() {
                // The text is aligned in what the hyphen leaves.
                breaker.set_prior_line_width(outer - fit.room);
            }
            number += 1;
        }
        breaker.finish();
        if width.is_none() {
            return;
        }

        let mut again = false;
        let first = fits.len() - usize::from(before.is_some());
        for (n, line) in layout.lines().enumerate().skip(first) {
            let tried = fits.get(n).copied();
            let mut fit = tried.unwrap_or(Fit {
                cap: most(n),
                room: 0.0,
            });
            fits.truncate(n);
            let (range, reason) = (line.text_range(), line.break_reason());
            if let Some((old, end)) = before.take()
                && (reason != BreakReason::Regular || range.end >= end)
            {
                // Nowhere else to break: better a hyphen that sticks out.
                fits.push(old);
                again = true;
                break;
            }
            if let Some(hyphen) = extras.hyphen_after(&range, reason) {
                let m = line.metrics();
                let filled = m.advance - m.hanging_advance + m.indent;
                if filled + hyphen.advance > most(n) + NOISE {
                    before = Some((fit, range.end));
                    fit.cap = filled - NOISE * 2.0;
                    fits.push(fit);
                    again = true;
                    break;
                }
                // Alignment moves no break, so the lines after this one stand.
                fit.room = hyphen.advance;
                again = true;
            }
            fits.push(fit);
        }
        if !again {
            return;
        }
    }
}

/// The text without its soft hyphens, as it is copied and read aloud.
///
/// ```
/// assert_eq!(mara_text::without_soft_hyphens("hy\u{AD}phen"), "hyphen");
/// ```
pub fn without_soft_hyphens(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains(SOFT_HYPHEN) {
        text.replace(SOFT_HYPHEN, "").into()
    } else {
        text.into()
    }
}

/// The byte ranges where `needle` stands in `text`, one after the other, with soft hyphens
/// ignored on both sides. The ranges are those of `text` as it is, ready for a span.
///
/// ```
/// assert_eq!(mara_text::find_in_text("a hy\u{AD}phen", "hyphen"), [2..10]);
/// ```
pub fn find_in_text(text: &str, needle: &str) -> Vec<Range<usize>> {
    let needle = without_soft_hyphens(needle);
    if needle.is_empty() {
        return Vec::new();
    }
    let plain = without_soft_hyphens(text);
    // Byte offsets of the plain text where a soft hyphen was taken out.
    let removed: Vec<usize> = text
        .match_indices(SOFT_HYPHEN)
        .enumerate()
        .map(|(n, (at, _))| at - n * SOFT_HYPHEN.len_utf8())
        .collect();
    plain
        .match_indices(needle.as_ref())
        .map(|(at, found)| {
            let end = at + found.len();
            // Hyphens at the edges stay outside.
            let before = removed.partition_point(|&r| r <= at);
            let inside = removed.partition_point(|&r| r < end);
            at + before * SOFT_HYPHEN.len_utf8()..end + inside.max(before) * SOFT_HYPHEN.len_utf8()
        })
        .collect()
}
