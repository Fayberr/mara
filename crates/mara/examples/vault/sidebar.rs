//! Sidebar with vault navigation, categories, tag counts, theme toggle, and auto-lock.

use crate::icons;
use crate::model::{Category, Filter};
use crate::state::{AUTO_LOCK_PRESETS, DetailMode, VaultState};
use crate::widgets::{fmt_count, icon, section_label};
use mara::prelude::*;

fn nav_row(
    state: VaultState,
    glyph: &'static str,
    title: impl Into<SharedStr>,
    count: impl Fn() -> usize + 'static,
    active: impl Fn() -> bool + 'static,
    test_name: impl Into<SharedStr>,
    on_press: impl Fn() + 'static,
) -> Element {
    let theme = state.theme;
    let active = std::rc::Rc::new(active);
    let a1 = active.clone();
    let a2 = active.clone();
    let a3 = active;
    row()
        .height(30.0)
        .padding_x(9.0)
        .gap(8.0)
        .align(Align::Center)
        .radius(7.0)
        .cursor(CursorIcon::Pointer)
        .role(Role::Button)
        .test_id(test_name)
        .focusable(true)
        .bg_rx(move || {
            let on = a1();
            theme.with(|t| {
                if on {
                    t.colors.accent_subtle
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .color_rx(move || {
            let on = a2();
            theme.with(|t| {
                if on {
                    t.colors.accent_text
                } else {
                    t.colors.text_secondary
                }
            })
        })
        .hover(move |s| s.bg_rx(move || theme.with(|t| t.colors.hover)))
        .on_click(on_press)
        .child(icon(glyph, 14.0))
        .child(
            row()
                .grow(1.0)
                .min_width(0.0)
                .align(Align::Baseline)
                .gap(8.0)
                .child(
                    text(title)
                        .font_size(13.0)
                        .font_weight_rx(move || {
                            if a3() {
                                weight::SEMIBOLD
                            } else {
                                weight::MEDIUM
                            }
                        })
                        .grow(1.0)
                        .text_wrap(false)
                        .ellipsis(true),
                )
                .child(
                    text_rx(move || fmt_count(count()))
                        .font_size(11.5)
                        .tabular_nums(true)
                        .color_rx(move || theme.with(|t| t.colors.text_muted)),
                ),
        )
}

pub fn sidebar(state: VaultState) -> Element {
    let theme = state.theme;

    let brand = row()
        .height(52.0)
        .padding_x(14.0)
        .gap(9.0)
        .align(Align::Center)
        .child(
            row()
                .size(26.0)
                .center()
                .radius(7.0)
                .bg_rx(move || theme.with(|t| t.colors.accent))
                .color_rx(move || theme.with(|t| t.colors.on_accent))
                .child(icon(icons::SHIELD_LOCK, 15.0)),
        )
        .child(
            column()
                .grow(1.0)
                .child(
                    text("Keywell")
                        .font_size(14.0)
                        .font_weight(weight::SEMIBOLD),
                )
                .child(
                    text("Personal vault")
                        .font_size(11.0)
                        .color_rx(move || theme.with(|t| t.colors.text_muted)),
                ),
        )
        .child(
            icon_button(icons::LOCK, "Lock vault")
                .small()
                .test_id("lock-button")
                .on_click(move || state.lock()),
        );

    let quick = column()
        .padding_x(10.0)
        .gap(2.0)
        .child(nav_row(
            state,
            icons::LAYERS,
            "All Items",
            move || state.counts.with(|c| c.all),
            move || {
                state.mode.get() != DetailMode::Generator
                    && matches!(state.filter.get(), Filter::All)
            },
            "nav-all",
            move || {
                state.mode.set(DetailMode::View);
                state.set_filter(Filter::All);
            },
        ))
        .child(nav_row(
            state,
            icons::STAR,
            "Favorites",
            move || state.counts.with(|c| c.favorites),
            move || {
                state.mode.get() != DetailMode::Generator
                    && matches!(state.filter.get(), Filter::Favorites)
            },
            "nav-favorites",
            move || {
                state.mode.set(DetailMode::View);
                state.set_filter(Filter::Favorites);
            },
        ));

    let categories = column()
        .padding_x(10.0)
        .gap(2.0)
        .child(
            row()
                .padding((12.0, 9.0, 4.0, 9.0))
                .child(section_label("CATEGORIES")),
        )
        .children(Category::ALL.into_iter().map(move |cat| {
            nav_row(
                state,
                VaultState::category_icon(cat),
                cat.label(),
                move || state.counts.with(|c| c.categories[cat.index()]),
                move || {
                    state.mode.get() != DetailMode::Generator
                        && matches!(state.filter.get(), Filter::Category(c) if c == cat)
                },
                format!("nav-cat-{}", cat.index()),
                move || {
                    state.mode.set(DetailMode::View);
                    state.set_filter(Filter::Category(cat));
                },
            )
        }));

    let tags_memo = state.counts;
    let tags = column()
        .padding_x(10.0)
        .gap(2.0)
        .child(
            row()
                .padding((12.0, 9.0, 4.0, 9.0))
                .child(section_label("TAGS")),
        )
        .child(each(
            move || tags_memo.with(|c| c.tags.clone()),
            |(tag, _)| tag.clone(),
            move |_, entry| {
                let tag = entry.get_untracked().0;
                let tag_nav = tag.clone();
                let tag_active = tag.clone();
                let test_name = format!("nav-tag-{tag}");
                nav_row(
                    state,
                    icons::TAG,
                    tag,
                    move || entry.get().1,
                    move || {
                        state.mode.get() != DetailMode::Generator
                            && matches!(state.filter.get(), Filter::Tag(ref t) if t == &tag_active)
                    },
                    test_name,
                    move || {
                        state.mode.set(DetailMode::View);
                        state.set_filter(Filter::Tag(tag_nav.clone()));
                    },
                )
            },
        ));

    let generator_active = move || state.mode.get() == DetailMode::Generator;
    let footer = column()
        .padding(10.0)
        .gap(6.0)
        .bg_rx(move || theme.with(|t| t.colors.sunken))
        .child(
            row()
                .height(30.0)
                .padding_x(9.0)
                .gap(8.0)
                .align(Align::Center)
                .radius(7.0)
                .cursor(CursorIcon::Pointer)
                .role(Role::Button)
                .test_id("nav-generator")
                .focusable(true)
                .bg_rx(move || {
                    let on = generator_active();
                    theme.with(|t| {
                        if on {
                            t.colors.accent_subtle
                        } else {
                            Color::TRANSPARENT
                        }
                    })
                })
                .color_rx(move || {
                    let on = generator_active();
                    theme.with(|t| {
                        if on {
                            t.colors.accent_text
                        } else {
                            t.colors.text_secondary
                        }
                    })
                })
                .hover(move |s| s.bg_rx(move || theme.with(|t| t.colors.hover)))
                .on_click(move || {
                    state.mode.set(DetailMode::Generator);
                    state.touch();
                })
                .child(icon(icons::SLIDERS, 14.0))
                .child(
                    text("Generator")
                        .font_size(13.0)
                        .font_weight(weight::MEDIUM),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .align(Align::Center)
                .child(
                    row()
                        .grow(1.0)
                        .height(28.0)
                        .padding_x(8.0)
                        .gap(6.0)
                        .align(Align::Center)
                        .radius(7.0)
                        .cursor(CursorIcon::Pointer)
                        .role(Role::Button)
                        .test_id("autolock-cycle")
                        .focusable(true)
                        .color_rx(move || theme.with(|t| t.colors.text_muted))
                        .hover(move |s| s.bg_rx(move || theme.with(|t| t.colors.hover)))
                        .on_click(move || state.cycle_auto_lock())
                        .child(icon(icons::CLOCK, 13.0))
                        .child(
                            text_rx(move || {
                                let secs = state.auto_lock_secs.get();
                                let label = AUTO_LOCK_PRESETS
                                    .iter()
                                    .find(|&&(s, _)| s == secs)
                                    .map_or("5 min", |&(_, l)| l);
                                format!("Lock: {label}")
                            })
                            .font_size(11.5)
                            .text_wrap(false),
                        ),
                )
                .child(show_else(
                    move || theme.with(|t| t.dark),
                    move |_| {
                        icon_button(icons::SUN, "Switch to light theme")
                            .small()
                            .test_id("theme-toggle")
                            .on_click(move || state.toggle_theme())
                    },
                    move |_| {
                        icon_button(icons::MOON, "Switch to dark theme")
                            .small()
                            .test_id("theme-toggle")
                            .on_click(move || state.toggle_theme())
                    },
                )),
        );

    column()
        .width(214.0)
        .shrink(0.0)
        .bg_rx(move || theme.with(|t| t.colors.sunken))
        .border_right(1.0, Color::TRANSPARENT)
        .border_color_rx(move || theme.with(|t| t.colors.border))
        .child(brand)
        .child(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Scroll)
                .padding_bottom(8.0)
                .child(quick)
                .child(categories)
                .child(tags),
        )
        .child(divider())
        .child(footer)
}
