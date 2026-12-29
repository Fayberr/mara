//! The bar over a conversation.

use super::Shell;
use super::common::{icon_action, status_name};
use crate::icons::{self, glyph};
use crate::server::ChannelKind;
use crate::store::Feed;
use crate::theme::Tint;
use mara::prelude::*;

pub fn header(shell: Shell, feed: Feed, narrow: Memo<bool>) -> Element {
    let client = shell.client;
    let look = shell.look;
    let title = memo(move || {
        let id = feed.channel.get();
        client
            .channels
            .with(|c| c.get(&id).map_or_else(String::new, |c| c.name.to_string()))
    });
    let kind = memo(move || {
        let id = feed.channel.get();
        client
            .channels
            .with(|c| c.get(&id).map_or(ChannelKind::Text, |c| c.kind))
    });
    let topic = memo(move || {
        let id = feed.channel.get();
        match client.channels.with(|c| c.get(&id).cloned()) {
            Some(c) if c.kind == ChannelKind::Direct => c
                .people
                .first()
                .map_or_else(String::new, |&p| status_name(client.status(p)).to_owned()),
            Some(c) if c.kind == ChannelKind::Group => format!("{} people", c.people.len() + 1),
            Some(c) => c.topic.to_string(),
            None => String::new(),
        }
    });
    row()
        .height(56.0)
        .shrink(0.0)
        .padding((0.0, 12.0, 0.0, 16.0))
        .gap(6.0)
        .align(Align::Center)
        .border_bottom_rx(move || (1.0, look.get().line))
        .child(show(narrow, move |_| {
            icon_action(look, icons::PANEL, "Channels", move || {
                shell.drawer.update(|d| *d = !*d);
            })
        }))
        .child(
            row()
                .fg(look, |p| p.muted)
                .shrink(0.0)
                .child(dynamic(move |_| {
                    glyph(
                        match kind.get() {
                            ChannelKind::News => icons::MEGAPHONE,
                            ChannelKind::Voice => icons::SPEAKER,
                            ChannelKind::Direct => icons::AT,
                            ChannelKind::Group => icons::PEOPLE,
                            ChannelKind::Text => icons::HASH,
                        },
                        18.0,
                    )
                })),
        )
        .child(
            column()
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .gap(2.0)
                .child(
                    text_rx(title)
                        .font_size(15.0)
                        .font_weight(700)
                        .letter_spacing(-0.2)
                        .line_height(1.2)
                        .text_wrap(false)
                        .ellipsis(true)
                        .role(Role::Heading),
                )
                .child(show(
                    move || !topic.with(String::is_empty),
                    move |_| {
                        text_rx(topic)
                            .font_size(11.5)
                            .line_height(1.2)
                            .text_wrap(false)
                            .ellipsis(true)
                            .fg(look, |p| p.muted)
                    },
                )),
        )
        .child(header_actions(shell, feed, narrow))
}

fn header_actions(shell: Shell, feed: Feed, narrow: Memo<bool>) -> Element {
    let client = shell.client;
    let look = shell.look;
    row()
        .shrink(0.0)
        .gap(2.0)
        .child(show(
            move || feed.channel.get() == client.main.channel.get() && !narrow.get(),
            move |_| {
                icon_action(look, icons::POP_OUT, "Open in new window", move || {
                    crate::desktop::pop_out(client, feed.channel.get_untracked());
                })
            },
        ))
        .child(show(
            move || feed.channel.get() == client.main.channel.get(),
            move |_| {
                icon_action(look, icons::SEARCH, "Search", move || {
                    shell.search_open.update(|s| *s = !*s);
                })
            },
        ))
        .child(icon_action(
            look,
            icons::PEOPLE,
            "Toggle members",
            move || {
                super::toggle_members(shell);
            },
        ))
}
