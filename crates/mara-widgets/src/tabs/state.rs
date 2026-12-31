//! What the parts of tabs and segmented controls read.

use crate::watch::Watch;
use mara_reactive::Signal;
use mara_types::SharedStr;

/// The state of one tab or segment, for its view. Reactive.
#[derive(Clone, Debug)]
pub struct TabState {
    pub(super) index: usize,
    pub(super) title: SharedStr,
    pub(super) selected: Signal<usize>,
    pub(super) watch: Option<Watch>,
    /// Follows the whole control, which is what gets disabled.
    pub(super) whole: Option<Watch>,
}

impl TabState {
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn title(&self) -> SharedStr {
        self.title.clone()
    }

    pub fn selected(&self) -> bool {
        self.selected.get() == self.index
    }

    pub fn hovered(&self) -> bool {
        self.watch.is_some_and(Watch::hovered)
    }

    /// Whether it has the keyboard and should show it.
    pub fn focused(&self) -> bool {
        self.watch.is_some_and(Watch::focused)
    }

    pub fn disabled(&self) -> bool {
        self.whole.is_some_and(Watch::disabled)
    }
}

/// The state of the moving indicator, for its view. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct IndicatorState {
    pub(super) selected: Signal<usize>,
}

impl IndicatorState {
    /// Index of the selected tab.
    pub fn index(&self) -> usize {
        self.selected.get()
    }
}

/// Which content a tab panel shows, for [`Tabs::panel_view`](crate::Tabs::panel_view).
/// The view is built anew for every change, so these do not change under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelState {
    pub(super) index: usize,
    pub(super) previous: Option<usize>,
}

impl PanelState {
    pub fn index(&self) -> usize {
        self.index
    }

    /// The tab that was open before, `None` when the tabs first appear.
    pub fn previous(&self) -> Option<usize> {
        self.previous
    }
}
