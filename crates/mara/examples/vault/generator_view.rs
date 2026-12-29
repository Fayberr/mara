//! Password generator pane with live colored preview, length slider, and class switches.

use crate::icons;
use crate::state::{CopiedField, DetailMode, VaultState};
use crate::widgets::{highlighted_password_rx, is_copied, section_label, strength_meter};
use mara::prelude::*;

pub fn generator_view(state: VaultState) -> Element {
    let theme = state.theme;
    let copied = move || is_copied(state, CopiedField::Generated);

    let active_classes = move || {
        u8::from(state.gen_upper.get_untracked())
            + u8::from(state.gen_lower.get_untracked())
            + u8::from(state.gen_digits.get_untracked())
            + u8::from(state.gen_symbols.get_untracked())
    };
    let ensure_one = move |sig: Signal<bool>| {
        if !sig.get_untracked() && active_classes() == 0 {
            sig.set(true);
        }
        state.touch();
    };

    let preview_card = card()
        .gap(12.0)
        .child(
            row()
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(section_label("GENERATED PASSWORD"))
                .child(show(copied, move |_| badge("Copied").tone(Tone::Success))),
        )
        .child(
            row()
                .padding((16.0, 18.0))
                .radius(9.0)
                .bg_rx(move || theme.with(|t| t.colors.sunken))
                .border_width(1.0)
                .border_color_rx(move || theme.with(|t| t.colors.border))
                .child(highlighted_password_rx(
                    move || state.generated_password.get(),
                    19.0,
                    theme,
                )),
        )
        .child(dynamic(move |_| {
            strength_meter(&state.generated_password.get())
        }))
        .child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .child(
                    button("Copy password")
                        .primary()
                        .icon(icons::COPY)
                        .test_id("gen-copy")
                        .on_click_event(move |e| {
                            state.copy(
                                e,
                                CopiedField::Generated,
                                state.generated_password.get_untracked(),
                            );
                        }),
                )
                .child(
                    button("Regenerate")
                        .icon(icons::REFRESH)
                        .test_id("gen-refresh")
                        .on_click(move || state.regenerate()),
                )
                .child(spacer())
                .child(button("Use in new item").ghost().on_click(move || {
                    state.mode.set(DetailMode::Create);
                    state.touch();
                })),
        );

    let options_card = card()
        .gap(14.0)
        .child(section_label("OPTIONS"))
        .child(
            column()
                .gap(8.0)
                .child(
                    row()
                        .align(Align::Center)
                        .justify(Justify::SpaceBetween)
                        .child(label("Length"))
                        .child(
                            text_rx(move || {
                                format!("{} characters", state.gen_length.get().round() as usize)
                            })
                            .font_size(12.5)
                            .font_weight(weight::SEMIBOLD)
                            .test_id("gen-length-label"),
                        ),
                )
                .child(
                    slider(state.gen_length)
                        .range(8.0, 64.0)
                        .step(1.0)
                        .test_id("gen-length-slider")
                        .on_change(move |_| state.touch()),
                ),
        )
        .child(divider())
        .child(
            column()
                .gap(10.0)
                .child(
                    switch(state.gen_upper)
                        .label("Uppercase letters (A-Z)")
                        .test_id("gen-upper")
                        .on_change(move |_| ensure_one(state.gen_upper)),
                )
                .child(
                    switch(state.gen_lower)
                        .label("Lowercase letters (a-z)")
                        .test_id("gen-lower")
                        .on_change(move |_| ensure_one(state.gen_lower)),
                )
                .child(
                    switch(state.gen_digits)
                        .label("Numbers (0-9)")
                        .test_id("gen-digits")
                        .on_change(move |_| ensure_one(state.gen_digits)),
                )
                .child(
                    switch(state.gen_symbols)
                        .label("Symbols (!@#$%^&*)")
                        .test_id("gen-symbols")
                        .on_change(move |_| ensure_one(state.gen_symbols)),
                )
                .child(divider())
                .child(
                    switch(state.gen_avoid_ambiguous)
                        .label("Avoid ambiguous characters (O, 0, l, 1, I)")
                        .test_id("gen-ambiguous")
                        .on_change(move |_| state.touch()),
                ),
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
                .child(
                    row()
                        .align(Align::Center)
                        .justify(Justify::SpaceBetween)
                        .child(
                            text("Password Generator")
                                .font_size(20.0)
                                .font_weight(weight::SEMIBOLD),
                        )
                        .child(button("Back to item").ghost().on_click(move || {
                            state.mode.set(DetailMode::View);
                            state.touch();
                        })),
                )
                .child(preview_card)
                .child(options_card)
                .child(
                    text("Digits are shown in blue and symbols in amber so characters are easy to read aloud.")
                        .font_size(12.0)
                        .color_rx(move || theme.with(|t| t.colors.text_muted)),
                ),
        )
}
