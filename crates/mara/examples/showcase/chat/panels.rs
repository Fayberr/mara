use mara::prelude::*;

use super::{
    art::avatar,
    model::{Chat, DMS, PEOPLE_DATA},
};
use crate::style::*;

pub(super) fn search_panel(chat: Chat) -> Element {
    let list = chat.messages;
    let query = chat.query;
    let scroll = chat.scroll;
    column()
        .width(238.0)
        .shrink(0.0)
        .gap(10.0)
        .padding(10.0)
        .bg_rx(tone(|p| p.surface))
        .border_left_rx({
            let c = tone(|p| p.border);
            move || (1.0, c())
        })
        .child(kicker("SEARCH THIS ROOM"))
        .child(dynamic(move |_| {
            let term = query.get().trim().to_lowercase();
            if term.is_empty() {
                return muted("Try “ridge” or “inlet”.").padding(4.0);
            }
            let matches: Vec<_> = list.with(|items| {
                items
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, m)| m.body.to_lowercase().contains(&term))
                    .take(20)
                    .map(|(index, m)| (index, m.body.clone()))
                    .collect()
            });
            if matches.is_empty() {
                return muted("No messages match.").padding(4.0);
            }
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .gap(6.0)
                .children(matches.into_iter().map(|(index, body)| {
                    button(body)
                        .ghost()
                        .height(48.0)
                        .width(pct(100.0))
                        .ellipsis(true)
                        .on_click(move || scroll.scroll_to_index_aligned(index, RowAlign::Center))
                }))
        }))
}

pub(super) fn member_list(cx: Scope, chat: Chat, toasts: Toasts) -> Element {
    let active = cx.signal(0_usize);
    let opened = cx.signal(false);
    let anchor = cx.node_ref();
    let go = chat.clone();
    let (server, room) = (chat.server, chat.room);
    column()
        .width(176.0)
        .shrink(0.0)
        .padding((16.0, 10.0))
        .gap(8.0)
        .min_height(0.0)
        .overflow_y(Overflow::Scroll)
        .bg_rx(tone(|p| p.surface))
        .border_left_rx({
            let c = tone(|p| p.border);
            move || (1.0, c())
        })
        .node_ref(anchor)
        .child(dynamic(move |_| {
            let group = column().gap(8.0);
            if server.get() == 0 {
                // A direct conversation holds the other person and the user, nobody else.
                return group
                    .child(kicker("MEMBERS · 2").padding_x(5.0))
                    .child(member_row(DMS[room.get()], active, opened))
                    .child(member_row(5, active, opened));
            }
            group
                .child(kicker("ONLINE · 4").padding_x(5.0))
                .children((0..4).map(|i| member_row(i, active, opened)))
                .child(kicker("AWAY · 1").padding((10.0, 5.0, 0.0, 5.0)))
                .child(member_row(4, active, opened))
                .child(kicker("YOUR ACCOUNT").padding((10.0, 5.0, 0.0, 5.0)))
                .child(member_row(5, active, opened))
        }))
        .child(mara::ui::overlay(
            opened,
            Overlay::popover()
                .anchor(anchor)
                .placement(Placement::LeftStart),
            move |_| {
                let go = go.clone();
                dynamic(move |_| {
                    let person = active.get();
                    profile_card(person, DMS.contains(&person).then(|| go.clone()), toasts)
                })
            },
        ))
}

fn member_row(i: usize, active: Signal<usize>, opened: Signal<bool>) -> Element {
    let data = PEOPLE_DATA[i];
    let tint = tone(|p| p.hover);
    row()
        .height(44.0)
        .shrink(0.0)
        .padding_x(5.0)
        .gap(8.0)
        .align(Align::Center)
        .radius_rx(settings().radius)
        .hover(move |s| s.bg(untrack(tint)))
        .active(|s| s.bg(Color::rgba8(120, 166, 152, 55)))
        .cursor(CursorIcon::Pointer)
        .role(Role::Button)
        .focusable(true)
        .aria_label(data.name)
        .on_click(move || {
            active.set(i);
            opened.set(true);
        })
        .child(avatar(i, 29.0, i != 4))
        .child(
            column()
                .min_width(0.0)
                .gap(2.0)
                .child(text(data.name).font_weight(610).ellipsis(true))
                .child(muted(data.role).font_size(11.0).ellipsis(true)),
        )
}

pub(super) fn profile_card(i: usize, direct: Option<Chat>, toasts: Toasts) -> Element {
    let data = PEOPLE_DATA[i];
    surface(column())
        .width(230.0)
        .gap(10.0)
        .padding(14.0)
        .child(
            row()
                .gap(10.0)
                .align(Align::Center)
                .child(avatar(i, 44.0, i != 4))
                .child(
                    column()
                        .gap(3.0)
                        .child(text(data.name).font_size(16.0).font_weight(680))
                        .child(muted(data.role)),
                ),
        )
        .child(
            button(if i == 5 { "Set a status" } else { "Message" })
                .secondary()
                .on_click(move || {
                    if let Some(chat) = &direct {
                        if let Some(slot) = DMS.iter().position(|&id| id == i) {
                            chat.select(0, slot);
                        }
                    } else {
                        toasts.show(toast(if i == 5 {
                            "Status visible as Available"
                        } else {
                            "This member is away"
                        }));
                    }
                }),
        )
}
