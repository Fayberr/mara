//! The geometry of the safe path into a submenu, and type-ahead matching.

use mara_types::{Point, Rect};
use std::time::{Duration, Instant};

/// How far above and below the submenu the pointer may aim and still count.
const SLACK: f32 = 8.0;
/// A pause this long starts a new type-ahead word.
const TYPING_PAUSE: Duration = Duration::from_millis(600);

/// Whether moving from `last` to `now` heads for the submenu at `target`: the
/// new point lies in the triangle from the old one to the submenu's near edge.
/// Menu items crossed on such a diagonal must not take the highlight.
pub(super) fn heading_toward(last: Point, now: Point, target: Rect) -> bool {
    let to_right = target.center().x > last.x;
    let near = if to_right { target.x } else { target.right() };
    let toward = if to_right {
        now.x > last.x + 0.5
    } else {
        now.x < last.x - 0.5
    };
    if !toward {
        return false;
    }
    let top = Point::new(near, target.y - SLACK);
    let bottom = Point::new(near, target.bottom() + SLACK);
    inside_triangle(now, last, top, bottom)
}

fn inside_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    let side = |a: Point, b: Point| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
    let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(negative && positive)
}

/// Whether `label` starts with `wanted`, which is in lower case.
pub(crate) fn starts_with(label: &str, wanted: &str) -> bool {
    let mut lower = label.chars().flat_map(char::to_lowercase);
    wanted.chars().all(|c| lower.next() == Some(c))
}

/// Letters typed in quick succession.
#[derive(Default)]
pub(crate) struct TypeAhead {
    typed: String,
    at: Option<Instant>,
}

impl TypeAhead {
    /// Adds `text` and returns the item to highlight, if one matches.
    ///
    /// `labels[i]` is `None` for items that cannot be highlighted. Repeating one
    /// letter steps through the items that start with it.
    pub fn press(
        &mut self,
        text: &str,
        now: Instant,
        current: Option<usize>,
        labels: &[Option<&str>],
    ) -> Option<usize> {
        self.press_with(text, now, current, labels.len(), &mut |i, wanted| {
            labels[i].is_some_and(|label| starts_with(label, wanted))
        })
    }

    /// [`press`](Self::press) for lists too long to collect their names:
    /// `matches(i, wanted)` says whether item `i` starts with `wanted`, which
    /// is in lower case (see [`starts_with`]).
    pub fn press_with(
        &mut self,
        text: &str,
        now: Instant,
        current: Option<usize>,
        count: usize,
        matches: &mut dyn FnMut(usize, &str) -> bool,
    ) -> Option<usize> {
        if self
            .at
            .is_none_or(|at| now.saturating_duration_since(at) > TYPING_PAUSE)
        {
            self.typed.clear();
        }
        self.at = Some(now);
        self.typed.extend(text.chars().flat_map(char::to_lowercase));
        let mut letters = self.typed.chars();
        let first = letters.next()?;
        let repeated = letters.all(|c| c == first);
        let wanted = if repeated {
            first.to_string()
        } else {
            self.typed.clone()
        };
        // One letter again moves on; a longer word may stay where it is.
        let start = current.map_or(0, |c| c + usize::from(repeated));
        (0..count)
            .map(|step| (start + step) % count)
            .find(|&i| matches(i, &wanted))
    }

    /// Whether letters are still being collected, so that a space belongs to
    /// the word and does not activate.
    pub fn typing(&self, now: Instant) -> bool {
        !self.typed.is_empty()
            && self
                .at
                .is_some_and(|at| now.saturating_duration_since(at) <= TYPING_PAUSE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagonal_toward_the_submenu_is_safe() {
        let submenu = Rect::new(200.0, 100.0, 120.0, 100.0);
        let from = Point::new(150.0, 110.0);
        assert!(heading_toward(from, Point::new(170.0, 130.0), submenu));
        assert!(
            !heading_toward(from, Point::new(150.0, 140.0), submenu),
            "straight down"
        );
        assert!(
            !heading_toward(from, Point::new(130.0, 120.0), submenu),
            "away"
        );
        assert!(
            !heading_toward(from, Point::new(155.0, 190.0), submenu),
            "too steep"
        );
        // A submenu that opened to the left works the same way.
        let left = Rect::new(0.0, 100.0, 100.0, 100.0);
        assert!(heading_toward(from, Point::new(130.0, 125.0), left));
        assert!(!heading_toward(from, Point::new(170.0, 125.0), left));
    }

    #[test]
    fn letters_collect_into_a_word_and_repeats_step_through() {
        let labels = [
            Some("Open"),
            Some("Paste"),
            None,
            Some("Print"),
            Some("Preferences"),
        ];
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut t = TypeAhead::default();
        assert_eq!(t.press("p", at(0), None, &labels), Some(1));
        assert_eq!(t.press("p", at(100), Some(1), &labels), Some(3));
        assert_eq!(t.press("p", at(200), Some(3), &labels), Some(4));
        assert_eq!(t.press("p", at(300), Some(4), &labels), Some(1), "wraps");
        assert_eq!(
            t.press("P", at(2000), Some(1), &labels),
            Some(3),
            "new word"
        );
        assert_eq!(t.press("r", at(2100), Some(3), &labels), Some(3));
        assert_eq!(t.press("e", at(2200), Some(3), &labels), Some(4));
        assert!(t.typing(at(2300)));
        assert!(!t.typing(at(3000)));
        assert_eq!(t.press("x", at(4000), Some(4), &labels), None);
        assert_eq!(t.press("o", at(6000), Some(4), &labels), Some(0));
        assert_eq!(TypeAhead::default().press("a", at(0), None, &[]), None);
    }
}
