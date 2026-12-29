//! One message: who, when, what, its reactions and the actions on it.

use super::Shell;
use super::common::{avatar, clock, icon_action, tint};
use super::content;
use crate::icons::{self, glyph, menu_glyph};
use crate::server::{FileKind, ME, Message, MessageKind};
use crate::store::{Feed, Pending};
use crate::theme::Tint;
use mara::prelude::*;
use mara::types::Key;
use std::rc::Rc;

pub fn message_row(
    cx: Scope,
    shell: Shell,
    feed: Feed,
    message: Rc<Message>,
    grouped: bool,
) -> Element {
    if message.kind != MessageKind::Normal {
        return system_row(shell, &message);
    }
    let client = shell.client;
    let look = shell.look;
    let seq = message.seq;
    let channel = message.channel;
    let mine = message.author == ME;
    let calls_me = message.body.contains(&format!("<@{ME}>"));
    let hovered = cx.memo(move || feed.hovered.get() == Some(seq));
    let flashed = cx.memo(move || feed.flash.get() == Some(seq));
    let gutter = look.0.with_untracked(|p| p.avatar());
    let name = client.user_name(message.author);
    let hours24 = client.settings.use_24h;
    let author_tint = client.user(message.author).map_or(7, |u| u.tint);
    let at = message.at;
    let label = format!(
        "{name}, {}: {}",
        clock(at, true),
        crate::markup::plain(&message.body, |id| client.user_name(id))
    );

    let mut content_column = column().grow(1.0).basis(0.0).min_width(0.0).gap(4.0);
    if let Some(quote) = &message.reply {
        content_column = content_column.child(quote_line(shell, feed, quote));
    }
    if !grouped {
        content_column = content_column.child(
            row()
                .gap(8.0)
                .align(Align::Baseline)
                .child(
                    text(name.to_string())
                        .font_weight(700)
                        .font_size(13.5)
                        .color_rx({
                            let c = tint(look, author_tint);
                            // The tints are backgrounds; mix toward ink to read on paper.
                            move || c().mix(look.get().ink, 0.72)
                        }),
                )
                .child(
                    text_rx(move || clock(at, hours24.get()))
                        .font_size(11.0)
                        .tabular_nums(true)
                        .fg(look, |p| p.muted),
                ),
        );
    }
    if !message.body.is_empty() || message.edited {
        content_column = content_column.child(content::body(
            shell,
            feed,
            seq,
            &message.body,
            message.edited,
        ));
    }
    if !message.attachments.is_empty() {
        content_column = content_column.child(content::attachments(shell, &message.attachments));
    }
    if let Some(sticker) = message.sticker {
        content_column = content_column.child(content::sticker(sticker, 140.0));
    }
    if let Some(preview) = content::link_preview(shell, &message.body) {
        content_column = content_column.child(preview);
    }
    if !message.reactions.is_empty() {
        content_column = content_column.child(reactions(shell, &message));
    }
    if let Some(thread) = message.thread {
        content_column = content_column.child(
            row()
                .align_self(Align::Start)
                .height(28.0)
                .padding((0.0, 10.0, 0.0, 8.0))
                .gap(6.0)
                .align(Align::Center)
                .radius(9.0)
                .smoothing(1.0)
                .outline(look, |p| p.line)
                .fg(look, |p| p.accent)
                .unselectable()
                .role(Role::Button)
                .test_id(format!("thread-{seq}"))
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .highlights(look)
                .on_click(move || super::open_thread(shell, channel, seq))
                .child(glyph(icons::THREAD, 15.0))
                .child(
                    text(format!(
                        "{} {}",
                        thread.replies,
                        if thread.replies == 1 {
                            "reply"
                        } else {
                            "replies"
                        }
                    ))
                    .font_size(12.0)
                    .font_weight(650),
                ),
        );
    }

    let side = if grouped {
        // The time shows in the gutter while the pointer is on the line.
        row()
            .width(gutter)
            .shrink(0.0)
            .justify(Justify::End)
            .unselectable()
            .child(
                text_rx(move || clock(at, hours24.get()))
                    .font_size(10.0)
                    .line_height(2.0)
                    .tabular_nums(true)
                    .text_wrap(false)
                    .fg(look, |p| p.muted)
                    .opacity_rx(move || if hovered.get() { 1.0 } else { 0.0 }),
            )
    } else {
        let author = message.author;
        row()
            .width(gutter)
            .shrink(0.0)
            .align_self(Align::Start)
            .unselectable()
            .cursor(CursorIcon::Pointer)
            .on_click(move || super::open_profile(shell, author))
            .child(avatar(client, look, message.author, gutter))
    };

    let pad_top = if grouped { 2.0 } else { 7.0 };
    let line = stack()
        .test_id(format!("message-{seq}"))
        .role(Role::ListItem)
        .aria_label(label)
        .margin((0.0, 8.0))
        .radius(10.0)
        .smoothing(0.6)
        .bg_rx(move || {
            let p = look.get();
            if flashed.get() {
                p.wash
            } else if calls_me {
                p.mention
            } else if hovered.get() {
                p.hover
            } else {
                Color::TRANSPARENT
            }
        })
        .transition(Transition::new([Prop::Bg], ms(180), Ease::OUT))
        .on_pointer_enter(move |_| {
            feed.hovered.set(Some(seq));
        })
        .on_pointer_leave(move |_| {
            if feed.hovered.get_untracked() == Some(seq) {
                feed.hovered.set(None);
            }
        })
        .child(
            row()
                .padding((pad_top, 12.0, 2.0, 12.0))
                .gap(12.0)
                .align(Align::Start)
                .child(side)
                .child(content_column),
        )
        .child(show(hovered, move |_| toolbar(shell, feed, seq, mine)));

    let line = navigable(cx, shell, feed, seq, mine, line);
    with_menu(shell, feed, &message, line)
}

/// Lets the arrows move between messages and letters act on the chosen one.
/// Only the newest is a Tab stop; the rest are reached from it.
fn navigable(cx: Scope, shell: Shell, feed: Feed, seq: u32, mine: bool, line: Element) -> Element {
    let client = shell.client;
    let look = shell.look;
    let handle = cx.focus_handle();
    let rows = feed.rows_focus.get_untracked();
    rows.borrow_mut().insert(seq, handle);
    cx.on_cleanup(move || {
        if rows.borrow().get(&seq) == Some(&handle) {
            rows.borrow_mut().remove(&seq);
        }
    });
    let newest = cx.memo(move || {
        feed.data
            .with(|d| !d.newer && d.messages.last().map(|m| m.seq) == Some(seq))
    });
    line.focusable(true)
        .focus_handle(handle)
        .tab_stop_rx(newest)
        .focus_visible(move |s| s.border(2.0, look.0.with_untracked(|p| p.accent)))
        .on_key_down(move |e| {
            let Some(k) = e.key() else {
                return;
            };
            if k.modifiers.control || k.modifiers.alt {
                return;
            }
            let rows = feed.rows_focus.get_untracked();
            let channel = feed.channel.get_untracked();
            let step = match &k.key {
                Key::ArrowUp => rows.borrow().range(..seq).next_back().map(|(_, h)| *h),
                Key::ArrowDown => rows.borrow().range(seq + 1..).next().map(|(_, h)| *h),
                Key::Character(c) => {
                    match c.to_lowercase().as_str() {
                        "r" => client.begin_reply(feed, seq),
                        "e" if mine => client.begin_edit(feed, seq),
                        "t" => super::open_thread(shell, channel, seq),
                        "+" => super::pick_reaction(shell, channel, seq),
                        _ => return,
                    }
                    e.prevent_default();
                    e.stop_propagation();
                    return;
                }
                Key::Delete if mine => {
                    e.prevent_default();
                    super::confirm_delete(shell, channel, seq);
                    return;
                }
                _ => return,
            };
            e.prevent_default();
            e.stop_propagation();
            if let Some(next) = step {
                e.focus(next);
            }
        })
}

fn toolbar(shell: Shell, feed: Feed, seq: u32, mine: bool) -> Element {
    let client = shell.client;
    let look = shell.look;
    let channel = feed.channel.get_untracked();
    let mut bar = row()
        .absolute()
        .top(-14.0)
        .right(10.0)
        .z_index(3)
        .padding(2.0)
        .gap(1.0)
        .radius(11.0)
        .smoothing(0.8)
        .unselectable()
        .outline(look, |p| p.line)
        .fill_with(look, |p| p.raised)
        .shadow(Shadow::new(0.0, 3.0, 10.0, Color::rgba8(0, 0, 0, 30)))
        .child(icon_action(look, icons::SMILE, "Add reaction", move || {
            super::pick_reaction(shell, channel, seq);
        }))
        .child(icon_action(look, icons::REPLY, "Reply", move || {
            client.begin_reply(feed, seq);
        }))
        .child(icon_action(look, icons::THREAD, "Open thread", move || {
            super::open_thread(shell, channel, seq);
        }));
    if mine {
        bar = bar.child(icon_action(look, icons::EDIT, "Edit", move || {
            client.begin_edit(feed, seq);
        }));
    }
    bar
}

fn with_menu(shell: Shell, feed: Feed, message: &Message, line: Element) -> Element {
    let client = shell.client;
    let seq = message.seq;
    let channel = message.channel;
    let mine = message.author == ME;
    let body = message.body.clone();
    let link = format!("alder://message/{channel}/{seq}");
    let mut menu = context_menu(line)
        .item(
            menu_item("Reply")
                .icon_view(menu_glyph(icons::REPLY))
                .on_select(move || client.begin_reply(feed, seq)),
        )
        .item(
            menu_item("Open thread")
                .icon_view(menu_glyph(icons::THREAD))
                .on_select(move || super::open_thread(shell, channel, seq)),
        )
        .item(
            menu_item("Add reaction")
                .icon_view(menu_glyph(icons::SMILE))
                .on_select(move || super::pick_reaction(shell, channel, seq)),
        )
        .separator()
        .item(
            menu_item("Copy text")
                .icon_view(menu_glyph(icons::COPY))
                .on_select(move || {
                    mara::ui::copy_to_clipboard(crate::markup::plain(&body, |id| {
                        client.user_name(id)
                    }));
                }),
        )
        .item(
            menu_item("Copy link")
                .icon_view(menu_glyph(icons::LINK))
                .on_select(move || mara::ui::copy_to_clipboard(link.clone())),
        )
        .item(
            menu_item("Mark unread from here")
                .icon_view(menu_glyph(icons::UNREAD))
                .on_select(move || {
                    feed.data.update(|d| d.unread_from = Some(seq));
                    client.badges.update(|b| {
                        if let Some(b) = b.get_mut(&channel) {
                            b.read = seq;
                        }
                    });
                    feed.refresh(client);
                }),
        );
    if mine {
        menu = menu
            .separator()
            .item(
                menu_item("Edit")
                    .icon_view(menu_glyph(icons::EDIT))
                    .on_select(move || client.begin_edit(feed, seq)),
            )
            .item(
                menu_item("Delete")
                    .icon_view(menu_glyph(icons::TRASH))
                    .danger()
                    .on_select(move || super::confirm_delete(shell, channel, seq)),
            );
    }
    menu.into_element()
}

fn quote_line(shell: Shell, feed: Feed, quote: &crate::server::Quote) -> Element {
    let client = shell.client;
    let look = shell.look;
    let seq = quote.seq;
    let name = client.user_name(quote.author);
    let snippet = crate::markup::plain(&quote.snippet, |id| client.user_name(id));
    row()
        .height(24.0)
        .gap(6.0)
        .align(Align::Center)
        .fg(look, |p| p.muted)
        .unselectable()
        .role(Role::Button)
        .aria_label(format!("Reply to {name}: {snippet}. Show it"))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .radius(6.0)
        .highlights(look)
        .on_click(move || feed.reveal(client, seq))
        .child(glyph(icons::REPLY, 13.0))
        .child(
            text(name.to_string())
                .font_size(12.0)
                .font_weight(650)
                .text_wrap(false),
        )
        .child(
            text(snippet)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(12.0)
                .text_wrap(false)
                .ellipsis(true),
        )
}

fn reactions(shell: Shell, message: &Message) -> Element {
    let client = shell.client;
    let look = shell.look;
    let channel = message.channel;
    let seq = message.seq;
    let mut out = row()
        .wrap(true)
        .gap(4.0)
        .unselectable()
        .align(Align::Center);
    for reaction in &message.reactions {
        let emoji = reaction.emoji.clone();
        let mine = reaction.mine;
        let count = reaction.count;
        let custom = emoji.starts_with(':');
        let face = match emoji.strip_prefix(':').and_then(|e| e.strip_suffix(':')) {
            Some(name) => match crate::art::custom_emoji(name) {
                Some(picture) => image(picture).size(16.0),
                None => text(emoji.to_string()),
            },
            None => text(emoji.to_string()).font_size(14.0).line_height(1.0),
        };
        let send = emoji.clone();
        out = out.child(
            row()
                .height(26.0)
                .padding((0.0, 9.0))
                .gap(5.0)
                .align(Align::Center)
                .radius(9.0)
                .smoothing(1.0)
                .role(Role::Button)
                .aria_label(format!(
                    "{emoji} {count}, {}",
                    if mine { "remove yours" } else { "add yours" }
                ))
                .test_id(format!("reaction-{seq}-{emoji}"))
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .border_width(1.0)
                .border_color_rx({
                    let pick = look.c(if mine { |p| p.accent } else { |p| p.line });
                    move || pick()
                })
                .bg_rx(move || {
                    let p = look.get();
                    if mine { p.wash } else { p.raised }
                })
                .hover(move |s| s.bg_rx(move || look.get().hover))
                .ring()
                .on_click(move || client.react(channel, seq, &send, !mine))
                .child(
                    // A picture has no baseline, so it centers; a character shares one.
                    row()
                        .gap(5.0)
                        .align(if custom {
                            Align::Center
                        } else {
                            Align::Baseline
                        })
                        .child(face)
                        .child(
                            text(count.to_string())
                                .font_size(11.5)
                                .font_weight(650)
                                .line_height(1.0)
                                .tabular_nums(true)
                                .color_rx(move || {
                                    let p = look.get();
                                    if mine { p.accent } else { p.soft }
                                }),
                        ),
                ),
        );
    }
    out.child(
        row()
            .height(26.0)
            .width(30.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .radius(9.0)
            .smoothing(1.0)
            .role(Role::Button)
            .aria_label("Add another reaction")
            .focusable(true)
            .cursor(CursorIcon::Pointer)
            .fg(look, |p| p.muted)
            .highlights(look)
            .on_click(move || super::pick_reaction(shell, channel, seq))
            .child(glyph(icons::SMILE, 15.0)),
    )
}

fn system_row(shell: Shell, message: &Message) -> Element {
    let client = shell.client;
    let look = shell.look;
    let name = client.user_name(message.author);
    let (data, words) = match message.kind {
        MessageKind::Joined => (icons::INVITE, "joined the community"),
        _ => (icons::PIN, "pinned a message"),
    };
    let at = message.at;
    let hours24 = client.settings.use_24h;
    row()
        .padding((4.0, 20.0))
        .gap(12.0)
        .align(Align::Center)
        .fg(look, |p| p.muted)
        .test_id(format!("message-{}", message.seq))
        .child(
            row()
                .width(look.0.with_untracked(|p| p.avatar()))
                .justify(Justify::End)
                .unselectable()
                .child(glyph(data, 16.0)),
        )
        .child(
            rich_text([
                span(name.to_string())
                    .weight(650)
                    .color_rx(look.c(|p| p.soft)),
                span(format!(" {words}")),
            ])
            .font_size(12.5),
        )
        .child(
            text_rx(move || clock(at, hours24.get()))
                .font_size(10.5)
                .tabular_nums(true),
        )
}

/// A message on its way, or one that did not get through.
pub fn sending_row(shell: Shell, pending: Rc<Pending>) -> Element {
    let client = shell.client;
    let look = shell.look;
    let nonce = pending.nonce;
    let gutter = look.0.with_untracked(|p| p.avatar());
    let words = crate::markup::plain(&pending.body, |id| client.user_name(id));
    let files = pending.files.len();
    let failed = pending.failed;
    let done = pending.done;
    let mut content_column = column().grow(1.0).basis(0.0).min_width(0.0).gap(4.0);
    if !words.is_empty() {
        content_column = content_column.child(text(words).line_height(1.45).opacity(if failed {
            1.0
        } else {
            0.55
        }));
    }
    if let Some(at) = pending.sticker {
        content_column = content_column.child(content::sticker(at, 96.0).opacity(0.55));
    }
    if files > 0 {
        let images = pending
            .files
            .iter()
            .filter(|f| f.kind == FileKind::Image)
            .count();
        content_column = content_column.child(
            column()
                .width(240.0)
                .gap(4.0)
                .child(
                    text(format!(
                        "{files} {}{}",
                        if files == 1 { "file" } else { "files" },
                        if images > 0 { " with pictures" } else { "" }
                    ))
                    .font_size(12.0)
                    .fg(look, |p| p.muted),
                )
                .child(progress(move || done)),
        );
    }
    if failed {
        content_column = content_column.child(
            row()
                .gap(8.0)
                .align(Align::Center)
                .fg(look, |p| p.danger)
                .unselectable()
                .child(glyph(icons::WARN, 14.0))
                .child(text("Not sent").font_size(12.0).font_weight(650))
                .child(
                    button("Try again")
                        .small()
                        .on_click(move || client.retry(nonce)),
                )
                .child(
                    button("Discard")
                        .ghost()
                        .small()
                        .on_click(move || client.discard(nonce)),
                ),
        );
    }
    row()
        .padding((2.0, 20.0))
        .gap(12.0)
        .align(Align::Start)
        .test_id(format!("sending-{nonce}"))
        .child(
            row()
                .width(gutter)
                .shrink(0.0)
                .justify(Justify::End)
                .fg(look, |p| p.muted)
                .unselectable()
                .child(if failed {
                    row()
                } else {
                    row().child(spinner().size(14.0))
                }),
        )
        .child(content_column)
}
