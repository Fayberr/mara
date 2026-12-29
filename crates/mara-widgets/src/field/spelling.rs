//! Spell checking with an app's checker: wavy underlines and corrections. Checks run on a
//! thread of their own after a pause, only for paragraphs that changed. The framework brings
//! no dictionary.

use mara_reactive::{Signal, signal};
use mara_scene::{LineCap, LineJoin, Op, Path, PathOp, PathPaint, Scene, Stroke};
use mara_text::{OBJECT, TextLayout};
use mara_types::{Color, Point, Rect};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long typing rests before the changed text is checked.
const PAUSE: Duration = Duration::from_millis(400);

/// An app's spell checker, shared with the checking thread. A plain function from a
/// paragraph to the ranges of its misspelled words is one, without corrections.
///
/// ```
/// use mara_widgets::SpellCheck;
/// use std::ops::Range;
///
/// struct Typos;
/// impl SpellCheck for Typos {
///     fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
///         paragraph
///             .match_indices("teh")
///             .map(|(at, word)| at..at + word.len())
///             .collect()
///     }
///     fn suggestions(&self, _word: &str) -> Vec<String> {
///         vec!["the".into()]
///     }
/// }
/// ```
pub trait SpellCheck: Send + Sync + 'static {
    /// The byte ranges of the misspelled words of one paragraph. Objects in it are one
    /// [`OBJECT`](crate::OBJECT) character each.
    fn check(&self, paragraph: &str) -> Vec<Range<usize>>;

    /// Corrections for a word, best first.
    fn suggestions(&self, word: &str) -> Vec<String> {
        let _ = word;
        Vec::new()
    }
}

impl<F> SpellCheck for F
where
    F: Fn(&str) -> Vec<Range<usize>> + Send + Sync + 'static,
{
    fn check(&self, paragraph: &str) -> Vec<Range<usize>> {
        self(paragraph)
    }
}

/// Corrections that arrived for the word the user asked about.
#[derive(Clone, PartialEq)]
pub(super) struct Corrections {
    pub range: Range<usize>,
    pub word: String,
    pub suggestions: Vec<String>,
    /// Where the menu opens, in the window.
    pub at: Point,
    pub by_key: bool,
}

type Checked = Vec<(String, Vec<Range<usize>>)>;

#[derive(Default)]
struct State {
    /// The text the marks belong to.
    text: String,
    /// Sorted, in bytes of `text`.
    marks: Vec<Range<usize>>,
    /// By paragraph.
    checked: HashMap<String, Rc<[Range<usize>]>>,
    due: Option<Instant>,
    /// A thread is out; only one at a time.
    running: bool,
    ignored: HashSet<String>,
}

/// The spelling of one field.
pub(super) struct Speller {
    checker: Arc<dyn SpellCheck>,
    state: RefCell<State>,
    results: Signal<Checked>,
    pub corrections: Signal<Option<Corrections>>,
}

impl Speller {
    /// Call while building the field, since it makes signals.
    pub fn new(checker: Arc<dyn SpellCheck>) -> Self {
        Self {
            checker,
            state: RefCell::default(),
            results: signal(Vec::new()),
            corrections: signal(None),
        }
    }

    /// Takes in what the thread found. Reactive: run in an effect, redraw if it returns true.
    pub fn receive(&self) -> bool {
        self.results.with(|results| {
            if results.is_empty() {
                return false;
            }
            let mut state = self.state.borrow_mut();
            state.running = false;
            for (paragraph, ranges) in results {
                let ranges = ranges
                    .iter()
                    .filter_map(|r| valid(paragraph, r))
                    .collect::<Vec<_>>();
                state.checked.insert(paragraph.clone(), ranges.into());
            }
            let text = std::mem::take(&mut state.text);
            apply(&mut state, &text);
            // Old versions of edited paragraphs are kept for undo, but not without end.
            let present: HashSet<&str> = text.split('\n').collect();
            if state.checked.len() > 2 * present.len() + 32 {
                state.checked.retain(|p, _| present.contains(p.as_str()));
            }
            state.text = text;
            true
        })
    }

    /// Follows the text on screen: keeps the marks of unchanged words in place and sends
    /// changed paragraphs to the checker once typing rests. Returns when to look again.
    pub fn follow(&self, text: &str, now: Instant) -> Option<Instant> {
        let mut state = self.state.borrow_mut();
        if state.text != text {
            let old = std::mem::replace(&mut state.text, text.to_owned());
            shift(&mut state.marks, &old, text);
            apply(&mut state, text);
            state.due = Some(now + PAUSE);
        }
        if state.running {
            return None;
        }
        let mut seen = HashSet::new();
        let unchecked: Vec<String> = text
            .split('\n')
            .filter(|p| !p.is_empty() && !state.checked.contains_key(*p) && seen.insert(*p))
            .map(str::to_owned)
            .collect();
        if unchecked.is_empty() {
            return None;
        }
        if let Some(due) = state.due
            && due > now
        {
            return Some(due);
        }
        state.due = None;
        let (checker, sender) = (self.checker.clone(), self.results.sender());
        let thread = std::thread::Builder::new().name("mara-spelling".into());
        let spawned = thread.spawn(move || {
            let checked = unchecked
                .into_iter()
                .map(|p| {
                    let ranges = checker.check(&p);
                    (p, ranges)
                })
                .collect();
            sender.set(checked);
        });
        state.running = spawned.is_ok();
        None
    }

    /// The misspellings to underline. The word ending at `typing`, the caret, is left
    /// alone until the caret moves on, and so is whatever an input method composes.
    pub fn marks(
        &self,
        typing: Option<usize>,
        composing: Option<Range<usize>>,
    ) -> Vec<Range<usize>> {
        let state = self.state.borrow();
        state
            .marks
            .iter()
            .filter(|r| Some(r.end) != typing)
            .filter(|r| {
                composing
                    .as_ref()
                    .is_none_or(|c| r.end <= c.start || r.start >= c.end)
            })
            .filter(|r| {
                state
                    .text
                    .get((*r).clone())
                    .is_some_and(|word| !state.ignored.contains(word))
            })
            .cloned()
            .collect()
    }

    /// The misspelled word at a byte, and its range.
    pub fn word_at(&self, index: usize) -> Option<(Range<usize>, String)> {
        let marks = self.marks(None, None);
        let range = marks
            .into_iter()
            .find(|r| r.start <= index && index <= r.end)?;
        let word = self.state.borrow().text.get(range.clone())?.to_owned();
        Some((range, word))
    }

    /// Stops marking this word, in this field.
    pub fn ignore(&self, word: &str) {
        self.state.borrow_mut().ignored.insert(word.to_owned());
    }

    /// Looks up corrections off the UI thread; they arrive in [`Self::corrections`].
    pub fn suggest(&self, range: Range<usize>, word: String, at: Point, by_key: bool) {
        let (checker, sender) = (self.checker.clone(), self.corrections.sender());
        let thread = std::thread::Builder::new().name("mara-spelling".into());
        // Without a thread there is no menu, which the user can simply try again.
        let _ = thread.spawn(move || {
            let suggestions = checker.suggestions(&word);
            sender.set(Some(Corrections {
                range,
                word,
                suggestions,
                at,
                by_key,
            }));
        });
    }
}

/// A checker's range, if it is one of the paragraph's words.
fn valid(paragraph: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let word = paragraph.get(range.clone())?;
    (!word.is_empty() && !word.contains(OBJECT)).then(|| range.clone())
}

/// Moves marks along with an edit. Those the edit touches are dropped until the next check.
fn shift(marks: &mut Vec<Range<usize>>, old: &str, new: &str) {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    start = old.floor_char_boundary(new.floor_char_boundary(start));
    let mut same = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - same) {
        same -= 1;
    }
    let (old_end, new_end) = (old.len() - same, new.len() - same);
    let grows = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let after = grows(new[start..].chars().next());
    let before = grows(new[..new_end].chars().next_back());
    marks.retain_mut(|mark| {
        if mark.end < start || mark.end == start && !after {
            return true;
        }
        if mark.start > old_end || mark.start == old_end && !before {
            *mark = mark.start - old_end + new_end..mark.end - old_end + new_end;
            return true;
        }
        false
    });
}

/// Takes the checked paragraphs' marks; others keep what they had.
fn apply(state: &mut State, text: &str) {
    let mut marks = Vec::new();
    let mut start = 0;
    for paragraph in text.split('\n') {
        let end = start + paragraph.len();
        match state.checked.get(paragraph) {
            Some(found) => {
                marks.extend(found.iter().map(|r| r.start + start..r.end + start));
            }
            None => marks.extend(
                state
                    .marks
                    .iter()
                    .filter(|m| m.start >= start && m.end <= end)
                    .cloned(),
            ),
        }
        start = end + 1;
    }
    marks.sort_by_key(|m| (m.start, m.end));
    state.marks = marks;
}

/// A wavy underline below each line's part of `range`, where the view of `height` shows it.
/// `place` turns layout coordinates into physical pixels.
pub(super) fn underline(
    layout: &TextLayout,
    range: Range<usize>,
    origin: Point,
    scale: f32,
    color: Color,
    view: Rect,
    out: &mut Scene,
) {
    for rect in layout.selection_rects(range) {
        let middle = rect.y + rect.height * 0.5;
        let Some(line) = layout
            .lines()
            .iter()
            .find(|l| middle >= l.top && middle < l.top + l.height)
        else {
            continue;
        };
        let left = (origin.x + rect.x * scale).round();
        let right = (origin.x + rect.right() * scale).round();
        let center = (origin.y + line.baseline * scale).round() + (3.2 * scale).round() - 0.5;
        if center < view.y || center > view.bottom() || right - left < 1.0 {
            continue;
        }
        // Keep enough vertical swing and period that the wave still reads clearly at 1.0x.
        let half = (2.5 * scale).max(2.5);
        let swing = (2.5 * scale).max(2.6);
        let mut path = Path::new();
        path.move_to(Point::new(left, center));
        let (mut x, mut up) = (left, true);
        while x < right - 0.5 {
            // The last half wave is cut short at the word's end.
            let step = half.min(right - x);
            let bend = swing * step / half;
            let control = center + if up { -bend } else { bend };
            path.quad_to(
                Point::new(x + step * 0.5, control),
                Point::new(x + step, center),
            );
            x += step;
            up = !up;
        }
        let stroke = Stroke {
            cap: LineCap::Round,
            join: LineJoin::Round,
            ..Stroke::new(scale.max(1.0))
        };
        out.push(Op::Path(PathOp::new(
            path,
            PathPaint::Stroke(stroke),
            color,
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shifted(marks: &[Range<usize>], old: &str, new: &str) -> Vec<Range<usize>> {
        let mut marks = marks.to_vec();
        shift(&mut marks, old, new);
        marks
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // One mark is a list of one range.
    fn marks_move_with_edits_and_fall_where_touched() {
        let old = "teh cat teh";
        let marks = [0..3, 8..11];
        // Typed before: both move.
        assert_eq!(shifted(&marks, old, "a teh cat teh"), [2..5, 10..13]);
        // Typed between: the later one moves.
        assert_eq!(shifted(&marks, old, "teh big cat teh"), [0..3, 12..15]);
        // Typing on a marked word drops it; a space after it does not.
        assert_eq!(shifted(&marks, old, "teh cat tehn"), [0..3]);
        assert_eq!(shifted(&marks, old, "teh cat teh "), [0..3, 8..11]);
        assert_eq!(shifted(&marks, old, "tXh cat teh"), [8..11]);
        assert_eq!(
            shifted(&[3..5], "éé éé", "éé xéé"),
            Vec::<Range<usize>>::new()
        );
    }

    #[test]
    fn ranges_from_a_checker_are_checked() {
        assert_eq!(valid("héllo", &(0..1)), Some(0..1));
        assert_eq!(valid("héllo", &(0..2)), None);
        assert_eq!(valid("abc", &(2..9)), None);
        assert_eq!(valid("abc", &(1..1)), None);
        assert_eq!(valid("a\u{FFFC}", &(0..4)), None);
    }
}
