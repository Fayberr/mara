//! Line breaking for text that asks for more than words filled into one width: soft hyphens
//! that take room when they show, and boxes the text flows around. Plain text never comes here, Parley breaks it in one go.

use crate::ellipsis::FIT_EPSILON;
use crate::paint::PaintRun;
use crate::shape::ParleyLayout;
use mara_types::Rect;
use parley::layout::{BreakReason, YieldData};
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
    /// The boxes that text flows around.
    pub sides: Vec<Side>,
    pub ruby: Vec<crate::ruby::Slot>,
    pub hang: crate::spacing::Hang,
}

/// The hyphen of one style, starting at zero.
#[derive(Debug)]
pub(crate) struct Hyphen {
    pub advance: f32,
    pub runs: Vec<PaintRun>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
            && self.soft.is_empty()
            && self.sides.is_empty()
            && self.ruby.is_empty()
            && !self.hang.active()
    }

    /// Whether the lines have to be broken one by one.
    pub fn guides_lines(&self) -> bool {
        !self.soft.is_empty() || !self.sides.is_empty() || self.hang.active()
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

/// A box at the side of the paragraph, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    pub id: u64,
    pub width: f32,
    pub height: f32,
    /// Where lines end instead of where they start.
    pub end: bool,
}

/// A [`Side`] beside the lines.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedSide {
    pub id: u64,
    /// The line it starts at, or the number of lines if it is below all of them.
    pub line: usize,
    pub rect: Rect,
    left: bool,
}

/// What stands beside the lines, in physical pixels.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placed {
    pub sides: Vec<PlacedSide>,
    /// The left and right edge each line has to itself. Empty without boxes at the sides.
    pub rooms: Vec<(f32, f32)>,
    /// The width of all of it.
    pub outer: f32,
}

impl Placed {
    /// The free stretch between two heights.
    pub fn room(&self, top: f32, bottom: f32) -> (f32, f32) {
        let beside = self
            .sides
            .iter()
            .filter(|s| s.rect.y < bottom && s.rect.bottom() > top);
        beside.fold((0.0, self.outer), |(left, right), s| {
            if s.left {
                (s.rect.right().max(left), right)
            } else {
                (left, s.rect.x.min(right))
            }
        })
    }

    /// Where the next of the boxes ends that reach below `y`.
    fn next_end(&self, y: f32) -> Option<f32> {
        let ends = self.sides.iter().map(|s| s.rect.bottom());
        ends.filter(|&end| end > y).min_by(f32::total_cmp)
    }

    /// Puts a box at its side, at `y` or as soon below as it fits beside the others.
    fn put(&mut self, side: Side, line: usize, y: f32, rtl: bool) {
        // None stands higher than one that came before it.
        let mut top = self.sides.last().map_or(y, |last| last.rect.y.max(y));
        let (left, right) = loop {
            let (left, right) = self.room(top, top + 1.0);
            if side.width <= right - left + NOISE {
                break (left, right);
            }
            match self.next_end(top) {
                Some(end) => top = end,
                None => break (left, right),
            }
        };
        let at_left = side.end == rtl;
        let x = if at_left { left } else { right - side.width };
        self.sides.push(PlacedSide {
            id: side.id,
            line,
            rect: Rect::new(x, top, side.width, side.height),
            left: at_left,
        });
    }
}

/// How the lines of one paragraph are broken.
#[derive(Clone, Copy)]
pub(crate) struct Guide<'a> {
    pub extras: &'a Extras,
    /// The height of a line in physical pixels, to tell which boxes it stands beside.
    pub line: f32,
    /// How high capitals reach above the baseline, if the space above them is taken away.
    pub capitals: Option<f32>,
}

/// Breaks all lines. `width` is the box the lines are aligned in and `limit` the width each
/// line may fill, by its number; both in physical pixels.
pub(crate) fn break_guided(
    layout: &mut ParleyLayout,
    guide: Guide<'_>,
    width: Option<f32>,
    limit: impl Fn(usize) -> Option<f32>,
) -> Placed {
    let extras = guide.extras;
    let width = width.or_else(|| extras.hang.active().then_some(extras.hang.natural.ceil()));
    let mut anchors: Vec<(usize, Side)> = layout
        .inline_boxes()
        .filter_map(|b| Some((b.index, *extras.sides.iter().find(|s| s.id == b.id)?)))
        .collect();
    if anchors.is_empty() {
        return break_beside(layout, extras, width, &limit, &[], guide.line, 0.0);
    }
    anchors.sort_by_key(|a| a.0);
    let width = width.unwrap_or_else(|| {
        layout.break_all_lines(None);
        let longest = (0..layout.len())
            .map(|n| crate::ellipsis::line_width(layout, n))
            .fold(0.0, f32::max);
        // Room for the longest line even if all of them are beside it.
        (longest + anchors.iter().map(|a| a.1.width).sum::<f32>()).ceil() + FIT_EPSILON
    });
    // Which line a box starts at depends on the boxes before it.
    let mut sides: Vec<(usize, Side)> = Vec::new();
    let mut lift = 0.0;
    for (at, side) in anchors {
        break_beside(
            layout,
            extras,
            Some(width),
            &limit,
            &sides,
            guide.line,
            lift,
        );
        if let (Some(capitals), Some(first)) = (guide.capitals, layout.get(0)) {
            lift = first.metrics().baseline - capitals.round();
        }
        let line = layout.lines().position(|l| l.text_range().start >= at);
        sides.push((line.unwrap_or(layout.len()), side));
    }
    break_beside(
        layout,
        extras,
        Some(width),
        &limit,
        &sides,
        guide.line,
        lift,
    )
}

/// Breaks the lines beside boxes that start at the given lines, the first of them `lift`
/// lower than the line.
///
/// Where a line ended in the text is only known once all are broken. So this breaks them,
/// makes the first line shorter whose hyphen does not fit, and starts over. Marking the
/// hyphens for the breaker instead would split the shaping there, and with it kerning and
/// joined letters of words that stay whole.
fn break_beside(
    layout: &mut ParleyLayout,
    extras: &Extras,
    width: Option<f32>,
    limit: &impl Fn(usize) -> Option<f32>,
    sides: &[(usize, Side)],
    line_height: f32,
    lift: f32,
) -> Placed {
    let rtl = layout.is_rtl();
    let outer = width.unwrap_or(f32::MAX);
    // Of the lines that are settled, and of the one being made shorter.
    let mut fits: Vec<Fit> = Vec::new();
    // That line before: its width and where it ended.
    let mut before: Option<(Fit, usize)> = None;
    loop {
        // Lines have a little slack for rounding, which is not a place for a box.
        let edge = if sides.is_empty() {
            outer
        } else {
            outer - FIT_EPSILON
        };
        let mut placed = Placed {
            outer: edge,
            ..Placed::default()
        };
        let mut waiting = sides.iter().peekable();
        let mut breaker = layout.break_lines();
        breaker
            .state_mut()
            .set_layout_max_advance(outer + extras.hang.start + extras.hang.end);
        let mut number = 0;
        while !breaker.is_done() {
            let mut y = breaker.state().line_y() as f32;
            while let Some((line, side)) = waiting.next_if(|s| s.0 <= number) {
                let top = if number == 0 { lift } else { y };
                placed.put(*side, *line, top, rtl);
            }
            let start = (!placed.sides.is_empty()).then(|| breaker.state().clone());
            loop {
                let (left, right) = if start.is_some() {
                    let (left, right) = placed.room(y, y + line_height);
                    (left, if right == edge { outer } else { right })
                } else {
                    (0.0, outer)
                };
                let cap = limit(number).unwrap_or(outer).min(right - left).max(0.0);
                let fit = fits.get(number).copied().unwrap_or(Fit { cap, room: 0.0 });
                let hang = extras.hang;
                let end = hang.end > 0.0 && right - left == outer;
                let original = end.then(|| breaker.state().clone());
                let (mut hang_left, mut hang_right) = hang.sides(number == 0, end, rtl);
                let set = |breaker: &mut parley::layout::BreakLines<'_, crate::shape::Ink>,
                           left_hang: f32,
                           right_hang: f32| {
                    let state = breaker.state_mut();
                    state.set_line_x(left - left_hang + if rtl { fit.room } else { 0.0 });
                    state.set_line_max_advance(fit.cap + left_hang + right_hang);
                    if start.is_some() {
                        state.set_line_y(f64::from(y));
                    }
                    breaker.break_next()
                };
                let mut broken = set(&mut breaker, hang_left, hang_right);
                if let Some(original) = original
                    && !matches!(&broken, Some(YieldData::LineBreak(line)) if line.reason == BreakReason::None)
                {
                    breaker.revert_to(original);
                    (hang_left, hang_right) = hang.sides(number == 0, false, rtl);
                    broken = set(&mut breaker, hang_left, hang_right);
                }
                let Some(broken) = broken else { break };
                // A word that does not fit beside a box goes below it.
                if let (Some(start), YieldData::LineBreak(line)) = (&start, &broken)
                    && right - left < outer
                    && (line.reason == BreakReason::Emergency
                        || line.metrics.advance - line.metrics.hanging_advance > fit.cap + NOISE)
                    && let Some(end) = placed.next_end(y)
                {
                    breaker.revert_to(start.clone());
                    y = end.ceil();
                    continue;
                }
                if width.is_some() {
                    // The text is aligned in what the hyphen leaves.
                    breaker.set_prior_line_width(right - left - fit.room + hang_left + hang_right);
                }
                if !sides.is_empty() {
                    placed.rooms.push((left, right));
                }
                break;
            }
            number += 1;
        }
        let y = breaker.state().line_y() as f32;
        breaker.finish();
        for (_, side) in waiting {
            placed.put(*side, layout.len(), y, rtl);
        }
        if width.is_none() || extras.soft.is_empty() {
            return placed;
        }

        let most = |n: usize| {
            let room = placed.rooms.get(n).map_or(outer, |(l, r)| r - l);
            limit(n).unwrap_or(outer).min(room)
        };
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
            return placed;
        }
    }
}

/// The text without its soft hyphens, as it is copied and read aloud.
///
/// ```
/// assert_eq!(mara_text::without_soft_hyphens("hy\u{AD}phen"), "hyphen");
/// ```
#[inline]
pub fn without_soft_hyphens(text: &str) -> std::borrow::Cow<'_, str> {
    // Asked about every text there is, and most have nothing but ASCII.
    if !text.is_ascii() && text.contains(SOFT_HYPHEN) {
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
