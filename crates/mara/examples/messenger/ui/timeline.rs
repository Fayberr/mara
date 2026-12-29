//! The list of messages: paging in both directions, the unread mark, jumping
//! to the latest, and the keyboard.

use super::Shell;
use super::common::{date, small_caps};
use super::message::message_row;
use crate::icons::{self, glyph};
use crate::server::Anchor;
use crate::store::{Feed, Row, RowKey};
use crate::theme::Tint;
use mara::prelude::*;

pub fn timeline(shell: Shell, feed: Feed) -> Element {
    let look = shell.look;
    load_more(shell, feed);
    let client = shell.client;
    let list = virtual_list(
        feed.rows,
        56.0,
        Row::key,
        move |_, row_signal: Signal<Row>| {
            dynamic(move |cx| view(cx, shell, feed, row_signal.get()))
        },
    )
    .reset_on(feed.generation)
    .stick_to_end(true)
    .scroll_handle(feed.scroll)
    .on_rows_in_view(move |rows: RowsInView<RowKey>| {
        feed.seen.set(Some(rows));
        client.mark_visible(feed);
    })
    .selectable()
    .grow(1.0)
    .basis(0.0)
    .min_height(0.0)
    // Room between the newest message and the composer.
    .padding((0.0, 0.0, 12.0, 0.0))
    .test_id("timeline")
    .role(Role::List)
    .aria_label("Messages");

    let empty = memo(move || {
        feed.data
            .with(|d| d.loaded && d.messages.is_empty() && !d.newer)
    });
    let loading = memo(move || feed.data.with(|d| !d.loaded));
    stack()
        .grow(1.0)
        .basis(0.0)
        .min_height(0.0)
        .child(column().full().child(list))
        .child(show(loading, move |_| {
            column()
                .absolute()
                .full()
                .align(Align::Center)
                .justify(Justify::Center)
                .gap(10.0)
                .pointer_events(false)
                .fg(look, |p| p.muted)
                .child(spinner())
                .child(text("Loading messages").font_size(12.0))
        }))
        .child(show(empty, move |_| {
            column()
                .absolute()
                .full()
                .align(Align::Center)
                .justify(Justify::Center)
                .gap(6.0)
                .fg(look, |p| p.muted)
                .child(glyph(icons::HASH, 28.0))
                .child(
                    text("Nothing here yet")
                        .font_weight(650)
                        .fg(look, |p| p.ink),
                )
                .child(text("Be the first to say something.").font_size(12.5))
        }))
        .child(latest_pill(shell, feed))
}

/// Asks for more history when the view comes near an end of what is loaded.
fn load_more(shell: Shell, feed: Feed) {
    let client = shell.client;
    effect(move || {
        let info = feed.scroll.info();
        if info.viewport.height <= 0.0 {
            return;
        }
        let near_start = info.offset.y < info.viewport.height;
        let near_end = info.max.y - info.offset.y < info.viewport.height;
        let wanted = feed.data.with(|d| {
            if !d.loaded || d.loading.is_some() {
                return None;
            }
            match (d.messages.first(), d.messages.last()) {
                (Some(first), _) if d.older && near_start => Some(Anchor::Before(first.seq)),
                (_, Some(last)) if d.newer && near_end => Some(Anchor::After(last.seq)),
                _ => None,
            }
        });
        if let Some(anchor) = wanted {
            untrack(|| feed.request(client, anchor));
        }
        if info.at_end() && feed.below.get_untracked() > 0 {
            untrack(|| feed.below.set(0));
        }
    });
}

fn latest_pill(shell: Shell, feed: Feed) -> Element {
    let client = shell.client;
    let look = shell.look;
    let away = memo(move || {
        let info = feed.scroll.info();
        feed.data.with(|d| d.loaded && d.newer)
            || info.max.y - info.offset.y > info.viewport.height * 0.6
    });
    show(away, move |_| {
        row()
            .absolute()
            .bottom(10.0)
            .right(20.0)
            .z_index(2)
            .padding((6.0, 12.0))
            .gap(6.0)
            .align(Align::Center)
            .radius(16.0)
            .smoothing(1.0)
            .test_id("jump-latest")
            .role(Role::Button)
            .focusable(true)
            .cursor(CursorIcon::Pointer)
            .fill_with(look, |p| p.raised)
            .fg(look, |p| p.accent)
            .outline(look, |p| p.line)
            .shadow(Shadow::new(0.0, 4.0, 14.0, Color::rgba8(0, 0, 0, 40)))
            .ring()
            .on_click(move || feed.jump_to_latest(client))
            .child(glyph(icons::DOWN, 16.0))
            .child(
                text_rx(move || match feed.below.get() {
                    0 => "Jump to latest".to_owned(),
                    1 => "1 new message".to_owned(),
                    n => format!("{n} new messages"),
                })
                .font_size(12.5)
                .font_weight(650),
            )
    })
    .into_element()
}

fn divider_line(look: crate::theme::Look, color: fn(&crate::theme::Pal) -> Color) -> Element {
    row().height(1.0).grow(1.0).fill_with(look, color)
}

fn view(cx: Scope, shell: Shell, feed: Feed, row_value: Row) -> Element {
    let client = shell.client;
    let look = shell.look;
    match row_value {
        Row::Top { older: true } | Row::Bottom => row()
            .height(44.0)
            .gap(8.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .fg(look, |p| p.muted)
            .unselectable()
            .child(spinner().size(16.0))
            .child(text("Loading messages").font_size(12.0)),
        Row::Top { older: false } => {
            let channel = client.channel(feed.channel.get_untracked());
            let name = channel.map_or_else(String::new, |c| c.name.to_string());
            column()
                .padding((28.0, 20.0, 8.0, 20.0))
                .gap(4.0)
                .child(
                    text(format!("This is the start of {name}"))
                        .font_size(18.0)
                        .font_weight(700)
                        .letter_spacing(-0.3),
                )
                .child(
                    text("Everything said here stays, so it can be found again.")
                        .font_size(12.5)
                        .fg(look, |p| p.muted),
                )
        }
        Row::Day(day) => row()
            .padding((14.0, 20.0, 6.0, 20.0))
            .gap(12.0)
            .align(Align::Center)
            .unselectable()
            .child(divider_line(look, |p| p.line))
            .child(small_caps(look, date(day).to_uppercase()))
            .child(divider_line(look, |p| p.line)),
        Row::Unread => row()
            .padding((6.0, 20.0))
            .gap(8.0)
            .align(Align::Center)
            .unselectable()
            .fg(look, |p| p.accent)
            .child(divider_line(look, |p| p.accent))
            .child(
                text("NEW")
                    .font_size(10.5)
                    .font_weight(800)
                    .letter_spacing(1.0),
            ),
        Row::Message { message, grouped } => message_row(cx, shell, feed, message, grouped),
        Row::Sending(pending) => super::message::sending_row(shell, pending),
    }
}
