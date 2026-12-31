//! The behaviour shared by the tab bar and the segmented control: a row of
//! tabs, one in the Tab order, arrows that select, and a moving indicator.

use super::state::{IndicatorState, TabState};
use super::{Changed, report};
use crate::part::Part;
use crate::toggle::arrow_select;
use crate::watch::{Watch, measure};
use mara_reactive::{Scope, Signal, memo};
use mara_types::{Rect, SharedStr};
use mara_ui::{Element, FocusExt, FocusHandle, Interactive, Role, Styled, show};

/// The views an app replaced; `None` is the themed look.
#[derive(Default)]
pub(super) struct Looks {
    pub tab: Option<Part<TabState>>,
    pub indicator: Option<Part<IndicatorState>>,
    pub bar: Option<Box<dyn Fn(Element) -> Element>>,
}

/// The one tab of a set that Tab reaches.
fn in_tab_order(selected: usize, index: usize, count: usize) -> bool {
    selected == index || (selected >= count && index == 0)
}

/// Fills `strip` with the tabs and gives it their keys. `themed` builds the
/// tabs when the app replaced none.
pub(super) fn fill(
    strip: Element,
    selected: Signal<usize>,
    titles: Vec<SharedStr>,
    changed: &Changed,
    looks: &Looks,
    whole: Option<Watch>,
    themed: impl Fn(TabState) -> Element,
) -> Element {
    let count = titles.len();
    let cx = Scope::current().expect("tabs requires an active scope");
    let handles: Vec<FocusHandle> = (0..count).map(|_| cx.focus_handle()).collect();
    let (keys, report_keys) = (handles.clone(), changed.clone());
    let mut strip = strip.role(Role::TabList).on_key_down(move |e| {
        let before = selected.get_untracked();
        if let Some(next) = arrow_select(e, selected, &keys)
            && next != before
        {
            report(&report_keys, next);
        }
    });

    // Where each tab and the strip are, only for an indicator to move between.
    let places = looks.indicator.as_ref().map(|view| {
        let strip_at = cx.signal(Rect::ZERO);
        let tabs: Vec<Signal<Rect>> = (0..count).map(|_| cx.signal(Rect::ZERO)).collect();
        (view.clone(), strip_at, tabs)
    });
    if let Some((view, strip_at, tabs)) = &places {
        strip = strip.child(indicator(view.clone(), selected, *strip_at, tabs.clone()));
    }

    for (index, (title, handle)) in titles.into_iter().zip(&handles).enumerate() {
        let state = TabState {
            index,
            title: title.clone(),
            selected,
            watch: whole.map(|_| Watch::new()),
            whole,
        };
        let watch = state.watch;
        let is_open = move || selected.get() == index;
        let changed = changed.clone();
        let handle = *handle;
        let mut tab = match &looks.tab {
            Some(view) => view(state).aria_label(title),
            None => themed(state),
        };
        tab = tab
            .role(Role::Tab)
            .aria_value_rx(move || SharedStr::from(if is_open() { "selected" } else { "" }))
            .focusable_rx(move || in_tab_order(selected.get(), index, count))
            .focus_handle(handle)
            .on_click_event(move |e| {
                // It could not be focused while it was not selected.
                e.focus(handle);
                if selected.get_untracked() != index {
                    selected.set(index);
                    report(&changed, index);
                }
            });
        if let Some(watch) = watch {
            tab = watch.keyboard(watch.pointer(tab));
        }
        if let Some((_, _, tabs)) = &places {
            tab = tab.child(measure(tabs[index]));
        }
        strip = strip.child(tab);
    }
    match &places {
        Some((_, strip_at, _)) => strip.child(measure(*strip_at)),
        None => strip,
    }
}

/// The app's indicator over the selected tab. It appears once that tab has a
/// place, so that it does not fly in from the corner.
fn indicator(
    view: Part<IndicatorState>,
    selected: Signal<usize>,
    strip: Signal<Rect>,
    tabs: Vec<Signal<Rect>>,
) -> Element {
    let at = memo(move || {
        let tab = tabs.get(selected.get())?.get();
        let strip = strip.get();
        (tab.width > 0.0 && strip.width > 0.0)
            .then(|| Rect::new(tab.x - strip.x, tab.y - strip.y, tab.width, tab.height))
    });
    let placed = memo(move || at.get().is_some());
    show(placed, move |_| {
        let last = move || at.get().unwrap_or(Rect::ZERO);
        view(IndicatorState { selected })
            .absolute()
            .left_rx(move || last().x)
            .top_rx(move || last().y)
            .width_rx(move || last().width)
            .height_rx(move || last().height)
            .pointer_events(false)
    })
}
