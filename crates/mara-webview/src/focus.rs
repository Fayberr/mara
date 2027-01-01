//! Who gave the page the keyboard, and so whether the browser has to be told where to put it.
//! Kept apart from the browser, so that it can be tested without one.

use mara_scene::host::native::NativeFocus;

/// What to do with the keyboard after a new placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// To the first element of the page.
    First,
    /// To the last element of the page.
    Last,
    /// To the element that had it when the page was hidden.
    Back,
    /// Take it from the page.
    Leave,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Focus {
    /// Mara's focus is on the element, and the page shows.
    wanted: bool,
    /// The page has the keyboard, as far as the browser said.
    held: bool,
    /// The page had the keyboard when it was hidden, and nothing else got it since.
    interrupted: bool,
    /// The page wants to pass the keyboard on. If Mara's focus stays, there is nowhere else to go.
    passing: Option<NativeFocus>,
}

impl Focus {
    /// The page got the keyboard: by a click, by its own script, or because it was given to it.
    pub(crate) fn got(&mut self) {
        self.held = true;
    }

    pub(crate) fn lost(&mut self) {
        self.held = false;
    }

    pub(crate) fn is_held(&self) -> bool {
        self.held
    }

    /// Mara took note of what the page asked for, see `NativeView::take_focus`.
    pub(crate) fn told(&mut self, event: NativeFocus) {
        self.passing = (event != NativeFocus::Entered).then_some(event);
    }

    /// `focused`: Mara's focus is on the element. `shown`: the page can be seen.
    /// `window_focused`: the host window is the active window.
    pub(crate) fn place(
        &mut self,
        focused: bool,
        backward: bool,
        shown: bool,
        window_focused: bool,
    ) -> Option<Step> {
        let wanted = focused && shown && window_focused;
        let was = std::mem::replace(&mut self.wanted, wanted);
        let passing = self.passing.take();
        if wanted {
            let back = std::mem::take(&mut self.interrupted);
            return match (was, passing) {
                (true, Some(NativeFocus::Previous)) => Some(Step::Last),
                (true, Some(_)) => Some(Step::First),
                (true, None) => None,
                // A click in the page already chose the element, and moving would undo that.
                (false, _) if self.held => None,
                (false, _) if back => Some(Step::Back),
                (false, _) if backward => Some(Step::Last),
                (false, _) => Some(Step::First),
            };
        }
        if shown && window_focused {
            self.interrupted = false;
        }
        if !was {
            return None;
        }
        self.interrupted = !shown || !window_focused;
        // The browser says so too, but perhaps only after the keyboard came back.
        self.held = false;
        Some(Step::Leave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab_in() -> Focus {
        let mut focus = Focus::default();
        assert_eq!(focus.place(false, false, true, true), None);
        assert_eq!(focus.place(true, false, true, true), Some(Step::First));
        focus.got();
        assert_eq!(focus.place(true, false, true, true), None);
        focus
    }

    #[test]
    fn a_click_in_the_page_keeps_the_element_it_hit() {
        let mut focus = Focus::default();
        focus.place(false, false, true, true);
        focus.got();
        focus.told(NativeFocus::Entered);
        assert_eq!(focus.place(true, false, true, true), None);
        assert_eq!(focus.place(true, false, true, true), None);
    }

    #[test]
    fn tab_out_and_in_again_starts_at_the_end_it_comes_from() {
        let mut focus = tab_in();
        focus.told(NativeFocus::Next);
        assert_eq!(focus.place(false, false, true, true), Some(Step::Leave));
        // The browser has not even said that the page lost the keyboard.
        assert_eq!(focus.place(true, true, true, true), Some(Step::Last));
        focus.lost();
        focus.got();
        focus.told(NativeFocus::Previous);
        assert_eq!(focus.place(false, false, true, true), Some(Step::Leave));
        assert_eq!(focus.place(true, false, true, true), Some(Step::First));
    }

    #[test]
    fn tab_goes_round_in_a_window_with_nothing_else() {
        let mut focus = tab_in();
        focus.told(NativeFocus::Next);
        assert_eq!(focus.place(true, false, true, true), Some(Step::First));
        focus.told(NativeFocus::Previous);
        assert_eq!(focus.place(true, false, true, true), Some(Step::Last));
        assert_eq!(focus.place(true, false, true, true), None);
    }

    #[test]
    fn a_click_into_a_second_page_takes_the_first_one_out() {
        let (mut first, mut second) = (tab_in(), Focus::default());
        second.place(false, false, true, true);
        second.got();
        first.lost();
        second.told(NativeFocus::Entered);
        assert_eq!(first.place(false, false, true, true), Some(Step::Leave));
        assert_eq!(second.place(true, false, true, true), None);
    }

    #[test]
    fn a_page_shown_again_goes_on_where_it_was() {
        let mut focus = tab_in();
        assert_eq!(focus.place(true, false, false, true), Some(Step::Leave));
        assert_eq!(focus.place(true, false, false, true), None);
        assert_eq!(focus.place(true, false, true, true), Some(Step::Back));
        // A dialog took Mara's focus too, and gave it back before it was gone.
        assert_eq!(focus.place(false, false, false, true), Some(Step::Leave));
        assert_eq!(focus.place(true, false, false, true), None);
        assert_eq!(focus.place(true, false, true, true), Some(Step::Back));
    }

    #[test]
    fn window_blur_and_minimize_restore_previous_element_once_active() {
        // Click into an input inside the page (first-click fix preserved).
        let mut focus = Focus::default();
        assert_eq!(focus.place(false, false, true, true), None);
        focus.got();
        focus.told(NativeFocus::Entered);
        assert_eq!(focus.place(true, false, true, true), None);

        // Minimize hides the page and blurs the window.
        assert_eq!(focus.place(false, false, false, false), Some(Step::Leave));
        assert!(!focus.is_held());

        // Restore before window activation must wait and keep `interrupted`.
        assert_eq!(focus.place(true, false, true, false), None);

        // Once the window becomes active again, restore programmatically into the same input.
        assert_eq!(focus.place(true, false, true, true), Some(Step::Back));
        focus.got();
        assert!(focus.is_held());
        assert_eq!(focus.place(true, false, true, true), None);

        // Alt+Tab out and back without hiding also restores the previous element.
        assert_eq!(focus.place(true, false, true, false), Some(Step::Leave));
        assert_eq!(focus.place(true, false, true, true), Some(Step::Back));
    }

    #[test]
    fn focus_taken_away_while_hidden_stays_away() {
        let mut focus = tab_in();
        assert_eq!(focus.place(true, false, false, false), Some(Step::Leave));
        assert_eq!(focus.place(false, false, false, false), None);
        assert_eq!(focus.place(false, false, true, true), None);
        // Tab much later is an ordinary way in.
        assert_eq!(focus.place(true, false, true, true), Some(Step::First));
    }
}
