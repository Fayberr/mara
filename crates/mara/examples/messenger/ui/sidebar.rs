//! The channel list of a community, with categories, or the direct messages.

use super::common::{avatar_with_status, count_badge, monogram, small_caps};
use super::{SIDEBAR, Shell};
use crate::icons::{self, glyph, menu_glyph};
use crate::server::{Badge, ChannelId, ChannelKind};
use crate::store::{Before, Place};
use crate::theme::Tint;
use mara::prelude::*;

/// One line of the channel list.
#[derive(Clone, PartialEq)]
enum Item {
    Category {
        id: u32,
        name: SharedStr,
        collapsed: bool,
    },
    Channel(ChannelId),
    Person(ChannelId),
    Voice(ChannelId, u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ItemKey {
    Category(u32),
    Channel(ChannelId),
}

impl Item {
    fn key(&self) -> ItemKey {
        match self {
            Item::Category { id, .. } => ItemKey::Category(*id),
            Item::Channel(c) | Item::Person(c) | Item::Voice(c, _) => ItemKey::Channel(*c),
        }
    }
}

fn items(shell: Shell) -> Memo<Vec<Item>> {
    let client = shell.client;
    memo(move || match client.place.get() {
        Place::Directs => client.channels.with(|channels| {
            let mut ids: Vec<ChannelId> = channels
                .values()
                .filter(|c| c.community.is_none())
                .map(|c| c.id)
                .collect();
            ids.sort_unstable();
            ids.into_iter().map(Item::Person).collect()
        }),
        Place::Community(community) => {
            let collapsed = client.collapsed.get();
            let active = client.main.channel.get();
            let channels = client.channels.get();
            let voice = client.voice.get();
            let Some(info) = client
                .communities
                .with(|list| list.iter().find(|c| c.id == community).cloned())
            else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for category in &info.categories {
                let folded = collapsed.contains(&category.id);
                out.push(Item::Category {
                    id: category.id,
                    name: category.name.to_string().into(),
                    collapsed: folded,
                });
                for &id in &category.channels {
                    // A folded category still shows where you are and what calls.
                    let keep = !folded
                        || id == active
                        || client
                            .badges
                            .with(|b| b.get(&id).is_some_and(|b| b.mentions > 0));
                    if !keep {
                        continue;
                    }
                    let kind = channels.get(&id).map(|c| c.kind);
                    out.push(match kind {
                        Some(ChannelKind::Voice) => {
                            Item::Voice(id, voice.get(&id).map_or(0, |u| u.len() as u32))
                        }
                        _ => Item::Channel(id),
                    });
                }
            }
            out
        }
    })
}

pub fn sidebar(cx: Scope, shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let title = memo(move || match client.place.get() {
        Place::Directs => "Messages".to_owned(),
        Place::Community(id) => client
            .communities
            .with(|l| l.iter().find(|c| c.id == id).map(|c| c.name.to_string()))
            .unwrap_or_default(),
    });
    let list = items(shell);
    let order = memo(move || list.get().iter().map(Item::key).collect::<Vec<_>>());
    let reorder = reorder(cx, shell, order);
    let rows = reorder.clone();
    let channels = virtual_list(list, 32.0, Item::key, move |cx, item| {
        row_view(cx, shell, &rows, item)
    })
    .grow(1.0)
    .min_height(0.0)
    .padding((8.0, 8.0))
    .test_id("channel-list")
    .role(Role::List)
    .aria_label("Channels");
    column()
        .width(SIDEBAR)
        .height(pct(100.0))
        .shrink(0.0)
        .min_height(0.0)
        .fill_with(look, |p| p.side)
        .border_right_rx(move || (1.0, look.get().line))
        .child(
            row()
                .height(56.0)
                .shrink(0.0)
                .padding((0.0, 10.0, 0.0, 16.0))
                .gap(6.0)
                .align(Align::Center)
                .border_bottom_rx(move || (1.0, look.get().line))
                .child(title_menu(shell, title)),
        )
        .child(reorder.area(channels).grow(1.0).min_height(0.0))
        .child(super::sidebar_footer(shell))
}

/// Channels and categories can be dragged or moved by keys into another order.
fn reorder(cx: Scope, shell: Shell, order: Memo<Vec<ItemKey>>) -> Reorder<ItemKey> {
    let client = shell.client;
    let community = move || match client.place.get_untracked() {
        Place::Community(id) => Some(id),
        Place::Directs => None,
    };
    Reorder::new(cx, order)
        .can_drag(move |key| match key {
            ItemKey::Category(_) => true,
            ItemKey::Channel(id) => client.community_of(*id).is_some(),
        })
        .accepts(move |moved, before| match moved {
            // Categories go between categories.
            ItemKey::Category(_) => matches!(before, None | Some(ItemKey::Category(_))),
            // A channel needs a heading above it.
            ItemKey::Channel(_) => {
                let first = order.with_untracked(|o| o.first().copied());
                !matches!(first, Some(ItemKey::Category(_))) || before != first.as_ref()
            }
        })
        .on_move(move |Move { key, before }| {
            let Some(community) = community() else {
                return;
            };
            match key {
                ItemKey::Category(id) => {
                    let before = before.and_then(|b| match b {
                        ItemKey::Category(k) => Some(k),
                        ItemKey::Channel(_) => None,
                    });
                    client.move_category(community, id, before);
                }
                ItemKey::Channel(id) => {
                    let before = match before {
                        Some(ItemKey::Channel(c)) => Before::Channel(c),
                        Some(ItemKey::Category(k)) => Before::Category(k),
                        None => Before::End,
                    };
                    client.move_channel(community, id, before);
                }
            }
        })
}

/// One line. Lines change what they show in place, so that the keyboard stays
/// where it is; only the count of people in a voice room rebuilds one.
fn row_view(cx: Scope, shell: Shell, reorder: &Reorder<ItemKey>, item: Signal<Item>) -> Element {
    let first = item.get_untracked();
    let key = first.key();
    match first {
        Item::Category { id, name, .. } => {
            let label: SharedStr = name.to_uppercase().into();
            let row = category_row(shell, id, name, item);
            let look = shell.look;
            reorder.item(cx, key, row, move |_| {
                lifted_row(small_caps(look, label.clone()))
            })
        }
        Item::Channel(id) => {
            let (name, kind) = channel_name(shell, id);
            reorder.item(cx, key, channel_row(shell, id), move |_| {
                lifted_row(glyph(channel_icon(kind), 16.0))
                    .child(text(name.clone()).font_size(13.5).font_weight(500))
            })
        }
        Item::Voice(id, _) => {
            let (name, kind) = channel_name(shell, id);
            let row = dynamic(move |_| {
                let count = match item.get() {
                    Item::Voice(_, count) => count,
                    _ => 0,
                };
                voice_row(shell, id, count)
            });
            reorder.item(cx, key, row, move |_| {
                lifted_row(glyph(channel_icon(kind), 16.0))
                    .child(text(name.clone()).font_size(13.5).font_weight(500))
            })
        }
        Item::Person(id) => person_row(shell, id),
    }
}

/// What travels with the pointer: the row's icon and name.
fn lifted_row(first: Element) -> Element {
    row()
        .padding_x(10.0)
        .gap(8.0)
        .height(32.0)
        .align(Align::Center)
        .child(first)
}

fn channel_name(shell: Shell, id: ChannelId) -> (SharedStr, ChannelKind) {
    shell.client.channel(id).map_or_else(
        || (SharedStr::from("?"), ChannelKind::Text),
        |c| (c.name.to_string().into(), c.kind),
    )
}

fn category_row(shell: Shell, id: u32, name: SharedStr, item: Signal<Item>) -> Element {
    let client = shell.client;
    let look = shell.look;
    let upper: SharedStr = name.to_uppercase().into();
    let collapsed = memo(move || {
        matches!(
            item.get(),
            Item::Category {
                collapsed: true,
                ..
            }
        )
    });
    row()
        .height(30.0)
        .margin_top(8.0)
        .padding_x(4.0)
        .gap(4.0)
        .align(Align::Center)
        .radius(7.0)
        .role(Role::Button)
        .aria_label_rx({
            let name = name.clone();
            move || {
                let state = if collapsed.get() {
                    "collapsed"
                } else {
                    "expanded"
                };
                format!("{name}, {state}")
            }
        })
        .test_id(format!("category-{id}"))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .fg(look, |p| p.muted)
        .highlights(look)
        .on_click(move || client.toggle_category(id))
        .child(dynamic(move |_| {
            glyph(
                if collapsed.get() {
                    icons::CHEVRON_RIGHT
                } else {
                    icons::CHEVRON_DOWN
                },
                14.0,
            )
        }))
        .child(
            small_caps(look, upper)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .text_wrap(false)
                .ellipsis(true),
        )
}

fn channel_icon(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::News => icons::MEGAPHONE,
        ChannelKind::Voice => icons::SPEAKER,
        _ => icons::HASH,
    }
}

/// The frame of a clickable line of the list.
fn entry(shell: Shell, id: ChannelId, height: f32) -> Element {
    let client = shell.client;
    let look = shell.look;
    let here = memo(move || client.main.channel.get() == id);
    row()
        .height(height)
        .gap(8.0)
        .padding_x(8.0)
        .align(Align::Center)
        .radius(8.0)
        .smoothing(1.0)
        .role(Role::Button)
        .aria_selected_rx(here)
        .test_id(format!("channel-{id}"))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .bg_rx(move || {
            if here.get() {
                look.get().wash
            } else {
                Color::TRANSPARENT
            }
        })
        .hover(move |s| {
            s.bg_rx(move || {
                if here.get() {
                    look.get().wash
                } else {
                    look.get().hover
                }
            })
        })
        .focus_visible(move |s| s.border(2.0, look.0.with_untracked(|p| p.accent)))
        .on_click(move || client.open(client.main, id))
}

fn channel_row(shell: Shell, id: ChannelId) -> Element {
    let client = shell.client;
    let look = shell.look;
    let (name, kind) = channel_name(shell, id);
    let badge = memo(move || {
        client
            .badges
            .with(|b| b.get(&id).copied().unwrap_or_default())
    });
    let muted = memo(move || client.muted.with(|m| m.contains(&id)));
    let loud =
        memo(move || !muted.get() && (badge.get().unread() > 0 || client.main.channel.get() == id));
    let color = move || {
        let p = look.get();
        if loud.get() {
            p.ink
        } else if muted.get() {
            p.muted.with_alpha(0.7)
        } else {
            p.muted
        }
    };
    let row = entry(shell, id, 32.0)
        .color_rx(color)
        .aria_label_rx({
            let name = name.clone();
            move || label(&name, badge.get(), muted.get())
        })
        .child(glyph(channel_icon(kind), 16.0))
        .child(
            text(name)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(13.5)
                .text_wrap(false)
                .ellipsis(true)
                .font_weight_rx(move || if loud.get() { 650 } else { 500 }),
        )
        .child(show(muted, move |_| glyph(icons::BELL_OFF, 14.0)))
        .child(show(
            move || badge.get().mentions > 0,
            move |_| count_badge(look, move || u32::from(badge.get().mentions)),
        ));
    context_menu(row)
        .item(
            menu_item("Mark as read")
                .icon_view(menu_glyph(icons::CHECK))
                .on_select(move || {
                    client.badges.update(|b| {
                        if let Some(b) = b.get_mut(&id) {
                            b.read = b.end;
                            b.mentions = 0;
                        }
                    });
                }),
        )
        .item(
            menu_item("Mute channel")
                .checked(muted)
                .on_select(move || client.toggle_mute(id)),
        )
        .item(
            menu_item("Open in new window")
                .icon_view(menu_glyph(icons::POP_OUT))
                .on_select(move || crate::desktop::pop_out(shell.client, id)),
        )
        .into_element()
}

fn label(name: &str, badge: Badge, muted: bool) -> String {
    let mut out = name.to_owned();
    if muted {
        out.push_str(", muted");
    }
    if badge.mentions > 0 {
        out.push_str(&format!(", {} mentions", badge.mentions));
    } else if badge.unread() > 0 {
        out.push_str(&format!(", {} unread", badge.unread()));
    }
    out
}

fn voice_row(shell: Shell, id: ChannelId, count: u32) -> Element {
    let client = shell.client;
    let look = shell.look;
    let name: SharedStr = client
        .channel(id)
        .map_or_else(|| "?".into(), |c| c.name.to_string().into());
    let users = client
        .voice
        .with_untracked(|v| v.get(&id).cloned())
        .unwrap_or_default();
    column()
        .child(
            entry(shell, id, 32.0)
                .fg(look, |p| p.muted)
                .aria_label(format!("Voice channel {name}, {count} in it, join"))
                .on_click(move || client.join_voice(Some(id)))
                .child(glyph(icons::SPEAKER, 16.0))
                .child(
                    text(name)
                        .grow(1.0)
                        .basis(0.0)
                        .min_width(0.0)
                        .font_size(13.5)
                        .font_weight(500),
                ),
        )
        .children(users.into_iter().map(move |user| {
            row()
                .height(26.0)
                .padding((0.0, 0.0, 0.0, 32.0))
                .gap(8.0)
                .align(Align::Center)
                .child(super::common::avatar(client, look, user, 18.0))
                .child(
                    text(client.user_name(user).to_string())
                        .font_size(12.5)
                        .fg(look, |p| p.soft),
                )
        }))
}

fn person_row(shell: Shell, id: ChannelId) -> Element {
    let client = shell.client;
    let look = shell.look;
    let Some(channel) = client.channel(id) else {
        return row();
    };
    let badge = memo(move || {
        client
            .badges
            .with(|b| b.get(&id).copied().unwrap_or_default())
    });
    let group = channel.kind == ChannelKind::Group;
    let name: SharedStr = channel.name.to_string().into();
    let face = if group {
        monogram(
            look,
            channel.people.len().saturating_add(1).to_string(),
            7,
            32.0,
        )
    } else {
        avatar_with_status(
            client,
            look,
            channel.people.first().copied().unwrap_or(0),
            32.0,
            |p| p.side,
        )
    };
    entry(shell, id, 44.0)
        .aria_label_rx({
            let name = name.clone();
            move || label(&name, badge.get(), false)
        })
        .child(face)
        .child(
            text(name)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(13.5)
                .text_wrap(false)
                .ellipsis(true)
                .font_weight_rx(move || if badge.get().unread() > 0 { 650 } else { 500 }),
        )
        .child(show(
            move || badge.get().unread() > 0,
            move |_| count_badge(look, move || badge.get().unread()),
        ))
}

/// The name of the place, which opens what can be done with it.
fn title_menu(shell: Shell, title: Memo<String>) -> Element {
    let look = shell.look;
    let client = shell.client;
    let trigger = row()
        .gap(4.0)
        .padding((4.0, 6.0))
        .radius(8.0)
        .align(Align::Center)
        .role(Role::Button)
        .aria_label_rx(move || format!("{}, options", title.get()))
        .test_id("community-menu")
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .highlights(look)
        .child(
            text_rx(title)
                .font_size(15.0)
                .font_weight(700)
                .letter_spacing(-0.2)
                .text_wrap(false)
                .ellipsis(true)
                .max_width(160.0),
        )
        .child(glyph(icons::CHEVRON_DOWN, 14.0));
    row()
        .grow(1.0)
        .basis(0.0)
        .min_width(0.0)
        .margin_left(-6.0)
        .child(
            menu(trigger)
                .item(
                    menu_item("Invite people")
                        .icon_view(menu_glyph(icons::INVITE))
                        .on_select(move || shell.asking.set(Some(super::dialogs::Ask::Invite))),
                )
                .item(
                    menu_item("Create channel")
                        .icon_view(menu_glyph(icons::PLUS))
                        .disabled_rx(move || client.place.get() == Place::Directs)
                        .on_select(move || shell.asking.set(Some(super::dialogs::Ask::Channel))),
                )
                .separator()
                .item(
                    menu_item("Start a community")
                        .icon_view(menu_glyph(icons::HOME))
                        .on_select(move || shell.asking.set(Some(super::dialogs::Ask::Community))),
                )
                .item(
                    menu_item("Search")
                        .icon_view(menu_glyph(icons::SEARCH))
                        .shortcut("Ctrl F")
                        .on_select(move || shell.search_open.set(true)),
                )
                .item(
                    menu_item("Settings")
                        .icon_view(menu_glyph(icons::GEAR))
                        .shortcut("Ctrl ,")
                        .on_select(move || shell.settings_open.set(true)),
                ),
        )
}
