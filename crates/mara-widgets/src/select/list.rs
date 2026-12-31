//! The list that drops from a select or combobox. Only the rows in view are
//! mounted, so it takes any number of options.

use super::{SelectOption, view};
use crate::part::Part;
use crate::theme::Theme;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Point, Rect, SharedStr};
use mara_ui::{Element, Interactive, Role, ScrollHandle, Styled, column, show, virtual_list};
use std::rc::Rc;

pub(crate) const ROW: f32 = 30.0;
/// Rows shown before the list scrolls.
pub(crate) const VISIBLE: usize = 8;

/// What the list shows and where its highlight is.
#[derive(Clone)]
pub(crate) struct List {
    pub options: Rc<Vec<SharedStr>>,
    /// Indices into `options` that are shown, in ascending order.
    pub shown: Signal<Vec<usize>>,
    /// The highlighted position in `shown`.
    pub highlight: Signal<usize>,
    pub scroll: ScrollHandle,
    pub row_height: f32,
    /// The option that is currently chosen.
    pub chosen: Rc<dyn Fn() -> Option<usize>>,
}

impl List {
    /// Highlights `position`, clamped, and scrolls it into view.
    pub fn highlight_at(&self, position: usize) {
        let count = self.shown.with_untracked(Vec::len);
        let position = position.min(count.saturating_sub(1));
        self.highlight.set(position);
        let info = untrack(|| self.scroll.info());
        let top = position as f32 * self.row_height;
        if top < info.offset.y {
            self.scroll.scroll_to(Point::new(0.0, top));
        } else if top + self.row_height > info.offset.y + info.viewport.height
            && info.viewport.height > 0.0
        {
            self.scroll.scroll_to(Point::new(
                0.0,
                top + self.row_height - info.viewport.height,
            ));
        }
    }

    /// Moves the highlight by `step` rows, stopping at the ends.
    pub fn move_by(&self, step: isize) {
        let now = self.highlight.get_untracked();
        self.highlight_at(now.saturating_add_signed(step));
    }

    /// Opening: puts the highlight on the chosen option and brings it near the
    /// top of the view.
    pub fn start(&self) {
        let chosen = (self.chosen)();
        let position = chosen
            .and_then(|c| {
                self.shown
                    .with_untracked(|shown| shown.binary_search(&c).ok())
            })
            .unwrap_or(0);
        self.start_at(position);
    }

    /// Starts near a position even when no option is selected.
    pub fn start_at(&self, position: usize) {
        self.highlight.set(position);
        self.scroll.scroll_to_index(position.saturating_sub(3));
    }

    pub fn current(&self) -> Option<usize> {
        let position = self.highlight.get_untracked();
        self.shown
            .with_untracked(|shown| shown.get(position).copied())
    }
}

/// The views of the parts an app replaced; `None` is the themed look.
#[derive(Clone, Default)]
pub(crate) struct Parts {
    pub option: Option<Part<SelectOption>>,
    pub popup: Option<Part<Element>>,
    pub empty: Option<Part<()>>,
    /// The popup's width; `None` is the width of the control.
    pub width: Option<f32>,
}

fn option_row(
    theme: Signal<Theme>,
    list: &List,
    index: usize,
    choose: Rc<dyn Fn(usize)>,
    part: Option<&Part<SelectOption>>,
) -> Element {
    let state = SelectOption {
        index,
        label: list.options.get(index).cloned().unwrap_or_default(),
        list: list.clone(),
    };
    let label = state.label.clone();
    let root = match part {
        Some(build) => build(state.clone()),
        None => view::option(theme, state.clone()),
    };
    let (shown, highlight) = (list.shown, list.highlight);
    let selected = state.clone();
    root.height(list.row_height)
        .role(Role::ListOption)
        .focusable(false)
        .aria_selected_rx(move || selected.selected())
        .aria_label(label)
        .aria_value_rx(move || {
            SharedStr::from(match (state.selected(), state.highlighted()) {
                (true, true) => "selected highlighted",
                (true, false) => "selected",
                (false, true) => "highlighted",
                (false, false) => "",
            })
        })
        .on_pointer_move(move |_| {
            if let Ok(at) = shown.with_untracked(|s| s.binary_search(&index))
                && highlight.get_untracked() != at
            {
                highlight.set(at);
            }
        })
        // The focus stays where the typing happens.
        .on_pointer_down(|e| e.prevent_default())
        .on_click(move || choose(index))
}

/// The panel holding the options.
/// Unless told otherwise it is as wide as the control it belongs to (`anchor`,
/// as last painted): a virtualized list has no widest row to size itself by.
pub(crate) fn panel(
    theme: Signal<Theme>,
    list: &List,
    choose: Rc<dyn Fn(usize)>,
    anchor: Option<Rect>,
    parts: &Parts,
) -> Element {
    let shown = list.shown;
    let rows = list.clone();
    let scroll = list.scroll;
    let height = list.row_height;
    let option = parts.option.clone();
    let view = move |_: Scope, item: Signal<usize>| {
        option_row(
            theme,
            &rows,
            item.get_untracked(),
            choose.clone(),
            option.as_ref(),
        )
    };
    let empty = parts.empty.clone();
    let options = column()
        .child(
            virtual_list(shown, height, |i| *i, view)
                .scroll_handle(scroll)
                .height_rx(move || shown.with(|s| s.len().min(VISIBLE)) as f32 * height),
        )
        .child(show(
            move || shown.with(Vec::is_empty),
            move |_| match &empty {
                Some(build) => build(()),
                None => view::empty(theme),
            },
        ));
    let root = match &parts.popup {
        Some(build) => build(options),
        None => view::popup(theme, options),
    };
    let width = parts.width.or_else(|| anchor.map(|r| r.width));
    root.width(width.unwrap_or(240.0))
        .role(Role::ListBox)
        .on_pointer_down(|e| e.prevent_default())
}
