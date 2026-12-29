//! Ctrl+K: type a few letters, go anywhere.

use super::Shell;
use super::common::monogram;
use crate::icons::{self, glyph};
use crate::server::{ChannelId, ChannelKind};
use crate::theme::Tint;
use mara::prelude::*;
use mara::types::Key;

#[derive(Clone, PartialEq)]
struct Target {
    channel: ChannelId,
    name: SharedStr,
    place: SharedStr,
    kind: ChannelKind,
}

const MOST: usize = 40;

fn found(shell: Shell, query: &str) -> Vec<Target> {
    let client = shell.client;
    let needle = query.trim().to_lowercase();
    let badges = client.badges.get_untracked();
    let communities = client.communities.get_untracked();
    let current = client.community_of(client.main.channel.get_untracked());
    let mut list: Vec<(u32, Target)> = client.channels.with_untracked(|channels| {
        channels
            .values()
            .filter_map(|c| {
                let name = c.name.to_lowercase();
                let place = c
                    .community
                    .and_then(|id| communities.iter().find(|m| m.id == id));
                let place_name = place.map_or("Direct message".to_owned(), |p| p.name.to_string());
                // Earlier is better: a name that starts with it, then any word,
                // then anywhere, then the community's name.
                let rank = if needle.is_empty() {
                    let badge = badges.get(&c.id).copied().unwrap_or_default();
                    if badge.mentions > 0 {
                        0
                    } else if badge.unread() > 0 {
                        1
                    } else if c.community.is_none() {
                        2
                    } else {
                        return None;
                    }
                } else if name.starts_with(&needle) {
                    0
                } else if name.split([' ', '-']).any(|w| w.starts_with(&needle)) {
                    1
                } else if name.contains(&needle) {
                    2
                } else if format!("{name} {}", place_name.to_lowercase()).contains(&needle) {
                    3
                } else {
                    return None;
                };
                // Ties go to where you are.
                let elsewhere = u32::from(c.community != current);
                Some((
                    rank * 2 + elsewhere,
                    Target {
                        channel: c.id,
                        name: c.name.to_string().into(),
                        place: place_name.into(),
                        kind: c.kind,
                    },
                ))
            })
            .collect()
    });
    list.sort_by_key(|(rank, t)| (*rank, t.channel));
    list.truncate(MOST);
    list.into_iter().map(|(_, t)| t).collect()
}

pub fn switcher(shell: Shell) -> Element {
    overlay(
        shell.switcher_open,
        Overlay::dialog().scrim(Color::rgba8(0, 0, 0, 100)),
        move |cx| card(cx, shell),
    )
}

fn card(cx: Scope, shell: Shell) -> Element {
    let look = shell.look;
    let client = shell.client;
    let query = signal(String::new());
    let chosen = signal(0usize);
    let results = memo(move || found(shell, &query.get()));
    effect(move || {
        results.get();
        chosen.set(0);
    });
    let list = cx.scroll_handle();
    let go = move |channel: ChannelId| {
        shell.switcher_open.set(false);
        client.open(client.main, channel);
    };
    column()
        .width_rx(move || (shell.width.get() - 24.0).min(520.0))
        .padding(8.0)
        .gap(6.0)
        .radius(16.0)
        .smoothing(0.8)
        .fill_with(look, |p| p.raised)
        .fg(look, |p| p.ink)
        .outline(look, |p| p.line)
        .font_family("Inter Variable, Noto Color Emoji, sans-serif")
        .shadow(Shadow::new(0.0, 20.0, 50.0, Color::rgba8(0, 0, 0, 80)))
        .role(Role::Dialog)
        .aria_label("Go to")
        .test_id("switcher")
        .child(
            text_input(query)
                .placeholder("Where to? Type a channel or a name")
                .test_id("switcher-input")
                .aria_label("Go to a channel or person")
                .autofocus()
                .on_key_down(move |e| {
                    let count = results.with_untracked(Vec::len);
                    let Some(key) = e.key().map(|k| k.key.clone()) else {
                        return;
                    };
                    let next = match key {
                        Key::ArrowDown => (chosen.get_untracked() + 1) % count.max(1),
                        Key::ArrowUp => (chosen.get_untracked() + count.max(1) - 1) % count.max(1),
                        _ => return,
                    };
                    e.prevent_default();
                    chosen.set(next);
                    list.scroll_to_index(next.saturating_sub(3));
                })
                .on_submit(move |_| {
                    let target = results.with_untracked(|r| r.get(chosen.get_untracked()).cloned());
                    if let Some(target) = target {
                        go(target.channel);
                    }
                }),
        )
        .child(
            virtual_list(
                results,
                40.0,
                |t: &Target| t.channel,
                move |cx, item| {
                    let target = item.get_untracked();
                    let id = target.channel;
                    let here = cx.memo(move || {
                        results.with(|r| r.get(chosen.get()).map(|t| t.channel)) == Some(id)
                    });
                    let face = match target.kind {
                        ChannelKind::Direct | ChannelKind::Group => {
                            monogram(look, super::common::initials(&target.name), 5, 26.0)
                        }
                        kind => row()
                            .size(26.0)
                            .align(Align::Center)
                            .justify(Justify::Center)
                            .fg(look, |p| p.muted)
                            .child(glyph(
                                if kind == ChannelKind::Voice {
                                    icons::SPEAKER
                                } else {
                                    icons::HASH
                                },
                                16.0,
                            )),
                    };
                    row()
                        .height(40.0)
                        .padding_x(8.0)
                        .gap(10.0)
                        .align(Align::Center)
                        .radius(10.0)
                        .smoothing(1.0)
                        .role(Role::ListOption)
                        .aria_selected_rx(here)
                        .test_id(format!("go-{id}"))
                        .cursor(CursorIcon::Pointer)
                        .bg_rx(move || {
                            if here.get() {
                                look.get().wash
                            } else {
                                Color::TRANSPARENT
                            }
                        })
                        .on_click(move || go(id))
                        .child(face)
                        .child(
                            // Two sizes of text on one line share a baseline.
                            row()
                                .grow(1.0)
                                .basis(0.0)
                                .min_width(0.0)
                                .gap(10.0)
                                .align(Align::Baseline)
                                .child(
                                    text(target.name)
                                        .grow(1.0)
                                        .basis(0.0)
                                        .min_width(0.0)
                                        .font_weight(600)
                                        .font_size(13.5)
                                        .text_wrap(false)
                                        .ellipsis(true),
                                )
                                .child(
                                    text(target.place)
                                        .font_size(11.5)
                                        .text_wrap(false)
                                        .color_rx(move || {
                                            let p = look.get();
                                            // The washed row needs the stronger ink.
                                            if here.get() { p.soft } else { p.muted }
                                        }),
                                ),
                        )
                },
            )
            .scroll_handle(list)
            // A new query is a new list, not more of the same.
            .reset_on(query)
            .height_rx(move || (results.with(Vec::len) as f32 * 40.0).clamp(40.0, 320.0))
            .role(Role::ListBox)
            .aria_label("Results"),
        )
        .child(show(
            move || results.with(Vec::is_empty),
            move |_| {
                text("Nothing by that name")
                    .padding(8.0)
                    .font_size(12.5)
                    .fg(look, |p| p.muted)
            },
        ))
}
