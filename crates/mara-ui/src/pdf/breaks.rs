//! Where a block may be cut when it does not fit on a page.

/// Differences that come from rounding.
const NEAR: f32 = 0.02;

/// How much matters that a cut does not go through something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    /// A line of text.
    Line,
    /// A picture or a box without content.
    Leaf,
    /// Things that belong together, such as the first two lines of a paragraph.
    Kept,
}

/// A stretch of a block that should stay in one piece, in logical pixels from its top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub top: f32,
    pub bottom: f32,
    pub rank: Rank,
}

#[derive(Debug, PartialEq)]
pub(super) enum Cut {
    /// The rest fits.
    End,
    /// The page ends at the first place, and the next one goes on at the second.
    At(f32, f32),
    /// Nothing of it fits below what is already on the page.
    Later,
}

#[derive(Debug, Default)]
pub(super) struct Breaks {
    pub spans: Vec<Span>,
    /// Where a new page has to start.
    pub forced: Vec<f32>,
    pub height: f32,
}

impl Breaks {
    /// Cuts the block from `from` on for a page with `room` left. An empty page has `whole`,
    /// and `fresh` says that this is one.
    pub fn cut(&self, from: f32, room: f32, whole: f32, fresh: bool) -> Cut {
        let wanted = self.forced.iter().copied();
        let forced = wanted.filter(|&y| y > from + NEAR).fold(f32::MAX, f32::min);
        let limit = forced.min(from + room);
        if forced > limit {
            // What is left without any content may hang over the end.
            let fits = |s: &Span| s.bottom <= limit + NEAR;
            if self.height <= limit + NEAR || self.spans.iter().all(fits) {
                return Cut::End;
            }
        }
        for rank in [Rank::Kept, Rank::Leaf, Rank::Line] {
            let counts = |s: &&Span| {
                s.rank <= rank && s.top >= from - NEAR && s.bottom - s.top <= whole + NEAR
            };
            let mut y = limit;
            loop {
                let crossed = self
                    .spans
                    .iter()
                    .filter(counts)
                    .filter(|s| s.top < y - NEAR && s.bottom > y + NEAR)
                    .map(|s| s.top)
                    .fold(y, f32::min);
                if crossed >= y {
                    break;
                }
                y = crossed;
            }
            if y > from + NEAR {
                return Cut::At(y, self.resume(y));
            }
            if !fresh {
                return Cut::Later;
            }
        }
        Cut::At(limit, limit)
    }

    /// Where the content goes on after a cut, without the gap between.
    fn resume(&self, y: f32) -> f32 {
        if self
            .spans
            .iter()
            .any(|s| s.top < y - NEAR && s.bottom > y + NEAR)
        {
            return y;
        }
        let tops = self.spans.iter().map(|s| s.top);
        let next = tops.filter(|&top| top >= y - NEAR).fold(f32::MAX, f32::min);
        if next == f32::MAX { y } else { next.max(y) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(top: f32, bottom: f32, rank: Rank) -> Span {
        Span { top, bottom, rank }
    }

    /// Ten lines of 10 with the first and last two kept together.
    fn paragraph() -> Breaks {
        let mut spans: Vec<_> = (0..10)
            .map(|n| span(n as f32 * 10.0, n as f32 * 10.0 + 10.0, Rank::Line))
            .collect();
        spans.push(span(0.0, 20.0, Rank::Kept));
        spans.push(span(80.0, 100.0, Rank::Kept));
        Breaks {
            spans,
            forced: Vec::new(),
            height: 100.0,
        }
    }

    #[test]
    fn lines_stay_whole_and_paragraph_ends_together() {
        let p = paragraph();
        assert_eq!(p.cut(0.0, 100.0, 200.0, false), Cut::End);
        assert_eq!(p.cut(0.0, 47.0, 200.0, false), Cut::At(40.0, 40.0));
        assert_eq!(p.cut(0.0, 95.0, 200.0, false), Cut::At(80.0, 80.0));
        assert_eq!(p.cut(0.0, 15.0, 200.0, false), Cut::Later);
        // A page that is too low for two lines still takes one.
        assert_eq!(p.cut(0.0, 15.0, 15.0, true), Cut::At(10.0, 10.0));
        // And one that is too low for a line cuts it.
        assert_eq!(p.cut(0.0, 7.0, 7.0, true), Cut::At(7.0, 7.0));
    }

    #[test]
    fn gaps_at_a_cut_are_left_out_and_forced_cuts_win() {
        let mut two = Breaks {
            spans: vec![span(0.0, 30.0, Rank::Leaf), span(50.0, 80.0, Rank::Leaf)],
            forced: Vec::new(),
            height: 90.0,
        };
        assert_eq!(two.cut(0.0, 40.0, 100.0, true), Cut::At(40.0, 50.0));
        assert_eq!(two.cut(50.0, 30.0, 100.0, true), Cut::End);
        two.forced = vec![50.0];
        assert_eq!(two.cut(0.0, 100.0, 100.0, true), Cut::At(50.0, 50.0));
        assert_eq!(two.cut(50.0, 100.0, 100.0, true), Cut::End);
    }

    #[test]
    fn every_block_ends() {
        for (room, whole) in [(33.0, 50.0), (0.5, 3.0), (100.0, 100.0)] {
            let p = paragraph();
            let (mut from, mut fresh, mut pages) = (0.0, false, 0);
            loop {
                let room = if fresh { whole } else { room };
                match p.cut(from, room, whole, fresh) {
                    Cut::End => break,
                    Cut::At(to, next) => {
                        assert!(to > from && next >= to);
                        from = next;
                    }
                    Cut::Later => assert!(!fresh),
                }
                fresh = true;
                pages += 1;
                assert!(pages < 100);
            }
        }
    }
}
