use crate::model::{CHANNELS, Chat, Entry, Kind, PEOPLE};
use crate::style::{REACT, REPLY, action, colors, icon};
use mara::prelude::*;

pub fn face(author: usize, size: f32) -> Element {
    let person = &PEOPLE[author];
    row()
        .size(size)
        .shrink(0.0)
        .radius(size / 2.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .unselectable()
        .bg(Color::hex(person.tint))
        .child(
            text(person.initials)
                .font_size(size * 0.31)
                .font_weight(720)
                .color(Color::hex(0x25443a)),
        )
}

pub fn list(chat: &Chat, map: Image) -> Element {
    let build = chat.clone();
    virtual_list(
        chat.messages,
        66.0,
        |item| item.id,
        move |cx, item| message(cx, &build, item, &map),
    )
    .test_id("timeline")
    .scroll_handle(chat.scroll)
    .reset_on(chat.channel)
    .stick_to_end(true)
    .selectable()
    .grow(1.0)
    .basis(0.0)
    .min_height(0.0)
}

fn message(cx: Scope, chat: &Chat, item: Signal<Entry>, map: &Image) -> Element {
    let entry = item.get_untracked();
    let dark = chat.dark;
    if entry.kind == Kind::Day {
        let line = || {
            row()
                .height(1.0)
                .grow(1.0)
                .bg_rx(move || colors(dark.get()).line)
        };
        return row()
            .align(Align::Center)
            .gap(12.0)
            .padding((13.0, 24.0))
            .child(line())
            .child(
                text(entry.body)
                    .font_size(11.0)
                    .font_weight(650)
                    .color_rx(move || colors(dark.get()).muted),
            )
            .child(line());
    }

    let hover = cx.signal(false);
    let quote_chat = chat.clone();
    let react_chat = chat.clone();
    let open_log = chat.clone();
    let pill_chat = chat.clone();
    let id = entry.id;
    let name = &PEOPLE[entry.author];
    let group = entry.grouped;
    let mut copy = column().grow(1.0).min_width(0.0).gap(5.0);
    if !group {
        copy = copy.child(
            row()
                .align(Align::Baseline)
                .gap(9.0)
                .child(text(name.name).font_weight(700))
                .child(
                    text(entry.time)
                        .font_size(11.0)
                        .tabular_nums(true)
                        .color_rx(move || colors(dark.get()).muted),
                )
                .child(show(
                    move || entry.edited,
                    move |_| {
                        text("(edited)")
                            .font_size(11.0)
                            .color_rx(move || colors(dark.get()).muted)
                    },
                )),
        );
    }
    if let Some(quote) = entry.quote.clone() {
        copy = copy.child(
            row()
                .padding((4.0, 9.0))
                .border_left_rx(move || (2.0, colors(dark.get()).accent))
                .child(
                    text(quote)
                        .font_size(12.0)
                        .text_wrap(false)
                        .ellipsis(true)
                        .color_rx(move || colors(dark.get()).muted),
                ),
        );
    }
    copy = copy.child(if entry.kind == Kind::Rich {
        rich_text([
            span("The harbor route").bold(),
            span(" is clear this morning. "),
            inline(
                row()
                    .height(18.0)
                    .padding((0.0, 5.0))
                    .radius(4.0)
                    .bg_rx(move || colors(dark.get()).wash)
                    .align(Align::Center)
                    .child(
                        text("@Sam")
                            .font_size(11.0)
                            .font_weight(620)
                            .color_rx(move || colors(dark.get()).accent),
                    ),
            ),
            span(" check the "),
            span("survey log")
                .color_rx(move || colors(dark.get()).accent)
                .underline()
                .link(1),
            span(" before taking the ").italic(),
            inline(
                row()
                    .height(18.0)
                    .padding((0.0, 4.0))
                    .radius(4.0)
                    .bg_rx(move || colors(dark.get()).sidebar)
                    .border_width(1.0)
                    .border_color_rx(move || colors(dark.get()).line)
                    .align(Align::Center)
                    .child(
                        text("low route")
                            .font_family("JetBrains Mono")
                            .font_size(11.5)
                            .color_rx(move || colors(dark.get()).ink),
                    ),
            ),
            span("."),
        ])
        .line_height(LineHeight::Px(20.0))
        .on_link(move |_| open_log.select(1))
    } else {
        crate::composer::message_body(entry.body.clone(), dark)
    });

    if entry.kind == Kind::Map {
        copy = copy.child(
            column()
                .width(358.0)
                .max_width(pct(100.0))
                .radius(9.0)
                .overflow(Overflow::Hidden)
                .border_width(1.0)
                .border_color_rx(move || colors(dark.get()).line)
                .child(
                    image(map.clone())
                        .width(pct(100.0))
                        .height(86.0)
                        .fit(ImageFit::Cover),
                )
                .child(
                    row()
                        .padding((6.0, 10.0))
                        .justify(Justify::SpaceBetween)
                        .align(Align::Baseline)
                        .bg_rx(move || colors(dark.get()).sidebar)
                        .child(
                            text("West Cove · Route study")
                                .font_size(11.0)
                                .font_weight(650),
                        )
                        .child(
                            text("PNG")
                                .font_size(10.0)
                                .color_rx(move || colors(dark.get()).muted),
                        ),
                ),
        );
    }
    if entry.kind == Kind::Code {
        copy = copy.child(
            column()
                .max_width(372.0)
                .padding((8.0, 11.0))
                .radius(7.0)
                .gap(2.0)
                .border_width(1.0)
                .border_color_rx(move || colors(dark.get()).line)
                .bg_rx(move || colors(dark.get()).sidebar)
                .child(
                    text("station  = \"north\"\ninterval = \"15 min\"\nstations = 3")
                        .font_family("JetBrains Mono")
                        .font_size(11.0)
                        .line_height(LineHeight::Px(17.0))
                        .color_rx(move || colors(dark.get()).accent),
                ),
        );
    }

    copy = copy.child(show(
        move || item.with(|m| m.reactions > 0),
        move |_| {
            let pill_chat = pill_chat.clone();
            row()
                .test_id(format!("reaction-{id}"))
                .unselectable()
                .role(Role::Button)
                .aria_label_rx(move || {
                    if item.with(|m| m.reacted) {
                        "Remove reaction"
                    } else {
                        "Add reaction"
                    }
                })
                .align_self(Align::Start)
                .align(Align::Center)
                .gap(3.0)
                .height(24.0)
                .padding((0.0, 8.0))
                .radius(12.0)
                .border_width(1.0)
                .border_color_rx(move || colors(dark.get()).line)
                .color_rx(move || colors(dark.get()).accent)
                .bg_rx(move || {
                    if item.with(|m| m.reacted) {
                        colors(dark.get()).wash
                    } else {
                        colors(dark.get()).sidebar
                    }
                })
                .hover(move |s| s.bg_rx(move || colors(dark.get()).wash))
                .cursor(CursorIcon::Pointer)
                .on_click(move || pill_chat.react(id))
                .child(icon(REACT, move || colors(dark.get()).accent))
                .child(
                    text_rx(move || item.with(|m| m.reactions))
                        .font_size(11.0)
                        .font_weight(650)
                        .tabular_nums(true),
                )
        },
    ));

    // Outer gutter keeps hovered message highlights visually separated from neighbors.
    // Both header and continuation rows share padding_bottom = 3.0 so consecutive
    // same-author baselines step by exactly 28.0 logical px (exact at 1.0, 1.25, 1.5, 2.0).
    let pad_top = if group { 3.0 } else { 8.0 };
    row().min_width(0.0).padding((1.0, 10.0)).child(
        row()
            .test_id(format!("message-{id}"))
            .grow(1.0)
            .min_width(0.0)
            .radius(8.0)
            .padding((pad_top, 14.0, 3.0, 14.0))
            .gap(11.0)
            .hover(move |s| s.bg_rx(move || colors(dark.get()).hover))
            .on_pointer_enter(move |_| {
                hover.set(true);
            })
            .on_pointer_leave(move |_| {
                hover.set(false);
            })
            .child(if group {
                row().width(34.0).height(0.0).shrink(0.0)
            } else {
                face(entry.author, 34.0)
            })
            .child(copy)
            .child(show(hover, move |_| {
                let quote_chat = quote_chat.clone();
                let react_chat = react_chat.clone();
                row()
                    .unselectable()
                    .absolute()
                    .top(-14.0)
                    .right(10.0)
                    .z_index(1)
                    .radius(8.0)
                    .border_width(1.0)
                    .border_color_rx(move || colors(dark.get()).line)
                    .bg_rx(move || colors(dark.get()).card)
                    .shadow(Shadow::new(0.0, 2.0, 6.0, Color::rgba8(0, 0, 0, 26)))
                    .child(action(dark, "Reply to message", REPLY, move || {
                        quote_chat
                            .reply
                            .set(Some(item.with_untracked(|m| m.body.clone())));
                    }))
                    .child(action(dark, "Toggle reaction", REACT, move || {
                        react_chat.react(id)
                    }))
            })),
    )
}

pub fn channel_name(chat: &Chat) -> Element {
    let channel = chat.channel;
    text_rx(move || CHANNELS[channel.get()])
        .font_size(19.0)
        .font_weight(720)
}
