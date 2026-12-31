use mara::prelude::*;

use super::model::{Chat, PEOPLE_DATA, room_title};
use crate::style::*;

pub(super) fn composer(cx: Scope, chat: Chat, toasts: Toasts, live: bool) -> Element {
    let picker = cx.signal(false);
    let anchor = cx.node_ref();
    let handle = cx.text_handle();
    let reply = chat.reply;
    let submit = move |chat: &Chat, body: &str| {
        if body.trim().is_empty() {
            return;
        }
        chat.send(body);
        if live {
            chat.receive_later(cx);
        }
    };
    let enter = chat.clone();
    let send = chat.clone();
    let room = chat.clone();
    column()
        .padding((8.0, 16.0, 16.0, 16.0))
        .gap(2.0)
        .shrink(0.0)
        .child(show(
            move || reply.with(Option::is_some),
            move |_| {
                row()
                    .height(32.0)
                    .padding_x(8.0)
                    .align(Align::Center)
                    .child(
                        text_rx(move || format!("Replying to {}", reply.get().unwrap_or_default()))
                            .grow(1.0)
                            .ellipsis(true),
                    )
                    .child(action("Cancel reply", CLOSE, move || reply.set(None)))
            },
        ))
        .child(
            surface(row())
                .padding(4.0)
                .gap(5.0)
                .align(Align::Center)
                .child(action("Attach a sketch", PLUS, move || {
                    toasts.show(
                        toast("Attach a sketch").description(
                            "Use the image grid above to browse the sample attachments.",
                        ),
                    );
                }))
                .child(dynamic(move |_| {
                    let (s, r) = room.thread();
                    let send = enter.clone();
                    rich_text_area(room.draft)
                        .handle(handle)
                        .placeholder(format!("Message {}", room_title(s, r)))
                        .rows(1, 4)
                        .width(0.0)
                        .grow(1.0)
                        .min_width(0.0)
                        .border(0.0, Color::TRANSPARENT)
                        .bg(Color::TRANSPARENT)
                        .submit_on_enter(true)
                        .test_id("chat-draft")
                        .on_submit(move |body| submit(&send, body))
                        .completion('@', |query| {
                            PEOPLE_DATA
                                .iter()
                                .enumerate()
                                .filter(|(_, p)| {
                                    p.name.to_lowercase().starts_with(&query.to_lowercase())
                                })
                                .map(|(i, p)| {
                                    Suggestion::new(p.name).object(TextObject::new(
                                        1,
                                        i as u64,
                                        format!("@{}", p.name),
                                    ))
                                })
                                .collect::<Vec<_>>()
                        })
                        .completion_at_start('/', |query| {
                            ["note", "status"]
                                .into_iter()
                                .filter(|command| command.starts_with(query))
                                .map(|command| {
                                    Suggestion::new(command).text(format!("/{command} "))
                                })
                                .collect::<Vec<_>>()
                        })
                }))
                .child(
                    action("Choose emoji", SMILE, move || picker.update(|v| *v = !*v))
                        .node_ref(anchor),
                )
                .child(
                    action("Send message", SEND, move || {
                        submit(&send, &send.draft.with_untracked(Document::plain_text));
                    })
                    .test_id("chat-send"),
                ),
        )
        .child(mara::ui::overlay(
            picker,
            Overlay::popover()
                .anchor(anchor)
                .placement(Placement::TopEnd),
            move |_| {
                surface(row()).padding(8.0).gap(4.0).children(
                    [
                        ("👍", "Thumbs up"),
                        ("❤", "Heart"),
                        ("😀", "Grinning face"),
                        ("🌈", "Rainbow"),
                        ("👩", "Woman"),
                        ("👨", "Man"),
                    ]
                    .into_iter()
                    .map(|(emoji, name)| emoji_button(emoji, name, picker, handle)),
                )
            },
        ))
}

fn emoji_button(
    emoji: &'static str,
    name: &'static str,
    picker: Signal<bool>,
    handle: TextHandle,
) -> Element {
    let hover = tone(|p| p.hover);
    row()
        .size(34.0)
        .center()
        .radius_rx(settings().radius)
        .role(Role::Button)
        .aria_label(name)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .hover(move |s| s.bg(untrack(hover)))
        .active(|s| s.opacity(0.7))
        .tooltip(mara::widgets::tooltip(name))
        .on_click(move || {
            picker.set(false);
            handle.insert(emoji);
        })
        .child(text(emoji).font_family("Noto Color Emoji").font_size(18.0))
}
