mod art;
mod composer;
mod model;
mod navigation;
mod panels;
mod rooms;
mod timeline;

use mara::prelude::*;

use self::art::avatar;
use self::composer::composer;
pub use self::model::Chat;
use self::model::{DMS, Mode, room_title};
use self::panels::{member_list, search_panel};
use self::rooms::{server_settings, voice};
use crate::style::*;

const PIN: &str = "M7 3H17L16 9L20 13L18 15H6L4 13L8 9Z M12 15V22";
const HANDSET: &str = "M5 4H9L11 9L8.5 10.5C10 13.500 11 14.500 13.5 15.500L15 13L20 15V19Q20 20 19 20C11 20 4 13 4 5Q4 4 5 4Z";
const ADD_PERSON: &str =
    "M3 20V19C3 14 15 14 15 19V20 M9 11A4 4 0 1 1 9 3A4 4 0 1 1 9 11 M19 7V13 M16 10H22";

pub fn view(cx: Scope, chat: Chat, toasts: Toasts, live: bool) -> Element {
    let modes = chat.clone();
    row()
        .full()
        .min_width(0.0)
        .min_height(0.0)
        .child(
            column()
                .shrink(0.0)
                .min_height(0.0)
                .child(
                    row()
                        .grow(1.0)
                        .min_height(0.0)
                        .child(navigation::rail(chat.clone(), toasts))
                        .child(navigation::channels(chat.clone(), toasts)),
                )
                .child(navigation::user_panel(cx, chat.clone(), toasts)),
        )
        .child(dynamic(move |cx| {
            let mode = modes.mode.get();
            let content = match mode {
                Mode::Messages => room(cx, modes.clone(), toasts, live),
                Mode::Voice => voice(cx, modes.clone()),
                Mode::Settings => server_settings(cx, modes.clone(), toasts),
            };
            column()
                .grow(1.0)
                .min_width(0.0)
                .min_height(0.0)
                .child(content)
        }))
}

fn room(cx: Scope, chat: Chat, toasts: Toasts, live: bool) -> Element {
    chat.restore_scroll();
    let for_title = chat.clone();
    let typing = chat.typing;
    cx.on_cleanup(move || {
        typing.set(false);
    });
    let members = chat.members;
    let search = chat.search;
    let query = chat.query;
    let call = chat.clone();
    let server = chat.server;
    let current = chat.room;
    let pin = cx.signal(false);
    column()
        .grow(1.0)
        .min_height(0.0)
        .min_width(0.0)
        .child(
            row()
                .height(48.0)
                .shrink(0.0)
                .padding_x(12.0)
                .align(Align::Center)
                .gap(5.0)
                .border_bottom_rx({
                    let c = tone(|p| p.border);
                    move || (1.0, c())
                })
                .child(dynamic(move |_| {
                    if server.get() == 0 {
                        avatar(DMS[current.get()], 26.0, false)
                    } else {
                        glyph(HASH, 22.0, tone(|p| p.text_secondary))
                    }
                }))
                .child(
                    // Width zero: a long title is cut off and never widens the page.
                    row()
                        .width(0.0)
                        .grow(1.0)
                        .min_width(0.0)
                        .gap(8.0)
                        .align(Align::Baseline)
                        .child(
                            text_rx(move || {
                                room_title(for_title.server.get(), for_title.room.get())
                            })
                            .min_width(0.0)
                            .shrink(1.0)
                            .font_size(15.0)
                            .font_weight(700)
                            .text_wrap(false)
                            .ellipsis(true),
                        )
                        .child(
                            text_rx(move || {
                                if server.get() == 0 {
                                    "Private conversation"
                                } else {
                                    "Dispatches from the field"
                                }
                            })
                            .shrink(1.0)
                            .min_width(0.0)
                            .font_size(11.0)
                            .text_wrap(false)
                            .ellipsis(true)
                            .color_rx(tone(|p| p.text_secondary)),
                        ),
                )
                .child(action("Join a voice call", HANDSET, move || {
                    call.mode.set(Mode::Voice)
                }))
                .child(action("Pinned messages", PIN, move || {
                    pin.update(|v| *v = !*v);
                    toasts.show(toast(if pin.get_untracked() {
                        "Pinned · Ridge loop route plan"
                    } else {
                        "Pinned messages hidden"
                    }));
                }))
                .child(action("Invite a person", ADD_PERSON, move || {
                    toasts.show(
                        toast("Conversation invite")
                            .description("Choose a contact from your Direct messages."),
                    );
                }))
                .child(
                    action("Show members", PEOPLE, move || {
                        search.set(false);
                        members.update(|b| *b = !*b);
                    })
                    .test_id("chat-members"),
                )
                .child(search_field(query, search)),
        )
        .child(
            row()
                .grow(1.0)
                .min_height(0.0)
                .min_width(0.0)
                .child(
                    column()
                        .grow(1.0)
                        .min_width(0.0)
                        .min_height(0.0)
                        .child(timeline::view(cx, chat.clone(), toasts))
                        .child(show(typing, |_| {
                            muted("Typing…").font_size(11.0).padding_x(16.0)
                        }))
                        .child(composer(cx, chat.clone(), toasts, live)),
                )
                .child(show_else(
                    search,
                    {
                        let chat = chat.clone();
                        move |_| search_panel(chat.clone())
                    },
                    move |_| {
                        let ch = chat.clone();
                        show(members, move |cx| member_list(cx, ch.clone(), toasts))
                    },
                )),
        )
}

/// The search field of the header: the glass on its right opens the result panel.
fn search_field(query: Signal<String>, search: Signal<bool>) -> Element {
    row()
        .width(176.0)
        .height(32.0)
        .shrink(1.0)
        .min_width(96.0)
        .margin_left(4.0)
        .align(Align::Center)
        .radius_rx(settings().radius)
        .bg_rx(tone(|p| p.sunken))
        .child(
            text_input(query)
                .placeholder("Search")
                .aria_label("Search messages")
                .test_id("chat-query")
                .grow(1.0)
                .min_width(0.0)
                .border(0.0, Color::TRANSPARENT)
                .bg(Color::TRANSPARENT)
                .on_change(move |_| {
                    search.set(true);
                }),
        )
        .child(
            action("Search this room", SEARCH, move || {
                search.update(|b| *b = !*b)
            })
            .size(28.0)
            .margin_right(2.0)
            .test_id("chat-search"),
        )
}
