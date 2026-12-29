//! Calm, trustworthy lock screen with master password validation and unlock motion.

use crate::icons;
use crate::state::VaultState;
use crate::widgets::icon;
use mara::prelude::*;

pub fn lock_view(state: VaultState) -> Element {
    let theme = state.theme;

    let top_bar = row()
        .padding((16.0, 20.0))
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .child(
            row()
                .gap(8.0)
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
                    text("Keywell")
                        .font_size(14.5)
                        .font_weight(weight::SEMIBOLD),
                ),
        )
        .child(show_else(
            move || theme.with(|t| t.dark),
            move |_| {
                icon_button(icons::SUN, "Switch to light theme")
                    .small()
                    .test_id("lock-theme-toggle")
                    .on_click(move || state.toggle_theme())
            },
            move |_| {
                icon_button(icons::MOON, "Switch to dark theme")
                    .small()
                    .test_id("lock-theme-toggle")
                    .on_click(move || state.toggle_theme())
            },
        ));

    let brand_emblem = row()
        .size(56.0)
        .center()
        .radius(16.0)
        .bg_rx(move || theme.with(|t| t.colors.accent_subtle))
        .color_rx(move || theme.with(|t| t.colors.accent_text))
        .border_width(1.0)
        .border_color_rx(move || theme.with(|t| t.colors.border))
        .child(icon(icons::SHIELD_LOCK, 28.0));

    let password_field = text_input(state.master_input)
        .password()
        .placeholder("Master password")
        .test_id("master-password")
        .focus_handle(state.master_focus)
        .invalid(move || state.unlock_error.get().is_some())
        .on_change(move |_| {
            if state.unlock_error.get_untracked().is_some() {
                state.unlock_error.set(None);
            }
        })
        .on_submit(move |_| state.unlock())
        .prefix(icon(icons::KEY, 14.0))
        .height(38.0);

    let unlock_card = card()
        .width(380.0)
        .padding(28.0)
        .gap(16.0)
        .radius_rx(move || theme.with(|t| t.radius.xl))
        .border_color_rx(move || theme.with(|t| t.colors.border))
        .shadow_rx(move || theme.with(|t| Shadow::new(0.0, 12.0, 32.0, t.colors.shadow)))
        .child(
            column()
                .align(Align::Center)
                .gap(10.0)
                .child(brand_emblem)
                .child(
                    text("Unlock your vault")
                        .font_size(20.0)
                        .font_weight(weight::SEMIBOLD),
                )
                .child(
                    text("Local encrypted demo with 2,000 entries.")
                        .font_size(13.0)
                        .text_align(TextAlign::Center)
                        .wrap_balance()
                        .color_rx(move || theme.with(|t| t.colors.text_secondary)),
                ),
        )
        .child(
            column()
                .gap(6.0)
                .child(label("Master password"))
                .child(password_field)
                .child(show(
                    move || state.unlock_error.get().is_some(),
                    move |_| {
                        row()
                            .gap(6.0)
                            .align(Align::Center)
                            .color_rx(move || theme.with(|t| t.colors.danger_text))
                            .child(icon(icons::WARNING, 13.0))
                            .child(
                                text_rx(move || state.unlock_error.get().unwrap_or("").to_string())
                                    .font_size(12.0)
                                    .test_id("unlock-error"),
                            )
                    },
                )),
        )
        .child(
            button("Unlock")
                .primary()
                .large()
                .icon(icons::LOCK)
                .test_id("unlock-button")
                .on_click(move || state.unlock()),
        )
        .child(
            text("Enter any password to unlock, or submit empty for the error state.")
                .font_size(11.5)
                .text_align(TextAlign::Center)
                .wrap_balance()
                .color_rx(move || theme.with(|t| t.colors.text_muted)),
        );

    column()
        .grow(1.0)
        .bg_rx(move || theme.with(|t| t.colors.canvas))
        .child(top_bar)
        .child(column().grow(1.0).center().padding(24.0).child(unlock_card))
        .child(
            row().padding((12.0, 20.0)).justify(Justify::Center).child(
                text("Keywell stores demo data in memory only. Nothing leaves this device.")
                    .font_size(11.5)
                    .text_align(TextAlign::Center)
                    .wrap_balance()
                    .color_rx(move || theme.with(|t| t.colors.text_muted)),
            ),
        )
}
