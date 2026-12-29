//! Create and edit form with validation, inline password generation, and tag parsing.

use crate::icons;
use crate::model::{Category, PasswordRevision, VaultItem};
use crate::state::{DetailMode, VaultState};
use crate::widgets::{section_label, strength_meter};
use mara::prelude::*;

pub fn edit_view(cx: Scope, state: VaultState, editing_id: Option<u64>) -> Element {
    let theme = state.theme;
    let existing = editing_id.and_then(|id| {
        state
            .items
            .with_untracked(|list| list.iter().find(|i| i.id == id).cloned())
    });

    let title = cx.signal(existing.as_ref().map_or(String::new(), |i| i.title.clone()));
    let category_idx = cx.signal(existing.as_ref().map_or(0, |i| i.category.index()));
    let username = cx.signal(
        existing
            .as_ref()
            .map_or(String::new(), |i| i.username.clone()),
    );
    let password = cx.signal(existing.as_ref().map_or_else(
        || state.generated_password.get_untracked(),
        |i| i.password.clone(),
    ));
    let website = cx.signal(
        existing
            .as_ref()
            .map_or(String::new(), |i| i.website.clone()),
    );
    let tags_text = cx.signal(
        existing
            .as_ref()
            .map_or(String::new(), |i| i.tags.join(", ")),
    );
    let notes = cx.signal(existing.as_ref().map_or(String::new(), |i| i.notes.clone()));
    let favorite = cx.signal(existing.as_ref().is_some_and(|i| i.favorite));
    let has_totp = cx.signal(existing.as_ref().is_some_and(|i| i.totp_secret.is_some()));
    let show_pw = cx.signal(editing_id.is_none());
    let submitted = cx.signal(false);

    let title_invalid = move || submitted.get() && title.with(|s| s.trim().is_empty());
    let website_invalid = move || {
        submitted.get()
            && website.with(|s| {
                let t = s.trim();
                !t.is_empty() && t.contains(' ')
            })
    };
    let password_invalid = move || {
        submitted.get()
            && Category::from_index(category_idx.get()) == Category::Login
            && password.with(|s| s.is_empty())
    };

    let save = move || {
        submitted.set(true);
        let t = title.get_untracked().trim().to_string();
        let w = website.get_untracked().trim().to_string();
        let cat = Category::from_index(category_idx.get_untracked());
        let p = password.get_untracked();
        if t.is_empty()
            || (!w.is_empty() && w.contains(' '))
            || (cat == Category::Login && p.is_empty())
        {
            return;
        }
        let parsed_tags: Vec<String> = tags_text
            .get_untracked()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        if let Some(id) = editing_id {
            state.items.update(|list| {
                if let Some(item) = list.iter_mut().find(|i| i.id == id) {
                    if item.password != p && !item.password.is_empty() {
                        let prev = item.password.clone();
                        item.history.insert(
                            0,
                            PasswordRevision {
                                changed_on: "2026-12-26".to_string(),
                                password: prev,
                            },
                        );
                    }
                    item.title = t;
                    item.category = cat;
                    item.username = username.get_untracked().trim().to_string();
                    item.password = p;
                    item.website = w;
                    item.tags = parsed_tags;
                    item.notes = notes.get_untracked();
                    item.favorite = favorite.get_untracked();
                    item.totp_secret = has_totp.get_untracked().then(|| {
                        item.totp_secret
                            .clone()
                            .unwrap_or_else(|| format!("KEYWELL-{id:04}-TOTP"))
                    });
                    item.updated_on = "2026-12-26".to_string();
                }
            });
            state.select(id);
        } else {
            let id = state.next_id.get_untracked();
            state.next_id.set(id + 1);
            let new_item = VaultItem {
                id,
                title: t,
                category: cat,
                username: username.get_untracked().trim().to_string(),
                password: p,
                website: w,
                tags: parsed_tags,
                notes: notes.get_untracked(),
                favorite: favorite.get_untracked(),
                totp_secret: has_totp
                    .get_untracked()
                    .then(|| format!("KEYWELL-{id:04}-TOTP")),
                updated_on: "2026-12-26".to_string(),
                created_on: "2026-12-26".to_string(),
                history: Vec::new(),
                hue: ((id * 53) % 360) as f32,
            };
            state.items.update(|list| list.insert(0, new_item));
            state.select(id);
        }
    };

    let form_heading = if editing_id.is_some() {
        "Edit item"
    } else {
        "New item"
    };

    fn err_text<F: Fn() -> bool + 'static>(
        theme: Signal<Theme>,
        msg: &'static str,
        show_when: F,
    ) -> Element {
        show(show_when, move |_| {
            text(msg)
                .font_size(12.0)
                .color_rx(move || theme.with(|t| t.colors.danger_text))
        })
    }

    let header = row()
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            text(form_heading)
                .font_size(20.0)
                .font_weight(weight::SEMIBOLD),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    button("Cancel")
                        .ghost()
                        .test_id("edit-cancel")
                        .on_click(move || {
                            state.mode.set(DetailMode::View);
                            state.touch();
                        }),
                )
                .child(
                    button("Save")
                        .primary()
                        .icon(icons::CHECK)
                        .test_id("edit-save")
                        .on_click(save),
                ),
        );

    let form_card = card()
        .gap(14.0)
        .child(
            column()
                .gap(5.0)
                .child(label("Title"))
                .child(
                    text_input(title)
                        .placeholder("e.g. GitHub")
                        .test_id("edit-title")
                        .invalid(title_invalid),
                )
                .child(err_text(theme, "Title is required.", title_invalid)),
        )
        .child(
            column()
                .gap(5.0)
                .child(label("Category"))
                .child(segmented(category_idx, ["Login", "Card", "Note", "Key"])),
        )
        .child(
            column().gap(5.0).child(label("Username or email")).child(
                text_input(username)
                    .placeholder("you@example.com")
                    .test_id("edit-username"),
            ),
        )
        .child(
            column()
                .gap(5.0)
                .child(
                    row()
                        .align(Align::Center)
                        .justify(Justify::SpaceBetween)
                        .child(label("Password"))
                        .child(
                            button("Generate")
                                .small()
                                .ghost()
                                .icon(icons::REFRESH)
                                .on_click(move || {
                                    state.regenerate();
                                    password.set(state.generated_password.get_untracked());
                                    show_pw.set(true);
                                }),
                        ),
                )
                .child(show_else(
                    move || show_pw.get(),
                    move |_| {
                        text_input(password)
                            .test_id("edit-password")
                            .invalid(password_invalid)
                            .suffix(
                                icon_button(icons::EYE_OFF, "Hide password")
                                    .small()
                                    .on_click(move || show_pw.set(false)),
                            )
                    },
                    move |_| {
                        text_input(password)
                            .password()
                            .test_id("edit-password")
                            .invalid(password_invalid)
                            .suffix(
                                icon_button(icons::EYE, "Reveal password")
                                    .small()
                                    .on_click(move || show_pw.set(true)),
                            )
                    },
                ))
                .child(dynamic(move |_| strength_meter(&password.get())))
                .child(err_text(
                    theme,
                    "Logins require a password.",
                    password_invalid,
                )),
        )
        .child(
            column()
                .gap(5.0)
                .child(label("Website"))
                .child(
                    text_input(website)
                        .placeholder("example.com")
                        .test_id("edit-website")
                        .invalid(website_invalid),
                )
                .child(err_text(
                    theme,
                    "Website cannot contain spaces.",
                    website_invalid,
                )),
        )
        .child(
            column()
                .gap(5.0)
                .child(label("Tags (comma separated)"))
                .child(
                    text_input(tags_text)
                        .placeholder("work, engineering")
                        .test_id("edit-tags"),
                ),
        )
        .child(
            column()
                .gap(5.0)
                .child(label("Notes"))
                .child(text_area(notes).rows(3, 6).test_id("edit-notes")),
        )
        .child(divider())
        .child(
            row()
                .gap(24.0)
                .align(Align::Center)
                .child(switch(favorite).label("Favorite"))
                .child(switch(has_totp).label("Enable one-time code")),
        );

    column()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .bg_rx(move || theme.with(|t| t.colors.surface))
        .overflow(Overflow::Scroll)
        .child(
            column()
                .max_width(680.0)
                .width(pct(100.0))
                .padding(24.0)
                .gap(16.0)
                .child(header)
                .child(form_card)
                .child(section_label(
                    "Changes stay in memory for this demo session.",
                )),
        )
}
