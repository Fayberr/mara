//! The list that drops from a select or combobox. Only the rows in view are
//! mounted, so it takes any number of options.

use crate::icons;
use crate::style::{glyph, token};
use crate::surface::surface;
use crate::theme::Theme;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Color, Point, Rect, SharedStr};
use mara_ui::{
    Align, Element, Interactive, Role, ScrollHandle, Styled, column, row, show, text, virtual_list,
};
use std::cell::Cell;
use std::rc::Rc;

pub(super) const ROW: f32 = 30.0;
/// Rows shown before the list scrolls.
pub(super) const VISIBLE: usize = 8;

/// What the list shows and where its highlight is.
#[derive(Clone)]
pub(super) struct List {
    pub options: Rc<Vec<SharedStr>>,
    /// Indices into `options` that are shown, in ascending order.
    pub shown: Signal<Vec<usize>>,
    /// The highlighted position in `shown`.
    pub highlight: Signal<usize>,
    pub scroll: ScrollHandle,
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
        let top = position as f32 * ROW;
        if top < info.offset.y {
            self.scroll.scroll_to(Point::new(0.0, top));
        } else if top + ROW > info.offset.y + info.viewport.height && info.viewport.height > 0.0 {
            self.scroll
                .scroll_to(Point::new(0.0, top + ROW - info.viewport.height));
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
        self.highlight.set(position);
        self.scroll.scroll_to_index(position.saturating_sub(3));
    }

    pub fn current(&self) -> Option<usize> {
        let position = self.highlight.get_untracked();
        self.shown
            .with_untracked(|shown| shown.get(position).copied())
    }
}

fn option_row(
    theme: Signal<Theme>,
    list: &List,
    index: usize,
    choose: Rc<dyn Fn(usize)>,
) -> Element {
    let label = list.options.get(index).cloned().unwrap_or_default();
    let (shown, highlight) = (list.shown, list.highlight);
    let lit = move || {
        let at = highlight.get();
        shown.with(|s| s.get(at) == Some(&index))
    };
    let chosen = list.chosen.clone();
    let also = list.chosen.clone();
    let value = lit;
    row()
        .height(ROW)
        .align(Align::Center)
        .gap(8.0)
        .padding_x(8.0)
        .radius_rx(token(theme, |t| t.radius.sm + 1.0))
        .role(Role::ListOption)
        .focusable(false)
        .aria_label(label.clone())
        .aria_value_rx(move || {
            SharedStr::from(match (also() == Some(index), value()) {
                (true, true) => "selected highlighted",
                (true, false) => "selected",
                (false, true) => "highlighted",
                (false, false) => "",
            })
        })
        .bg_rx(move || {
            let on = lit();
            theme.with(|t| {
                if on {
                    t.colors.active
                } else {
                    Color::TRANSPARENT
                }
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
        .child(
            column()
                .size(16.0)
                .shrink(0.0)
                .color_rx(token(theme, |t| t.colors.accent_text))
                .child(
                    glyph(icons::CHECK, 16.0)
                        .opacity_rx(move || if chosen() == Some(index) { 1.0 } else { 0.0 }),
                ),
        )
        .child(text(label).grow(1.0).max_lines(1).ellipsis(true))
}

/// The panel holding the options.
/// The list is exactly as wide as the control it belongs to (`anchor`, as
/// last painted): a virtualized list has no widest row to size itself by.
pub(super) fn panel(
    theme: Signal<Theme>,
    list: &List,
    choose: Rc<dyn Fn(usize)>,
    anchor: &Cell<Option<Rect>>,
) -> Element {
    let shown = list.shown;
    let rows = list.clone();
    let view = move |_: Scope, item: Signal<usize>| {
        option_row(theme, &rows, item.get_untracked(), choose.clone())
    };
    let items = move || shown.get();
    let none = move || shown.with(Vec::is_empty);
    surface(column(), theme)
        .width(anchor.get().map_or(240.0, |r| r.width))
        .padding(4.0)
        .role(Role::ListBox)
        .on_pointer_down(|e| e.prevent_default())
        .child(
            virtual_list(items, ROW, |i| *i, view)
                .scroll_handle(list.scroll)
                .height_rx(move || shown.with(|s| s.len().min(VISIBLE)) as f32 * ROW),
        )
        .child(show(none, move |_| {
            text("No matches")
                .padding((6.0, 10.0))
                .color_rx(token(theme, |t| t.colors.text_muted))
        }))
}
