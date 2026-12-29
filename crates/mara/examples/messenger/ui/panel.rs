//! The panel on the right: the members of the community by role, or one
//! thread.

use super::Shell;
use super::common::{avatar_with_status, icon_action, small_caps, status_name};
use super::message::message_row;
use crate::icons;
use crate::server::{ChannelKind, ROLES, Request, Status, UserId};
use crate::store::Roster;
use crate::theme::Tint;
use mara::prelude::*;
use std::rc::Rc;

pub const PANEL: f32 = 248.0;
pub const THREAD_PANEL: f32 = 360.0;

/// One line of the member list.
#[derive(Clone, PartialEq)]
enum Line {
    Heading(u8, bool, u32),
    Person(UserId, u8),
}

/// Sorted by role, those here first, then by name.
fn lines(roster: &Roster, away_too: bool) -> Vec<Line> {
    let mut order: Vec<usize> = (0..roster.members.len()).collect();
    order.sort_by_cached_key(|&i| {
        let m = &roster.members[i];
        let offline = m.user.status == Status::Offline;
        // Everyone offline goes to the end, whatever their role.
        let group = if offline { ROLES.len() as u8 } else { m.role };
        (group, m.user.name.clone(), m.user.id)
    });
    let mut counts = [0u32; 5];
    for m in roster.members.iter() {
        let group = if m.user.status == Status::Offline {
            ROLES.len()
        } else {
            usize::from(m.role)
        };
        counts[group] += 1;
    }
    let mut out = Vec::with_capacity(order.len() + 5);
    let mut current = None;
    for i in order {
        let m = &roster.members[i];
        let offline = m.user.status == Status::Offline;
        let group = if offline { ROLES.len() as u8 } else { m.role };
        if current != Some(group) {
            current = Some(group);
            out.push(Line::Heading(group, offline, counts[usize::from(group)]));
        }
        if !offline || away_too {
            out.push(Line::Person(m.user.id, m.role));
        }
    }
    out
}

pub fn side_panel(shell: Shell) -> Element {
    let client = shell.client;
    let thread = memo(move || client.thread.get().is_some());
    let search = shell.search_open;
    let shown = memo(move || shell.panel.get() || thread.get() || search.get());
    show(shown, move |_| {
        show_else(
            search,
            move |_| super::search::panel(shell),
            move |_| {
                show_else(
                    thread,
                    move |_| thread_panel(shell),
                    move |_| members(shell),
                )
            },
        )
    })
}

pub fn frame(shell: Shell, width: f32) -> Element {
    let look = shell.look;
    let narrow = memo(move || shell.width.get() < super::WIDE);
    column()
        .width_rx(move || {
            // Over a narrow window the panel takes the room it needs.
            width.min(shell.width.get() - 56.0)
        })
        .height(pct(100.0))
        .shrink(0.0)
        .min_height(0.0)
        .fill_with(look, |p| p.side)
        .border_left_rx(move || (1.0, look.get().line))
        .position_rx(move || {
            if narrow.get() {
                Position::Absolute
            } else {
                Position::Relative
            }
        })
        .top_rx(move || 0.0)
        .right_rx(move || 0.0)
        .z_index(4)
        .shadow_rx(move || {
            if narrow.get() {
                Shadow::new(-6.0, 0.0, 24.0, Color::rgba8(0, 0, 0, 40))
            } else {
                Shadow::new(0.0, 0.0, 0.0, Color::TRANSPARENT)
            }
        })
}

fn panel_header(
    shell: Shell,
    title: impl Fn() -> String + 'static,
    close: impl FnMut() + 'static,
) -> Element {
    let look = shell.look;
    row()
        .height(56.0)
        .shrink(0.0)
        .padding((0.0, 10.0, 0.0, 16.0))
        .align(Align::Center)
        .gap(6.0)
        .border_bottom_rx(move || (1.0, look.get().line))
        .child(
            text_rx(title)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(15.0)
                .font_weight(700)
                .letter_spacing(-0.2)
                .role(Role::Heading),
        )
        .child(icon_action(look, icons::CLOSE, "Close panel", close))
}

fn members(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let community = memo(move || client.community_of(client.main.channel.get()));
    // Ask for the people of a community when it is first looked at.
    effect(move || {
        if let Some(id) = community.get() {
            let have = client
                .roster
                .with(|r| r.as_ref().is_some_and(|r| r.community == id));
            if !have {
                client.send(Request::Roster(id));
            }
        }
    });
    let away = signal(false);
    // The people of a group or direct chat. Its own memo, so that switching
    // between channels of one community does not sort the whole roster again.
    let chat = memo(move || {
        let c = client.channel(client.main.channel.get())?;
        matches!(c.kind, ChannelKind::Group | ChannelKind::Direct).then(|| c.people.clone())
    });
    let list = memo(move || match chat.get() {
        Some(people) => {
            let me = client.me.get().map(|m| m.id);
            people
                .iter()
                .copied()
                .chain(me)
                .map(|id| Line::Person(id, 3))
                .collect()
        }
        None => {
            let id = community.get();
            client.roster.with(|r| {
                r.as_ref()
                    .filter(|r| Some(r.community) == id)
                    .map_or_else(Vec::new, |r| lines(r, away.get()))
            })
        }
    });
    let lines_signal = list;
    let loading = memo(move || lines_signal.with(Vec::is_empty));
    frame(shell, PANEL)
        .role(Role::Group)
        .aria_label("Members")
        .test_id("members")
        .child(panel_header(
            shell,
            move || "Members".to_owned(),
            move || super::toggle_members(shell),
        ))
        .child(show(loading, move |_| {
            column()
                .padding(20.0)
                .align(Align::Center)
                .fg(look, |p| p.muted)
                .child(spinner())
        }))
        .child(
            virtual_list(
                list,
                44.0,
                |line: &Line| match line {
                    Line::Heading(group, ..) => (0, u32::from(*group)),
                    Line::Person(id, _) => (1, *id),
                },
                move |_, line| dynamic(move |_| line_view(shell, line.get(), away)),
            )
            .reset_on(community)
            .grow(1.0)
            .min_height(0.0)
            .padding((4.0, 8.0))
            .role(Role::List)
            .aria_label("Member list")
            .test_id("member-list"),
        )
}

fn line_view(shell: Shell, line: Line, away: Signal<bool>) -> Element {
    let client = shell.client;
    let look = shell.look;
    match line {
        Line::Heading(group, offline, count) => {
            let name = if offline {
                "Offline".to_owned()
            } else {
                ROLES[usize::from(group).min(ROLES.len() - 1)].to_owned()
            };
            let mut heading = row()
                .height(30.0)
                .margin_top(8.0)
                .padding_x(8.0)
                .gap(6.0)
                .align(Align::Center)
                .radius(7.0)
                .child(small_caps(
                    look,
                    format!("{} · {count}", name.to_uppercase()),
                ));
            if offline {
                heading = heading
                    .role(Role::Button)
                    .aria_label_rx(move || {
                        if away.get() {
                            "Hide offline people"
                        } else {
                            "Show offline people"
                        }
                    })
                    .test_id("offline-toggle")
                    .focusable(true)
                    .cursor(CursorIcon::Pointer)
                    .highlights(look)
                    .on_click(move || away.update(|a| *a = !*a))
                    .child(dynamic(move |_| {
                        crate::icons::glyph(
                            if away.get() {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON_RIGHT
                            },
                            13.0,
                        )
                    }))
                    .fg(look, |p| p.muted);
            }
            heading
        }
        Line::Person(id, _) => person(shell, id, client.status(id)),
    }
}

fn person(shell: Shell, id: UserId, status: Status) -> Element {
    let client = shell.client;
    let look = shell.look;
    let name: SharedStr = client.user_name(id).to_string().into();
    let offline = status == Status::Offline;
    row()
        .height(44.0)
        .padding_x(8.0)
        .gap(10.0)
        .align(Align::Center)
        .radius(9.0)
        .smoothing(1.0)
        .role(Role::Button)
        .aria_label(format!("{name}, {}", status_name(status)))
        .test_id(format!("member-{id}"))
        .focusable(true)
        .cursor(CursorIcon::Pointer)
        .highlights(look)
        .opacity(if offline { 0.6 } else { 1.0 })
        .on_click(move || super::open_profile(shell, id))
        .child(avatar_with_status(client, look, id, 30.0, |p| p.side))
        .child(
            text(name)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .font_size(13.0)
                .font_weight(550)
                .text_wrap(false)
                .ellipsis(true),
        )
}

fn thread_panel(shell: Shell) -> Element {
    let client = shell.client;
    let look = shell.look;
    let draft = signal(String::new());
    let feed = client.main;
    let rows = memo(move || client.replies.get());
    let send = move || {
        let body = draft.get_untracked().trim().to_owned();
        if let (false, Some((channel, root))) = (body.is_empty(), client.thread.get_untracked()) {
            client.post(channel, Some(root), body.into(), None, Vec::new(), None);
            draft.set(String::new());
        }
    };
    let waiting = memo(move || {
        let thread = client.thread.get();
        client.pending.with(|p| {
            p.iter()
                .filter(|p| {
                    p.thread.is_some()
                        && thread.is_some_and(|t| (p.channel, p.thread.unwrap_or(0)) == t)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    frame(shell, THREAD_PANEL)
        .role(Role::Group)
        .aria_label("Thread")
        .test_id("thread")
        .child(panel_header(
            shell,
            move || "Thread".to_owned(),
            move || {
                client.thread.set(None);
            },
        ))
        .child(
            virtual_list(
                rows,
                56.0,
                |m: &Rc<crate::server::Message>| (m.seq, m.at),
                move |_, message| {
                    dynamic(move |cx| {
                        // A thread is short: every message shows its author.
                        message_row(cx, shell, feed, message.get(), false)
                    })
                },
            )
            .grow(1.0)
            .min_height(0.0)
            .stick_to_end(true)
            .selectable()
            .padding((8.0, 0.0))
            .aria_label("Replies"),
        )
        .child(each(
            waiting,
            |p| p.nonce,
            move |_, p| dynamic(move |_| super::message::sending_row(shell, p.get())),
        ))
        .child(
            column().padding((8.0, 12.0, 14.0, 12.0)).child(
                text_area(draft)
                    .placeholder("Reply in thread")
                    .aria_label("Reply in thread")
                    .test_id("thread-composer")
                    .rows(1, 5)
                    .submit_on_enter(true)
                    .on_submit(move |_| send())
                    .fill_with(look, |p| p.raised),
            ),
        )
}
