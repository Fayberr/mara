//! Detail pane displaying the selected item's fields, reveal/copy, strength,
//! TOTP countdown ring, notes, password history, and metadata.

use crate::icons;
use crate::model::{VaultItem, masked_secret};
use crate::state::{CopiedField, DetailMode, VaultState};
use crate::theme::mono_font;
use crate::widgets::{
    highlighted_password, icon, initials_badge, is_copied, section_label, strength_meter, totp_row,
};
use mara::prelude::*;

fn field_row(
    state: VaultState,
    heading: &'static str,
    copy_label: &'static str,
    value: String,
    copy_kind: CopiedField,
    copy_id: &'static str,
    mono: bool,
) -> Element {
    let copied = move || is_copied(state, copy_kind);
    let to_copy = value.clone();
    row()
        .padding((10.0, 14.0))
        .gap(12.0)
        .align(Align::Center)
        .child(
            column()
                .grow(1.0)
                .min_width(0.0)
                .gap(2.0)
                .child(section_label(heading))
                .child(if mono {
                    text(value)
                        .font_family(mono_font())
                        .font_size(13.5)
                        .text_wrap(false)
                        .ellipsis(true)
                        .selectable()
                } else {
                    text(value)
                        .font_size(13.5)
                        .text_wrap(false)
                        .ellipsis(true)
                        .selectable()
                }),
        )
        .child(
            icon_button(icons::COPY, copy_label)
                .small()
                .test_id(copy_id)
                .on_click_event(move |e| state.copy(e, copy_kind, to_copy.clone())),
        )
        .child(show(copied, move |_| badge("Copied").tone(Tone::Success)))
}

fn password_row(state: VaultState, password: String) -> Element {
    let theme = state.theme;
    let pw_for_copy = password.clone();
    let pw_for_reveal = password.clone();
    let copied = move || is_copied(state, CopiedField::Password);

    column()
        .padding((10.0, 14.0))
        .gap(8.0)
        .child(
            row()
                .gap(10.0)
                .align(Align::Center)
                .child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .gap(3.0)
                        .child(section_label("PASSWORD"))
                        .child(show_else(
                            move || state.reveal_password.get(),
                            move |_| highlighted_password(pw_for_reveal.clone(), 14.0, theme),
                            move |_| {
                                // Only bullets enter the node tree while hidden.
                                text(masked_secret())
                                    .font_family(mono_font())
                                    .font_size(15.0)
                                    .letter_spacing(1.5)
                                    .test_id("password-masked")
                                    .color_rx(move || theme.with(|t| t.colors.text_secondary))
                            },
                        )),
                )
                .child(
                    row()
                        .gap(4.0)
                        .align(Align::Center)
                        .child(show_else(
                            move || state.reveal_password.get(),
                            move |_| {
                                icon_button(icons::EYE_OFF, "Hide password")
                                    .small()
                                    .test_id("toggle-reveal")
                                    .on_click(move || {
                                        state.reveal_password.set(false);
                                        state.touch();
                                    })
                            },
                            move |_| {
                                icon_button(icons::EYE, "Reveal password")
                                    .small()
                                    .test_id("toggle-reveal")
                                    .on_click(move || {
                                        state.reveal_password.set(true);
                                        state.touch();
                                    })
                            },
                        ))
                        .child(
                            icon_button(icons::COPY, "Copy password")
                                .small()
                                .test_id("copy-password")
                                .on_click_event(move |e| {
                                    state.copy(e, CopiedField::Password, pw_for_copy.clone());
                                }),
                        )
                        .child(show(copied, move |_| badge("Copied").tone(Tone::Success))),
                ),
        )
        .child(strength_meter(&password))
}

fn empty_detail(state: VaultState) -> Element {
    let theme = state.theme;
    column()
        .grow(1.0)
        .center()
        .padding(32.0)
        .gap(12.0)
        .child(
            row()
                .size(52.0)
                .center()
                .radius(14.0)
                .bg_rx(move || theme.with(|t| t.colors.sunken))
                .color_rx(move || theme.with(|t| t.colors.text_muted))
                .child(icon(icons::SHIELD_LOCK, 24.0)),
        )
        .child(
            text("Select an item")
                .font_size(16.0)
                .font_weight(weight::SEMIBOLD),
        )
        .child(
            text("Choose an entry from the list or create a new one.")
                .font_size(13.0)
                .color_rx(move || theme.with(|t| t.colors.text_muted)),
        )
        .child(
            button("New item")
                .primary()
                .icon(icons::PLUS)
                .on_click(move || {
                    state.mode.set(DetailMode::Create);
                    state.touch();
                }),
        )
}

fn item_detail(cx: Scope, state: VaultState, item: VaultItem) -> Element {
    let theme = state.theme;
    let id = item.id;
    let title = item.title.clone();
    let initials = item.initials();
    let hue = item.hue;
    let favorite = item.favorite;

    let header = column()
        .gap(10.0)
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(initials_badge(initials, hue, 44.0))
                .child(
                    text(title)
                        .font_size(20.0)
                        .font_weight(weight::SEMIBOLD)
                        .grow(1.0)
                        .min_width(0.0)
                        .max_lines(1)
                        .ellipsis(true),
                )
                .child(
                    row()
                        .gap(4.0)
                        .shrink(0.0)
                        .align(Align::Center)
                        .child(
                            icon_button(
                                if favorite {
                                    icons::STAR_FILLED
                                } else {
                                    icons::STAR
                                },
                                if favorite {
                                    "Remove favorite"
                                } else {
                                    "Add favorite"
                                },
                            )
                            .small()
                            .test_id("favorite-button")
                            .color_rx(move || {
                                theme.with(|t| {
                                    if favorite {
                                        crate::theme::warning_color(t)
                                    } else {
                                        t.colors.text_muted
                                    }
                                })
                            })
                            .on_click(move || state.toggle_favorite(id)),
                        )
                        .child(
                            button("Edit")
                                .small()
                                .icon(icons::EDIT)
                                .test_id("edit-button")
                                .on_click(move || {
                                    state.mode.set(DetailMode::Edit(id));
                                    state.touch();
                                }),
                        )
                        .child(show_else(
                            move || state.confirm_delete.get(),
                            move |_| {
                                row()
                                    .gap(4.0)
                                    .child(
                                        button("Confirm")
                                            .small()
                                            .danger()
                                            .test_id("confirm-delete")
                                            .on_click(move || state.delete_item(id)),
                                    )
                                    .child(button("Cancel").small().ghost().on_click(move || {
                                        state.confirm_delete.set(false);
                                        state.touch();
                                    }))
                            },
                            move |_| {
                                icon_button(icons::TRASH, "Delete item")
                                    .small()
                                    .test_id("delete-button")
                                    .on_click(move || {
                                        state.confirm_delete.set(true);
                                        state.touch();
                                    })
                            },
                        )),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .align(Align::Center)
                .overflow(Overflow::Hidden)
                .child(badge(item.category.singular()).tone(Tone::Accent))
                .children(
                    item.tags
                        .iter()
                        .take(4)
                        .map(|t| badge(format!("#{t}")).tone(Tone::Neutral)),
                ),
        );

    let mut fields = card().padding(0.0).gap(0.0);
    let mut need_div = false;
    if !item.username.is_empty() {
        fields = fields.child(field_row(
            state,
            "USERNAME",
            "Copy username",
            item.username.clone(),
            CopiedField::Username,
            "copy-username",
            false,
        ));
        need_div = true;
    }
    if !item.password.is_empty() {
        if need_div {
            fields = fields.child(divider());
        }
        fields = fields.child(password_row(state, item.password.clone()));
        need_div = true;
    }
    if !item.website.is_empty() {
        if need_div {
            fields = fields.child(divider());
        }
        fields = fields.child(field_row(
            state,
            "WEBSITE",
            "Copy website",
            item.website.clone(),
            CopiedField::Website,
            "copy-website",
            false,
        ));
        need_div = true;
    }
    if let Some(secret) = item.totp_secret.clone() {
        if need_div {
            fields = fields.child(divider());
        }
        fields = fields.child(totp_row(cx, state, secret));
    }

    let notes_card = (!item.notes.is_empty()).then(|| {
        card()
            .padding((12.0, 14.0))
            .gap(6.0)
            .child(section_label("NOTES"))
            .child(
                text(item.notes.clone())
                    .font_size(13.0)
                    .line_height(1.5)
                    .selectable()
                    .color_rx(move || theme.with(|t| t.colors.text_secondary)),
            )
    });

    let history_card = (!item.history.is_empty()).then(|| {
        let mut list = column().gap(0.0);
        for (idx, rev) in item.history.iter().enumerate() {
            if idx > 0 {
                list = list.child(divider());
            }
            let pw_show = rev.password.clone();
            let pw_copy = rev.password.clone();
            let copied = move || is_copied(state, CopiedField::History(idx));
            list = list.child(
                row()
                    .padding((10.0, 14.0))
                    .gap(10.0)
                    .align(Align::Center)
                    .child(
                        column()
                            .grow(1.0)
                            .min_width(0.0)
                            .gap(2.0)
                            .child(
                                text(format!("Changed {}", rev.changed_on))
                                    .font_size(11.5)
                                    .color_rx(move || theme.with(|t| t.colors.text_muted)),
                            )
                            .child(show_else(
                                move || state.reveal_history.get() == Some(idx),
                                move |_| {
                                    text(pw_show.clone())
                                        .font_family(mono_font())
                                        .font_size(12.5)
                                        .text_wrap(false)
                                        .ellipsis(true)
                                },
                                move |_| {
                                    text(masked_secret())
                                        .font_family(mono_font())
                                        .font_size(12.5)
                                        .color_rx(move || theme.with(|t| t.colors.text_muted))
                                },
                            )),
                    )
                    .child(
                        icon_button(icons::EYE, "Toggle history password")
                            .small()
                            .on_click(move || {
                                let cur = state.reveal_history.get_untracked();
                                state.reveal_history.set(if cur == Some(idx) {
                                    None
                                } else {
                                    Some(idx)
                                });
                                state.touch();
                            }),
                    )
                    .child(
                        icon_button(icons::COPY, "Copy history password")
                            .small()
                            .on_click_event(move |e| {
                                state.copy(e, CopiedField::History(idx), pw_copy.clone());
                            }),
                    )
                    .child(show(copied, move |_| badge("Copied").tone(Tone::Success))),
            );
        }
        card()
            .padding(0.0)
            .gap(0.0)
            .child(
                row()
                    .padding((12.0, 14.0, 6.0, 14.0))
                    .align(Align::Center)
                    .justify(Justify::SpaceBetween)
                    .child(section_label("PASSWORD HISTORY"))
                    .child(
                        text(format!("{} previous", item.history.len()))
                            .font_size(11.5)
                            .color_rx(move || theme.with(|t| t.colors.text_muted)),
                    ),
            )
            .child(divider())
            .child(list)
    });

    let meta = row()
        .gap(16.0)
        .padding_top(4.0)
        .child(
            text(format!("Updated {}", item.updated_on))
                .font_size(11.5)
                .color_rx(move || theme.with(|t| t.colors.text_muted)),
        )
        .child(
            text(format!("Created {}", item.created_on))
                .font_size(11.5)
                .color_rx(move || theme.with(|t| t.colors.text_muted)),
        );

    column()
        .grow(1.0)
        .min_height(0.0)
        .overflow(Overflow::Scroll)
        .child(
            column()
                .max_width(680.0)
                .width(pct(100.0))
                .padding(24.0)
                .gap(16.0)
                .child(header)
                .child(fields)
                .child(notes_card)
                .child(history_card)
                .child(meta),
        )
}

pub fn detail_pane(state: VaultState) -> Element {
    let theme = state.theme;
    column()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .bg_rx(move || theme.with(|t| t.colors.surface))
        .child(dynamic(move |cx| match state.selected_item.get() {
            Some(item) => item_detail(cx, state, item),
            None => empty_detail(state),
        }))
}
