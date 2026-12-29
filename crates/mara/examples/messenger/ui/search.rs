//! Searching messages, with results that jump to their place.

use super::Shell;
use super::common::{clock, date, icon_action};
use crate::icons;
use crate::server::{Hit, Request};
use crate::store::{Place, day_of};
use crate::theme::Tint;
use mara::prelude::*;

#[derive(Clone, PartialEq)]
struct Found {
    channel: u32,
    seq: u32,
    at: u32,
    who: SharedStr,
    place: SharedStr,
    text: SharedStr,
}

impl Found {
    fn new(shell: Shell, hit: &Hit) -> Found {
        let client = shell.client;
        let m = &hit.message;
        let place = client.channel(m.channel).map_or_else(String::new, |c| {
            if c.community.is_some() {
                format!("#{}", c.name)
            } else {
                c.name.to_string()
            }
        });
        let body = crate::markup::plain(&m.body, |id| client.user_name(id));
        Found {
            channel: m.channel,
            seq: m.seq,
            at: m.at,
            who: client.user_name(m.author).to_string().into(),
            place: place.into(),
            text: body.into(),
        }
    }
}

pub fn panel(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let query = signal(String::new());
    let scope = signal(0usize);
    let ticket = signal(0u64);
    let run = move || {
        let text = query.get_untracked().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let id = client.next_id();
        ticket.set(id);
        client.found.set(None);
        let community = match (scope.get_untracked(), client.place.get_untracked()) {
            (0, Place::Community(c)) => Some(c),
            _ => None,
        };
        client.send(Request::Search {
            ticket: id,
            query: text,
            community,
        });
    };
    let results = memo(move || {
        let wanted = ticket.get();
        client.found.with(|f| match f {
            Some((id, hits)) if *id == wanted => hits
                .iter()
                .map(|h| Found::new(shell, h))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        })
    });
    let waiting = memo(move || {
        let wanted = ticket.get();
        wanted != 0
            && client
                .found
                .with(|f| f.as_ref().is_none_or(|(id, _)| *id != wanted))
    });
    let summary = memo(move || {
        if waiting.get() {
            "Searching…".to_owned()
        } else if ticket.get() == 0 {
            "Press Enter to search".to_owned()
        } else {
            match results.with(Vec::len) {
                0 => "Nothing found".to_owned(),
                1 => "1 message".to_owned(),
                n => format!("{n} messages"),
            }
        }
    });
    super::panel::frame(shell, super::panel::THREAD_PANEL)
        .role(Role::Group)
        .aria_label("Search")
        .test_id("search")
        .child(
            row()
                .height(56.0)
                .shrink(0.0)
                .padding((0.0, 8.0, 0.0, 12.0))
                .gap(6.0)
                .align(Align::Center)
                .border_bottom_rx(move || (1.0, look.get().line))
                .child(
                    text_input(query)
                        .placeholder("Search messages")
                        .test_id("search-input")
                        .aria_label("Search messages")
                        .autofocus()
                        .grow(1.0)
                        .on_submit(move |_| run()),
                )
                .child(icon_action(look, icons::CLOSE, "Close search", move || {
                    shell.search_open.set(false);
                })),
        )
        .child(
            row()
                .padding((8.0, 12.0))
                .gap(10.0)
                .align(Align::Center)
                .child(
                    segmented(scope, ["This community", "Everywhere"]).on_change(move |_| run()),
                ),
        )
        .child(
            text_rx(summary)
                .padding((0.0, 16.0, 6.0, 16.0))
                .font_size(11.5)
                .fg(look, |p| p.muted),
        )
        .child(
            virtual_list(
                results,
                76.0,
                |f: &Found| (f.channel, f.seq),
                move |_, item| result(shell, item.get_untracked()),
            )
            .reset_on(ticket)
            .grow(1.0)
            .min_height(0.0)
            .padding((0.0, 8.0))
            .role(Role::List)
            .aria_label("Results"),
        )
}

fn result(shell: Shell, found: Found) -> Element {
    let client = shell.client;
    let look = shell.look;
    let (channel, seq) = (found.channel, found.seq);
    let hours24 = client.settings.use_24h;
    let when = format!(
        "{} · {}",
        date(day_of(found.at)),
        clock(found.at, hours24.get_untracked())
    );
    column()
        .margin((0.0, 0.0, 6.0, 0.0))
        .padding((8.0, 10.0))
        .gap(3.0)
        .radius(10.0)
        .smoothing(0.8)
        .outline(look, |p| p.line)
        .fill_with(look, |p| p.raised)
        .role(Role::Button)
        .aria_label(format!("{} in {}: {}", found.who, found.place, found.text))
        .test_id(format!("hit-{channel}-{seq}"))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .highlights(look)
        .on_click(move || {
            client.open(client.main, channel);
            client.main.reveal(client, seq);
            if shell.width.get_untracked() < super::WIDE {
                shell.search_open.set(false);
            }
        })
        .child(
            row()
                .gap(8.0)
                .align(Align::Baseline)
                .child(
                    text(found.who)
                        .font_size(12.5)
                        .font_weight(700)
                        .text_wrap(false),
                )
                .child(
                    text(found.place)
                        .grow(1.0)
                        .basis(0.0)
                        .min_width(0.0)
                        .font_size(11.5)
                        .text_wrap(false)
                        .ellipsis(true)
                        .fg(look, |p| p.accent),
                ),
        )
        .child(
            text(found.text)
                .font_size(12.5)
                .line_height(1.4)
                .max_lines(2)
                .ellipsis(true),
        )
        .child(text(when).font_size(10.5).fg(look, |p| p.muted))
}
