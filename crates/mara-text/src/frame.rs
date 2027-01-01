//! Where the lines of a paragraph show when that is not simply one below the other: without
//! the blank space above and below them, and in columns.
//!
//! The lines themselves are broken into one tall stack, so that breaking, cutting, selecting
//! and hit testing know nothing of this. A frame says which stretch of the stack shows where.
//! "Flat" is a place in the stack, "shown" one in the box of the text, both in physical pixels.

use crate::annotation::Shift;
use crate::lines::Placed;
use crate::shape::ParleyLayout;
use crate::{TextColumns, TextOptions, TextTrim};
use mara_types::{Point, Rect};
use std::ops::Range;

/// Lines that stay one below the other.
#[derive(Debug)]
pub(crate) struct Piece {
    pub lines: Range<usize>,
    /// Flat, what shows at the top edge.
    top: f32,
    /// Flat, where its last line ends.
    bottom: f32,
    /// From the left edge of the box.
    x: f32,
}

#[derive(Debug)]
pub(crate) struct Frame {
    /// Never empty.
    pieces: Vec<Piece>,
    annotations: Vec<Shift>,
    /// Width of a column, if there are any.
    column: Option<f32>,
    gap: f32,
    /// The whole box. `None` for the width that the lines need by themselves.
    pub width: Option<f32>,
    pub height: f32,
    /// The boxes at the sides, flat, and the room each line has beside them.
    pub placed: Placed,
}

/// What a frame is made for.
pub(crate) struct Wanted<'a> {
    pub options: &'a TextOptions,
    pub scale: f32,
    /// The wrapping width of the whole box.
    pub outer: Option<f32>,
    /// Of the capitals in the style of the paragraph.
    pub capitals: f32,
    pub visible: usize,
    pub placed: Placed,
    pub annotations: Vec<Shift>,
}

/// The number and width of the columns in `outer`, or for lines `natural` wide without one.
pub(crate) fn columns(
    wanted: &TextColumns,
    outer: Option<f32>,
    scale: f32,
    natural: impl FnOnce() -> f32,
) -> (usize, f32) {
    let most = usize::from(wanted.most.unwrap_or(u16::MAX).max(1));
    let gap = wanted.gap_px() * scale;
    let least = wanted.least_width() * scale;
    let Some(outer) = outer else {
        // As many as were asked for by number, each as wide as the text.
        let count = wanted.most.map_or(1, |n| usize::from(n.max(1)));
        return (count, natural().max(least));
    };
    let fitting = if least > 0.0 {
        (((outer + gap) / (least + gap)) as usize).max(1)
    } else {
        most
    };
    let count = if wanted.most.is_none() && least <= 0.0 {
        1
    } else {
        most.min(fitting)
    };
    let width = (outer - gap * (count - 1) as f32) / count as f32;
    (count, width.max(1.0))
}

/// The lines as they are measured for dividing them.
struct Stack<'a> {
    /// Top, bottom and baseline of each.
    lines: Vec<(f32, f32, f32)>,
    placed: &'a Placed,
    annotations: &'a [Shift],
    trim: TextTrim,
    capitals: f32,
}

impl Stack<'_> {
    fn top(&self, first: usize) -> f32 {
        let line = match self.lines.get(first) {
            Some(&(_, _, baseline)) if self.trim.top() => baseline - self.capitals,
            Some(&(top, ..)) => top,
            None => 0.0,
        };
        let line = self
            .annotations
            .get(first)
            .map_or(line, |a| (line + a.by).min(a.top + a.by - a.over));
        // The line may have had to go below a box that starts with it.
        let sides = self.placed.sides.iter().filter(|s| s.line == first);
        sides.fold(line, |top, s| top.min(s.rect.y))
    }

    fn bottom(&self, range: &Range<usize>) -> f32 {
        let last = match range.end.checked_sub(1).and_then(|n| self.lines.get(n)) {
            Some(&(_, _, baseline)) if self.trim.bottom() => baseline,
            Some(&(_, bottom, _)) => bottom,
            None => 0.0,
        };
        let last = range
            .end
            .checked_sub(1)
            .and_then(|n| self.annotations.get(n))
            .map_or(last, |a| (last + a.by).max(a.bottom + a.by + a.under));
        let sides = self.placed.sides.iter();
        sides
            .filter(|s| {
                range.contains(&s.line)
                    || (s.line >= self.lines.len() && range.end == self.lines.len())
            })
            .fold(last, |b, s| b.max(s.rect.bottom()))
    }

    fn height(&self, range: &Range<usize>) -> f32 {
        self.bottom(range) - self.top(range.start)
    }

    /// Whether a column may start with this line: none does beside a box that began above.
    fn may_start(&self, line: usize) -> bool {
        let top = self.lines[line].0;
        !self
            .placed
            .sides
            .iter()
            .any(|s| s.line < line && s.rect.bottom() > top)
    }

    /// Fills columns up to `height` one after the other. The last of `count` takes the rest.
    fn fill(&self, height: f32, count: usize) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut from = 0;
        for line in 1..self.lines.len() {
            if !self.may_start(line) {
                continue;
            }
            let next = (line + 1..self.lines.len())
                .find(|&n| self.may_start(n))
                .unwrap_or(self.lines.len());
            if out.len() + 1 < count && self.height(&(from..next)) > height + 0.01 {
                out.push(from..line);
                from = line;
            }
        }
        out.push(from..self.lines.len());
        out
    }

    /// The lowest columns that hold everything.
    fn balance(&self, count: usize) -> Vec<Range<usize>> {
        let all = 0..self.lines.len();
        let (mut low, mut high) = (0.0_f32, self.height(&all).ceil());
        let fits = |height: f32| {
            let pieces = self.fill(height, count);
            pieces
                .iter()
                .all(|p| self.height(p) <= height + 0.01)
                .then_some(pieces)
        };
        let mut best = self.fill(high, count);
        while high - low > 1.0 {
            let middle = ((low + high) * 0.5).round();
            match fits(middle) {
                Some(pieces) => (high, best) = (middle, pieces),
                None => low = middle,
            }
        }
        best
    }
}

impl Frame {
    /// `None` when the lines show as they are.
    pub fn new(layout: &ParleyLayout, wanted: Wanted<'_>) -> Option<Box<Frame>> {
        let Wanted {
            options,
            scale,
            outer,
            capitals,
            visible,
            mut placed,
            annotations,
        } = wanted;
        let trim = options.trim.unwrap_or_default();
        if trim == TextTrim::None
            && options.columns.is_none()
            && placed.sides.is_empty()
            && annotations.is_empty()
        {
            return None;
        }
        let whole = visible >= layout.len();
        placed
            .sides
            .retain(|s| s.line < visible || (whole && s.line >= layout.len()));
        let stack = Stack {
            lines: layout
                .lines()
                .take(visible)
                .map(|l| {
                    let m = l.metrics();
                    (m.block_min_coord, m.block_max_coord, m.baseline)
                })
                .collect(),
            placed: &placed,
            annotations: &annotations,
            trim,
            // The baseline is on a whole pixel, and so the edge of the box is too.
            capitals: capitals.round(),
        };
        let natural = || widest(layout, visible, &placed, None).ceil();
        let (count, column, gap) = match &options.columns {
            Some(c) => {
                let (count, width) = columns(c, outer, scale, natural);
                (count, Some(width), c.gap_px() * scale)
            }
            None => (1, None, 0.0),
        };
        let ranges = match options.columns.as_ref().and_then(|c| c.height) {
            Some(height) => stack.fill(height.max(0.0) * scale, count),
            None => stack.balance(count),
        };
        let step = column.unwrap_or(0.0) + gap;
        let rtl = layout.is_rtl();
        let mut height = 0.0_f32;
        let pieces: Vec<Piece> = ranges
            .into_iter()
            .enumerate()
            .map(|(n, lines)| {
                height = height.max(stack.height(&lines));
                let nth = if rtl { count - 1 - n } else { n };
                Piece {
                    top: stack.top(lines.start),
                    bottom: lines
                        .end
                        .checked_sub(1)
                        .and_then(|n| stack.lines.get(n))
                        .map_or(0.0, |l| l.1),
                    lines,
                    x: nth as f32 * step,
                }
            })
            .collect();
        let width = match column {
            Some(width) => Some(width * count as f32 + gap * (count - 1) as f32),
            None if placed.sides.is_empty() => None,
            None => {
                let needed = widest(layout, visible, &placed, Some(placed.outer)).ceil();
                Some(outer.map_or(needed, |outer| needed.min(outer)))
            }
        };
        Some(Box::new(Frame {
            pieces,
            annotations,
            column,
            gap,
            width,
            height: height.max(0.0),
            placed,
        }))
    }

    fn of_line(&self, line: usize) -> &Piece {
        let n = self.pieces.partition_point(|p| p.lines.end <= line);
        &self.pieces[n.min(self.pieces.len() - 1)]
    }

    /// How far a line moves from the stack to where it shows.
    pub fn shift(&self, line: usize) -> Point {
        let piece = self.of_line(line);
        let by = self.annotations.get(line).map_or(0.0, |a| a.by);
        Point::new(piece.x, by - piece.top)
    }

    /// The same for whatever is at a flat height.
    pub fn shift_at(&self, y: f32) -> Point {
        if !self.annotations.is_empty() {
            let line = self.annotations.partition_point(|a| a.bottom <= y);
            return self.shift(line.min(self.annotations.len() - 1));
        }
        let n = self.pieces.partition_point(|p| p.bottom <= y);
        let piece = &self.pieces[n.min(self.pieces.len() - 1)];
        Point::new(piece.x, -piece.top)
    }

    /// The place in the stack under a shown one, in the nearest column.
    pub fn to_flat(&self, x: f32, y: f32) -> (f32, f32) {
        let half = self.gap * 0.5;
        let width = self.column.unwrap_or(f32::MAX);
        let near = |p: &&Piece| x >= p.x - half && x < p.x + width + half;
        let away = |p: &Piece| (p.x - x).max(x - p.x - width);
        let piece = self.pieces.iter().find(near).or_else(|| {
            self.pieces
                .iter()
                .min_by(|a, b| away(a).total_cmp(&away(b)))
        });
        let Some(piece) = piece else {
            return (x, y);
        };
        let mut flat = y + piece.top;
        if let Some(lines) = self.annotations.get(piece.lines.clone())
            && !lines.is_empty()
        {
            let n = lines.partition_point(|a| a.bottom + a.by <= flat);
            let a = &lines[n.min(lines.len() - 1)];
            return (
                x - piece.x,
                (flat - a.by).clamp(a.top, a.bottom.max(a.top + 0.001) - 0.001),
            );
        }
        if self.pieces.len() > 1 {
            // Above and below a column are its first and last line, not its neighbor's.
            flat = flat
                .min(piece.bottom - 0.5)
                .max(piece.top.min(piece.bottom - 0.5));
        }
        (x - piece.x, flat)
    }

    /// The shown left and right edge a line can reach.
    pub fn room(&self, line: usize) -> Option<(f32, f32)> {
        let x = self.shift(line).x;
        match self.placed.rooms.get(line) {
            Some(&(left, right)) => Some((left + x, right + x)),
            None => self.column.map(|width| (x, x + width)),
        }
    }

    pub fn has_columns(&self) -> bool {
        self.column.is_some()
    }

    /// The boxes at the sides where they show.
    pub fn sides(&self) -> impl Iterator<Item = (u64, Rect)> {
        self.placed.sides.iter().map(|s| {
            let line = s.line.min(self.pieces.last().map_or(0, |p| p.lines.end));
            (s.id, s.rect.translate(self.shift(line)))
        })
    }
}

/// The width the longest line needs together with what stands beside it.
fn widest(layout: &ParleyLayout, visible: usize, placed: &Placed, outer: Option<f32>) -> f32 {
    let lines = (0..layout.len().min(visible)).map(|n| {
        let beside = match (placed.rooms.get(n), outer) {
            (Some((left, right)), Some(outer)) => left + (outer - right),
            _ => 0.0,
        };
        crate::ellipsis::line_width(layout, n) + beside
    });
    let sides = placed.sides.iter().map(|s| match outer {
        Some(outer) => {
            let (left, right) = placed.room(s.rect.y, s.rect.y + 1.0);
            left + (outer - right)
        }
        None => s.rect.width,
    });
    lines.chain(sides).fold(0.0, f32::max)
}
