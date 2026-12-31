use mara::prelude::*;

use super::art::avatar;
use super::model::{Chat, DMS, Mode, PEOPLE_DATA, SERVERS, STATUSES, room_names};
use super::panels::profile_card;
use crate::style::*;

const FOLDER: &str = "M3 6H10L12 8H21V19H3Z M3 10H21";
const MIC: &str = "M9 5Q12 1 15 5V11Q12 16 9 11Z M5 10Q5 17 12 17T19 10 M12 17V21 M8 21H16";
const HEADPHONES: &str = "M4 13V11A8 8 0 0 1 20 11V13 M4 12H8V20H4Z M16 12H20V20H16Z";
const INBOX: &str = "M3 5H21V19H3Z M3 14H8L10 16H14L16 14H21";
const MARKS: [&str; 12] = [
    "M2 19L10 6L15 14L18 10L23 19Z M7 11L10 13L12 10",
    "M3 13H7L10 5L14 19L17 11H21",
    "M3 9Q7 5 12 9T21 9 M3 15Q7 11 12 15T21 15",
    "M12 2L22 11L12 22L2 11Z M2 11H22 M12 2V22",
    "M3 16Q10 19 12 6Q14 19 21 16 M12 5V21 M6 21H18",
    "M17 3Q9 9 17 20Q5 20 5 12Q5 4 17 3Z",
    "M2 17H22 M4 13H20 M8 9H16 M12 3V21",
    "M3 4H21V20H3Z M6 8H18 M6 12H14 M6 16H17",
    "M12 2V21 M5 8Q5 16 12 17Q19 16 19 8 M5 8Q11 7 12 14Q13 7 19 8",
    "M3 19L8 9L12 19L16 6L21 19Z",
    "M3 6L12 13L21 6 M3 12L12 19L21 12",
    "M3 12A9 9 0 1 1 21 12A9 9 0 1 1 3 12 M8 9H16 M8 15H16",
];
/// Workspaces with messages that name the user: tile and count.
const MENTIONS: [(usize, u8); 2] = [(2, 3), (5, 1)];
const TILE_COLORS: [u32; 12] = [
    0x4c5ac2, 0x7d4771, 0x286b78, 0x8c4a29, 0x2d795c, 0x49446e, 0x446cab, 0x7c6141, 0x48664a,
    0x91465b, 0x306784, 0x8d5620,
];

pub(super) fn rail(chat: Chat, toasts: Toasts) -> Element {
    let open = chat.folder;
    let nested = chat.clone();
    column()
        .width(68.0)
        .shrink(0.0)
        .min_height(0.0)
        .align(Align::Center)
        .padding((8.0, 0.0))
        .gap(8.0)
        .bg_rx(tone(|p| p.sunken))
        .child(server_tile(chat.clone(), 0))
        .child(row().width(32.0).height(1.0).bg_rx(tone(|p| p.border)))
        .child(
            column()
                .grow(1.0)
                .width(pct(100.0))
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .align(Align::Center)
                .gap(7.0)
                .children((1..=5).map(|id| server_tile(chat.clone(), id)))
                .child(folder_tile(open))
                .child(show(open, move |_| {
                    column()
                        .gap(7.0)
                        .children((6..=8).map(|id| server_tile(nested.clone(), id)))
                }))
                .children((9..SERVERS.len()).map(|id| server_tile(chat.clone(), id))),
        )
        .child(add_tile(toasts))
}

/// A round tile of the rail that turns into a rounded square under the pointer.
fn rail_tile(name: &'static str) -> Element {
    row()
        .size(48.0)
        .shrink(0.0)
        .center()
        .aria_label(name)
        .role(Role::Button)
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .radius(24.0)
        .transition(Transition::new(
            [Prop::Radius, Prop::Opacity],
            ms(135),
            Ease::OUT,
        ))
        .hover(|s| s.radius(14.0))
        .active(|s| s.opacity(0.76))
        .tooltip(mara::widgets::tooltip(name))
}

fn folder_tile(open: Signal<bool>) -> Element {
    rail_tile("Fieldwork folder")
        .bg_rx(tone(|p| p.raised))
        .test_id("chat-folder")
        .on_click(move || open.update(|v| *v = !*v))
        .child(show_else(
            open,
            |_| glyph(FOLDER, 22.0, tone(|p| p.accent_text)),
            |_| {
                column()
                    .gap(4.0)
                    .pointer_events(false)
                    .children([[6, 7], [8, 9]].map(|pair| {
                        row().gap(4.0).children(pair.map(|id| {
                            row()
                                .size(13.0)
                                .rounded_full()
                                .bg(Color::hex(TILE_COLORS[id - 1]))
                        }))
                    }))
            },
        ))
}

fn add_tile(toasts: Toasts) -> Element {
    rail_tile("Join a workspace")
        .bg_rx(tone(|p| p.raised))
        .on_click(move || {
            toasts.show(
                toast("Join a workspace").description("Workspace invitations appear in Requests."),
            );
        })
        .child(glyph(PLUS, 22.0, tone(|p| p.accent_text)))
}

fn server_tile(chat: Chat, id: usize) -> Element {
    let select = chat.server;
    let unread = chat.unread;
    let accent = tone(|p| p.accent);
    let on_accent = tone(|p| p.on_accent);
    let home = id == 0;
    let tile = if home { CHAT } else { MARKS[id - 1] };
    let color = if home {
        Color::TRANSPARENT
    } else {
        Color::hex(TILE_COLORS[id - 1])
    };
    let hover = tone(|p| p.hover);
    stack()
        .size(68.0)
        .height(48.0)
        .shrink(0.0)
        .center()
        .child(
            column()
                .absolute()
                .left(0.0)
                .width(3.0)
                .height(36.0)
                .center()
                .child(
                    row()
                        .width(3.0)
                        .height_rx(move || if select.get() == id { 36.0 } else { 8.0 })
                        .visible_rx(move || select.get() == id || unread.with(|v| v[id]))
                        .radius(2.0)
                        .bg_rx(tone(|p| p.text)),
                ),
        )
        .child(
            row()
                .size(48.0)
                .center()
                .aria_label(SERVERS[id])
                .role(Role::Button)
                .focusable(true)
                .test_id(format!("chat-server-{id}"))
                .cursor(CursorIcon::Pointer)
                .radius_rx(move || if select.get() == id { 14.0 } else { 24.0 })
                .bg_rx(move || {
                    if home {
                        if select.get() == id {
                            accent()
                        } else {
                            hover()
                        }
                    } else {
                        color
                    }
                })
                .transition(Transition::new(
                    [Prop::Radius, Prop::Opacity],
                    ms(135),
                    Ease::OUT,
                ))
                .hover(|s| s.radius(14.0))
                .active(|s| s.opacity(0.76))
                .on_click(move || chat.select(id, 0))
                .tooltip(mara::widgets::tooltip(SERVERS[id]))
                .child(glyph(tile, 24.0, move || {
                    if home && select.get() == id {
                        on_accent()
                    } else if home {
                        accent()
                    } else {
                        Color::WHITE
                    }
                })),
        )
        .children(MENTIONS.iter().find(|m| m.0 == id).map(|&(_, count)| {
            badge(count)
                .absolute()
                .right(6.0)
                .bottom(-2.0)
                .border_rx({
                    let rail = tone(|p| p.sunken);
                    move || (2.0, rail())
                })
                .visible_rx(move || unread.with(|v| v[id]))
                .pointer_events(false)
        }))
}

/// A count of unread messages in the accent color.
fn badge(count: u8) -> Element {
    let (paint, ink) = (tone(|p| p.accent), tone(|p| p.on_accent));
    row()
        .height(18.0)
        .min_width(18.0)
        .shrink(0.0)
        .padding_x(4.0)
        .center()
        .radius(9.0)
        .bg_rx(paint)
        .child(
            text(count.to_string())
                .font_size(11.0)
                .font_weight(750)
                .color_rx(ink),
        )
}

pub(super) fn channels(chat: Chat, toasts: Toasts) -> Element {
    let opening = chat.mode;
    let labels = chat.workspaces;
    let active = chat.server;
    let search = chat.dm_filter;
    let direct = chat.clone();
    let server = chat.clone();
    column()
        .width(216.0)
        .shrink(0.0)
        .min_height(0.0)
        .bg_rx(tone(|p| p.surface))
        .child(
            row()
                .height(48.0)
                .shrink(0.0)
                .align(Align::Center)
                .padding_x(12.0)
                .border_bottom_rx({
                    let c = tone(|p| p.border);
                    move || (1.0, c())
                })
                .child(
                    text_rx(move || labels.with(|all| all[active.get()].0.clone()))
                        .grow(1.0)
                        .ellipsis(true)
                        .font_weight(710)
                        .font_size(15.0),
                )
                .child(
                    action("Workspace settings", SETTINGS, move || {
                        opening.set(Mode::Settings)
                    })
                    .test_id("chat-settings"),
                ),
        )
        .child(show_else(
            move || active.get() == 0,
            move |_| {
                let direct = direct.clone();
                column()
                    .min_height(0.0)
                    .grow(1.0)
                    .padding((10.0, 8.0))
                    .gap(6.0)
                    .child(
                        text_input(search)
                            .placeholder("Find a DM")
                            .test_id("chat-dm-filter"),
                    )
                    .child(shortcut(
                        "Friends",
                        PEOPLE,
                        "All contacts are listed below.",
                        toasts,
                    ))
                    .child(shortcut(
                        "Requests",
                        INBOX,
                        "You’re caught up on requests.",
                        toasts,
                    ))
                    .child(
                        column()
                            .gap(3.0)
                            .grow(1.0)
                            .min_height(0.0)
                            .overflow_y(Overflow::Scroll)
                            .child(dynamic(move |_| {
                                let query = search.get().to_lowercase();
                                let found: Vec<_> = DMS
                                    .into_iter()
                                    .enumerate()
                                    .filter(|&(_, i)| {
                                        PEOPLE_DATA[i].name.to_lowercase().contains(&query)
                                    })
                                    .collect();
                                if found.is_empty() {
                                    return muted("No matching conversations").padding(8.0);
                                }
                                column().gap(3.0).children(
                                    found
                                        .into_iter()
                                        .map(|(slot, i)| dm_row(direct.clone(), slot, i)),
                                )
                            })),
                    )
            },
            move |_| {
                let server = server.clone();
                dynamic(move |_| workspace(server.clone(), active.get()))
            },
        ))
}

/// The account at the bottom left, under the rail and the list together.
pub(super) fn user_panel(cx: Scope, chat: Chat, toasts: Toasts) -> Element {
    let profile = cx.signal(false);
    let anchor = cx.node_ref();
    let opening = chat.mode;
    let footer = chat.clone();
    row()
        .height(58.0)
        .shrink(0.0)
        .padding_x(8.0)
        .gap(2.0)
        .align(Align::Center)
        .bg_rx(tone(|p| p.sunken))
        .border_top_rx({
            let c = tone(|p| p.border);
            move || (1.0, c())
        })
        .child(
            row()
                .height(42.0)
                .grow(1.0)
                .min_width(0.0)
                .padding_x(4.0)
                .gap(8.0)
                .align(Align::Center)
                .node_ref(anchor)
                .role(Role::Button)
                .aria_label("Your profile")
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .radius_rx(settings().radius)
                .hover({
                    let tint = tone(|p| p.hover);
                    move |s| s.bg(untrack(tint))
                })
                .on_click(move || profile.update(|b| *b = !*b))
                .child(avatar(5, 32.0, true))
                .child(
                    column()
                        .min_width(0.0)
                        .gap(2.0)
                        .child(text("Kit Vela").font_weight(650).ellipsis(true))
                        .child(
                            text_rx(move || {
                                if footer.muted.get() {
                                    "Muted".into()
                                } else {
                                    footer.status.get()
                                }
                            })
                            .font_size(11.0)
                            .ellipsis(true)
                            .color_rx(tone(|p| p.text_muted)),
                        ),
                ),
        )
        .child(toggle_icon("Microphone", MIC, chat.muted))
        .child(toggle_icon("Headphones", HEADPHONES, chat.muted_headphones))
        .child(
            action("Chat settings", SETTINGS, move || {
                opening.set(Mode::Settings)
            })
            .size(30.0),
        )
        .child(mara::ui::overlay(
            profile,
            Overlay::popover()
                .anchor(anchor)
                .placement(Placement::TopStart),
            move |_| profile_card(5, None, toasts),
        ))
}

fn shortcut(
    title: &'static str,
    icon: &'static str,
    detail: &'static str,
    toasts: Toasts,
) -> Element {
    interactive_row(title)
        .height(32.0)
        .child(glyph(icon, 17.0, tone(|p| p.text_secondary)))
        .child(muted(title).font_weight(600))
        .on_click(move || {
            toasts.show(toast(title).description(detail));
        })
}

fn toggle_icon(title: &'static str, icon: &'static str, value: Signal<bool>) -> Element {
    let active = tone(|p| p.danger_subtle);
    action(title, icon, move || value.update(|v| *v = !*v))
        .size(30.0)
        .bg_rx(move || {
            if value.get() {
                active()
            } else {
                Color::TRANSPARENT
            }
        })
}

fn interactive_row(title: &'static str) -> Element {
    let hover = tone(|p| p.hover);
    row()
        .min_width(0.0)
        .padding_x(8.0)
        .gap(8.0)
        .align(Align::Center)
        .radius_rx(settings().radius)
        .cursor(CursorIcon::Pointer)
        .focusable(true)
        .role(Role::Button)
        .aria_label(title)
        .hover(move |s| s.bg(untrack(hover)))
        .active(|s| s.opacity(0.82))
}

fn dm_row(chat: Chat, slot: usize, person: usize) -> Element {
    let room = chat.room;
    let waiting = chat.waiting.get()[slot];
    let tint = tone(|p| p.hover);
    interactive_row(PEOPLE_DATA[person].name)
        .height(43.0)
        .shrink(0.0)
        .bg_rx(move || {
            if room.get() == slot {
                tint()
            } else {
                Color::TRANSPARENT
            }
        })
        .on_click(move || chat.select(0, slot))
        .child(avatar(person, 30.0, person != 4))
        .child(
            column()
                .grow(1.0)
                .min_width(0.0)
                .gap(1.0)
                .child(
                    text(PEOPLE_DATA[person].name)
                        .font_weight(610)
                        .ellipsis(true),
                )
                .child(
                    muted(STATUSES[person])
                        .font_size(11.0)
                        .text_wrap(false)
                        .ellipsis(true),
                ),
        )
        // The list calls this inside its `dynamic`, so a read conversation loses its badge.
        .children((waiting > 0).then(|| badge(waiting)))
}

fn workspace(chat: Chat, server: usize) -> Element {
    let rooms = room_names(server);
    let other = chat.clone();
    let voice = chat.clone();
    let open = chat.channels;
    let more = chat.workrooms;
    column()
        .min_height(0.0)
        .grow(1.0)
        .overflow_y(Overflow::Scroll)
        .padding((8.0, 7.0))
        .gap(8.0)
        .child(category("CHANNELS", open))
        .child(show(open, move |_| {
            column()
                .gap(2.0)
                .children((0..2).map(|i| room_link(chat.clone(), rooms[i], server, i)))
        }))
        .child(category("PROJECT ROOMS", more))
        .child(show(more, move |_| {
            column()
                .gap(2.0)
                .children((2..4).map(|i| room_link(other.clone(), rooms[i], server, i)))
        }))
        .child(kicker("VOICE").padding((9.0, 8.0, 0.0, 8.0)))
        .child(room_link(voice, rooms[4], server, 4))
}

fn category(label: &'static str, open: Signal<bool>) -> Element {
    interactive_row(label)
        .height(26.0)
        .child(
            glyph(CHEVRON, 12.0, tone(|p| p.text_secondary))
                .rotate_rx(move || if open.get() { 90.0 } else { 0.0 }),
        )
        .child(kicker(label))
        .on_click(move || open.update(|b| *b = !*b))
}

fn room_link(chat: Chat, title: &'static str, server: usize, i: usize) -> Element {
    let tint = tone(|p| p.hover);
    let room = chat.room;
    let density = settings().density;
    interactive_row(title)
        .height_rx(move || (32.0 * density.get()).round())
        .bg_rx(move || {
            if room.get() == i {
                tint()
            } else {
                Color::TRANSPARENT
            }
        })
        .child(glyph(
            if i == 4 { PHONE } else { HASH },
            15.0,
            tone(|p| p.text_secondary),
        ))
        .child(text(title).ellipsis(true))
        .on_click(move || {
            chat.select(server, i);
            if i == 4 {
                chat.mode.set(Mode::Voice);
            }
        })
}
