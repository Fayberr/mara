use crate::art::coastal_map;
use crate::messages::{channel_name, face, list};
use crate::model::{CHANNELS, Chat, PEOPLE};
// Named on its own: the prelude exports an `icon` too, and a named import wins over a glob.
use crate::style::icon;
use crate::style::*;
use mara::prelude::*;

pub fn chat_view(cx: Scope, chat: Chat) -> Element {
    let dark = chat.dark;
    let theme = provide_theme(tokens(dark.get_untracked()));
    effect(move || {
        theme.set(tokens(dark.get()));
    });
    let nav = chat.clone();
    let side = chat.clone();
    let show_channels = chat.channels_open;
    let show_members = chat.members_open;
    row()
        .width(pct(100.0))
        .height(pct(100.0))
        .align(Align::Stretch)
        .font_family("Inter Variable, Noto Color Emoji, sans-serif")
        .font_size(13.0)
        .color_rx(move || colors(dark.get()).ink)
        .bg_rx(move || colors(dark.get()).paper)
        .selection_color_rx(move || colors(dark.get()).selection)
        .selection_text_rx(move || colors(dark.get()).selection_text)
        .child(rail(&chat))
        .child(show(show_channels, move |_| channels(&nav)))
        .child(main_panel(cx, &chat))
        .child(show(show_members, move |_| members(&side)))
}

fn rail(chat: &Chat) -> Element {
    let channel = chat.channel;
    let space = |idx, label: &'static str, glyph| {
        let chat = chat.clone();
        let base = idx * 3;
        row()
            .size(42.0)
            .radius(11.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .bg_rx(move || {
                if channel.get() / 3 == idx {
                    Color::hex(0x39725f)
                } else {
                    Color::hex(0x203e36)
                }
            })
            .hover(|s| s.bg(Color::hex(0x3c5a50)))
            .focus_visible(|s| s.bg(Color::hex(0x3c5a50)))
            .test_id(label)
            .role(Role::Button)
            .aria_label(label)
            .cursor(CursorIcon::Pointer)
            .on_click(move || {
                chat.channels_open.set(true);
                chat.select(base);
            })
            .child(icon(glyph, || Color::hex(0xe0f3e8)))
    };
    column()
        .width(64.0)
        .shrink(0.0)
        .bg(Color::hex(0x18342c))
        .align(Align::Center)
        .padding((18.0, 0.0))
        .gap(12.0)
        .child(
            row()
                .size(36.0)
                .radius(18.0)
                .bg(Color::hex(0xa6c9a8))
                .align(Align::Center)
                .justify(Justify::Center)
                .child(icon(COMPASS, || Color::hex(0x1d483a))),
        )
        .child(
            row()
                .width(24.0)
                .height(1.0)
                .bg(Color::hex(0x476259))
                .margin((4.0, 0.0)),
        )
        .child(space(0, "Coast Survey", HORIZON))
        .child(space(1, "The Common Room", BOOK))
        .child(column().grow(1.0))
        .child(face(5, 33.0))
}

fn channel_row(chat: &Chat, idx: usize) -> Element {
    let select = chat.clone();
    let dark = chat.dark;
    let active = chat.channel;
    let unread = chat.unread;
    row()
        .test_id(CHANNELS[idx])
        .aria_label(CHANNELS[idx])
        .role(Role::Button)
        .height(36.0)
        .padding((0.0, 8.0))
        .gap(7.0)
        .radius(7.0)
        .align(Align::Center)
        .bg_rx(move || {
            if active.get() == idx {
                colors(dark.get()).wash
            } else {
                Color::TRANSPARENT
            }
        })
        .hover(move |s| s.bg_rx(move || colors(dark.get()).hover))
        .focus_visible(move |s| s.bg_rx(move || colors(dark.get()).wash))
        .cursor(CursorIcon::Pointer)
        .on_click(move || select.select(idx))
        .child(icon(HASH, move || colors(dark.get()).accent))
        .child(
            text(CHANNELS[idx])
                .grow(1.0)
                .font_size(12.0)
                .text_wrap(false)
                .font_weight_rx(move || {
                    if active.get() == idx || unread.get()[idx] > 0 {
                        680
                    } else {
                        500
                    }
                }),
        )
        .child(show(
            move || unread.get()[idx] > 0,
            move |_| {
                row()
                    .size(19.0)
                    .radius(9.5)
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .bg_rx(move || colors(dark.get()).accent)
                    .color_rx(move || {
                        if dark.get() {
                            Color::hex(0x19322a)
                        } else {
                            Color::WHITE
                        }
                    })
                    .child(
                        text_rx(move || unread.get()[idx])
                            .font_weight(700)
                            .font_size(10.0)
                            .tabular_nums(true),
                    )
            },
        ))
}

fn channels(chat: &Chat) -> Element {
    let dark = chat.dark;
    let width = chat.width;
    let active = chat.channel;
    column()
        .width_rx(move || if width.get() >= 1050.0 { 214.0 } else { 180.0 })
        .shrink(0.0)
        .padding((17.0, 12.0))
        .gap(14.0)
        .border_right_rx(move || (1.0, colors(dark.get()).line))
        .bg_rx(move || colors(dark.get()).sidebar)
        .child(
            column()
                .padding((0.0, 6.0))
                .gap(2.0)
                .child(
                    text("Fieldnote")
                        .font_size(23.0)
                        .font_weight(760)
                        .letter_spacing(-0.7),
                )
                .child(
                    text_rx(move || {
                        if active.get() < 3 {
                            "Coast Survey"
                        } else {
                            "The Common Room"
                        }
                    })
                    .font_size(12.0)
                    .color_rx(move || colors(dark.get()).muted),
                ),
        )
        .child(show_else(
            move || active.get() < 3,
            {
                let chat = chat.clone();
                move |_| {
                    column()
                        .gap(4.0)
                        .child(label_small("FIELDWORK", dark).margin((8.0, 6.0, 2.0, 6.0)))
                        .child(channel_row(&chat, 0))
                        .child(channel_row(&chat, 1))
                        .child(label_small("PLANNING", dark).margin((14.0, 6.0, 2.0, 6.0)))
                        .child(channel_row(&chat, 2))
                }
            },
            {
                let chat = chat.clone();
                move |_| {
                    column()
                        .gap(4.0)
                        .child(label_small("OFF DUTY", dark).margin((8.0, 6.0, 2.0, 6.0)))
                        .child(channel_row(&chat, 3))
                        .child(channel_row(&chat, 4))
                        .child(label_small("PLANS", dark).margin((14.0, 6.0, 2.0, 6.0)))
                        .child(channel_row(&chat, 5))
                }
            },
        ))
        .child(column().grow(1.0))
        .child(
            row()
                .padding((11.0, 5.0))
                .gap(8.0)
                .align(Align::Center)
                .border_top_rx(move || (1.0, colors(dark.get()).line))
                .child(
                    row()
                        .size(7.0)
                        .radius(3.5)
                        .bg_rx(move || colors(dark.get()).accent),
                )
                .child(
                    text("Local workspace")
                        .font_size(11.0)
                        .color_rx(move || colors(dark.get()).muted),
                ),
        )
}

fn members(chat: &Chat) -> Element {
    let dark = chat.dark;
    column()
        .width(212.0)
        .shrink(0.0)
        .padding((21.0, 15.0))
        .gap(12.0)
        .border_left_rx(move || (1.0, colors(dark.get()).line))
        .bg_rx(move || colors(dark.get()).sidebar)
        .child(
            row()
                .align(Align::Baseline)
                .justify(Justify::SpaceBetween)
                .child(text("People").font_size(16.0).font_weight(700))
                .child(
                    text("6")
                        .font_size(11.0)
                        .tabular_nums(true)
                        .color_rx(move || colors(dark.get()).muted),
                ),
        )
        .child(label_small("AVAILABLE", dark).margin((6.0, 0.0, 0.0, 0.0)))
        .children([0, 1, 2, 5].into_iter().map(|author| member(author, dark)))
        .child(label_small("AWAY & OFFLINE", dark).margin((14.0, 0.0, 0.0, 0.0)))
        .children([3, 4].into_iter().map(|author| member(author, dark)))
}

fn member(author: usize, dark: Signal<bool>) -> Element {
    let p = &PEOPLE[author];
    row()
        .gap(9.0)
        .align(Align::Center)
        .child(
            row()
                .size(32.0)
                .shrink(0.0)
                .child(face(author, 32.0))
                .child(
                    row()
                        .absolute()
                        .bottom(-1.0)
                        .right(-1.0)
                        .size(10.0)
                        .radius(5.0)
                        .border_width(2.0)
                        .border_color_rx(move || colors(dark.get()).sidebar)
                        .bg(Color::hex(match p.presence {
                            "Offline" => 0x7f918a,
                            "Away" => 0xc98d36,
                            _ => 0x589e78,
                        })),
                ),
        )
        .child(
            column()
                .gap(1.0)
                .child(text(p.name).font_weight(640).font_size(12.0))
                .child(
                    text(p.presence)
                        .font_size(11.0)
                        .color_rx(move || colors(dark.get()).muted),
                ),
        )
}

fn main_panel(cx: Scope, chat: &Chat) -> Element {
    let dark = chat.dark;
    let active = chat.channel;
    let nav = chat.channels_open;
    let members = chat.members_open;
    let pending = chat.pending;
    let scroll = chat.scroll;
    let jump = chat.clone();
    // Reviewing the end manually is equivalent to taking the jump button.
    cx.effect(move || {
        if pending.get() > 0 && scroll.info().at_end() {
            pending.set(0);
        }
    });
    let descriptions = [
        "Observations from the coast, shared by the survey crew",
        "Sampling records and notes for the next field visit",
        "Access, tides and weather along the route",
        "Coffee, soup and whatever's on the table",
        "Good reads for slow evenings",
        "Plans for the days between surveys",
    ];
    column()
        .grow(1.0)
        .basis(0.0)
        .min_width(0.0)
        .min_height(0.0)
        .child(
            row()
                .height(68.0)
                .shrink(0.0)
                .align(Align::Center)
                .gap(9.0)
                .padding((0.0, 17.0))
                .border_bottom_rx(move || (1.0, colors(dark.get()).line))
                .child(action(dark, "Toggle channels", PANEL, move || {
                    nav.update(|on| *on = !*on);
                }))
                .child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .gap(2.0)
                        .child(channel_name(chat))
                        .child(
                            text_rx(move || descriptions[active.get()])
                                .font_size(11.0)
                                .text_wrap(false)
                                .ellipsis(true)
                                .color_rx(move || colors(dark.get()).muted),
                        ),
                )
                .child(action(dark, "Toggle people", PEOPLE_ICON, move || {
                    members.update(|on| *on = !*on);
                }))
                .child(theme_button(dark)),
        )
        .child(
            column()
                .grow(1.0)
                .basis(0.0)
                .min_height(0.0)
                .child(list(chat, coastal_map()))
                .child(show(
                    move || pending.get() > 0,
                    move |_| {
                        let jump = jump.clone();
                        row()
                            .test_id("jump")
                            .aria_label("Jump to new messages")
                            .role(Role::Button)
                            .absolute()
                            .bottom(10.0)
                            .right(22.0)
                            .z_index(2)
                            .padding((5.0, 11.0))
                            .gap(6.0)
                            .align(Align::Center)
                            .radius(16.0)
                            .cursor(CursorIcon::Pointer)
                            .bg_rx(move || colors(dark.get()).wash)
                            .color_rx(move || colors(dark.get()).accent)
                            .border_width(1.0)
                            .border_color_rx(move || colors(dark.get()).accent)
                            .on_click(move || jump.jump())
                            .child(icon(DOWN, move || colors(dark.get()).accent))
                            .child(
                                text_rx(move || {
                                    format!(
                                        "{} new {}",
                                        pending.get(),
                                        if pending.get() == 1 {
                                            "message"
                                        } else {
                                            "messages"
                                        }
                                    )
                                })
                                .font_weight(650),
                            )
                    },
                )),
        )
        .child(crate::composer::composer(chat))
}
