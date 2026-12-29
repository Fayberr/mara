//! Searchable item list backed by `virtual_list` with 2,000 entries and arrow navigation.

use crate::icons;
use crate::model::{Filter, VaultItem};
use crate::state::{DetailMode, VaultState};
use crate::widgets::{fmt_count, icon, initials_badge};
use mara::prelude::*;

fn filter_heading(filter: &Filter) -> String {
    match filter {
        Filter::All => "All Items".to_string(),
        Filter::Favorites => "Favorites".to_string(),
        Filter::Category(cat) => cat.label().to_string(),
        Filter::Tag(tag) => format!("#{tag}"),
    }
}

fn item_row(state: VaultState, item: Signal<VaultItem>) -> Element {
    let theme = state.theme;
    let id = item.get_untracked().id;
    let is_selected = move || state.selected_id.get() == Some(id);

    let init = item.with_untracked(|i| i.initials());
    let hue = item.with_untracked(|i| i.hue);

    row()
        .height(54.0)
        .padding((6.0, 10.0))
        .gap(10.0)
        .align(Align::Center)
        .cursor(CursorIcon::Pointer)
        .role(Role::ListItem)
        .test_id(format!("item-{id}"))
        .border_bottom(1.0, Color::TRANSPARENT)
        .border_color_rx(move || theme.with(|t| t.colors.border))
        .bg_rx(move || {
            let sel = is_selected();
            theme.with(|t| {
                if sel {
                    t.colors.accent_subtle
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .hover(move |s| {
            s.bg_rx(move || {
                let sel = is_selected();
                theme.with(|t| {
                    if sel {
                        t.colors.accent_subtle
                    } else {
                        t.colors.hover
                    }
                })
            })
        })
        .on_click(move || state.select(id))
        .child(
            column()
                .width(3.0)
                .height(28.0)
                .shrink(0.0)
                .rounded_full()
                .bg_rx(move || {
                    let sel = is_selected();
                    theme.with(|t| {
                        if sel {
                            t.colors.accent
                        } else {
                            Color::TRANSPARENT
                        }
                    })
                }),
        )
        .child(initials_badge(init, hue, 34.0))
        .child(
            column()
                .grow(1.0)
                .min_width(0.0)
                .gap(2.0)
                .child(
                    row()
                        .gap(6.0)
                        .align(Align::Center)
                        .child(
                            text_rx(move || item.with(|i| i.title.clone()))
                                .font_size(13.0)
                                .font_weight_rx(move || {
                                    if is_selected() {
                                        weight::SEMIBOLD
                                    } else {
                                        weight::MEDIUM
                                    }
                                })
                                .grow(1.0)
                                .min_width(0.0)
                                .max_lines(1)
                                .ellipsis(true),
                        )
                        .child(show(
                            move || item.with(|i| i.favorite),
                            move |_| {
                                row()
                                    .color_rx(move || theme.with(crate::theme::warning_color))
                                    .child(icon(icons::STAR_FILLED, 11.0))
                            },
                        )),
                )
                .child(
                    text_rx(move || item.with(|i| i.username.clone()))
                        .font_size(12.0)
                        .color_rx(move || theme.with(|t| t.colors.text_muted))
                        .max_lines(1)
                        .ellipsis(true),
                ),
        )
}

pub fn list_pane(state: VaultState) -> Element {
    let theme = state.theme;

    let clear_btn = show(
        move || !state.search.with(|s| s.is_empty()),
        move |_| {
            icon_button(icons::CLOSE, "Clear search")
                .small()
                .size(24.0)
                .test_id("search-clear")
                .on_click(move || {
                    state.search.set(String::new());
                    state.list_scroll.jump_to_start();
                    let first = state
                        .filtered
                        .with_untracked(|list| list.first().map(|i| i.id));
                    state.selected_id.set(first);
                    state.reveal_password.set(false);
                    state.touch();
                })
        },
    );

    let header = column()
        .padding((12.0, 12.0, 10.0, 12.0))
        .gap(10.0)
        .border_bottom(1.0, Color::TRANSPARENT)
        .border_color_rx(move || theme.with(|t| t.colors.border))
        .child(
            row()
                .align(Align::Center)
                .gap(8.0)
                .child(
                    row()
                        .grow(1.0)
                        .min_width(0.0)
                        .align(Align::Baseline)
                        .gap(8.0)
                        .child(
                            text_rx(move || state.filter.with(filter_heading))
                                .font_size(15.0)
                                .font_weight(weight::SEMIBOLD)
                                .grow(1.0)
                                .text_wrap(false)
                                .ellipsis(true),
                        )
                        .child(
                            text_rx(move || fmt_count(state.filtered.with(Vec::len)))
                                .font_size(11.5)
                                .tabular_nums(true)
                                .test_id("list-count")
                                .color_rx(move || theme.with(|t| t.colors.text_muted)),
                        ),
                )
                .child(
                    icon_button(icons::PLUS, "New item")
                        .small()
                        .test_id("new-item-button")
                        .on_click(move || {
                            state.mode.set(DetailMode::Create);
                            state.touch();
                        }),
                ),
        )
        .child(
            text_input(state.search)
                .placeholder("Search vault (Ctrl+F)")
                .test_id("search-input")
                .focus_handle(state.search_focus)
                .prefix(icon(icons::SEARCH, 13.0))
                .suffix(clear_btn)
                .on_change(move |_| {
                    state.list_scroll.jump_to_start();
                    let first = state
                        .filtered
                        .with_untracked(|list| list.first().map(|i| i.id));
                    state.selected_id.set(first);
                    state.reveal_password.set(false);
                    state.touch();
                }),
        );

    let build_list = move |_: Scope| {
        virtual_list(
            state.filtered,
            54.0,
            |item| item.id,
            move |_, item| item_row(state, item),
        )
        .grow(1.0)
        .min_height(0.0)
        .role(Role::List)
        .test_id("item-list")
        .scroll_handle(state.list_scroll)
        .reset_on(state.filter)
    };

    let build_empty = move |_: Scope| {
        column()
            .grow(1.0)
            .center()
            .padding(24.0)
            .gap(10.0)
            .child(
                row()
                    .size(42.0)
                    .center()
                    .radius(12.0)
                    .bg_rx(move || theme.with(|t| t.colors.sunken))
                    .color_rx(move || theme.with(|t| t.colors.text_muted))
                    .child(icon(icons::SEARCH, 18.0)),
            )
            .child(
                text("No matching items")
                    .font_size(14.0)
                    .font_weight(weight::SEMIBOLD),
            )
            .child(
                text_rx(move || {
                    let q = state.search.get();
                    if q.is_empty() {
                        "This view has no entries yet.".to_string()
                    } else {
                        format!("Nothing matched \"{q}\".")
                    }
                })
                .font_size(12.5)
                .text_align(TextAlign::Center)
                .color_rx(move || theme.with(|t| t.colors.text_muted)),
            )
            .child(show(
                move || !state.search.with(|s| s.is_empty()),
                move |_| {
                    button("Clear search").small().on_click(move || {
                        state.search.set(String::new());
                        state.touch();
                    })
                },
            ))
    };

    column()
        .width(276.0)
        .shrink(0.0)
        .bg_rx(move || theme.with(|t| t.colors.canvas))
        .border_right(1.0, Color::TRANSPARENT)
        .border_color_rx(move || theme.with(|t| t.colors.border))
        .child(header)
        .child(show_else(
            move || state.filtered.with(|l| !l.is_empty()),
            build_list,
            build_empty,
        ))
}
