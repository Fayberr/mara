//! Turning the service's events into state. Events can arrive late, out of
//! order or not at all, so messages are merged by their number.

use super::{Client, Feed, Notice, Pending, Place, Roster};
use crate::server::{
    Anchor, BIG_CHANNEL, ChannelId, ChannelKind, Event, ME, Message, Request, Seq,
};
use mara::prelude::*;
use std::rc::Rc;
use std::time::Duration;

/// How long the app waits for the answer to a sent message.
const PATIENCE: Duration = Duration::from_secs(12);

impl Client {
    pub fn apply(self, events: Vec<Event>) {
        batch(|| {
            for event in events {
                self.event(event);
            }
        });
    }

    fn event(self, event: Event) {
        match event {
            Event::Ready(snapshot) => {
                let snapshot = *snapshot;
                self.users.update(|users| {
                    for user in snapshot.users {
                        users.insert(user.id, Rc::new(user));
                    }
                });
                self.me.set(Some(Rc::new(snapshot.me)));
                self.communities
                    .set(snapshot.communities.into_iter().map(Rc::new).collect());
                self.channels.set(
                    snapshot
                        .channels
                        .into_iter()
                        .map(|c| (c.id, Rc::new(c)))
                        .collect(),
                );
                self.badges.set(snapshot.badges.into_iter().collect());
                let first = !self.ready.get_untracked();
                self.ready.set(true);
                if first {
                    let want = self.main.channel.get_untracked();
                    let open = if self.channel(want).is_some() {
                        want
                    } else {
                        BIG_CHANNEL
                    };
                    self.open(self.main, open);
                }
            }
            Event::Users(list) => {
                self.users.update(|users| {
                    for user in list {
                        users.entry(user.id).or_insert_with(|| Rc::new(user));
                    }
                });
            }
            Event::History {
                channel,
                anchor,
                messages,
                older,
                newer,
            } => self.history(channel, anchor, messages, older, newer),
            Event::Arrived { message, thread } => self.arrived(message, thread),
            Event::Changed(message) => {
                let message = Rc::new(message);
                self.each_feed(message.channel, |feed| {
                    feed.data.update(|d| {
                        if d.index_of(message.seq).is_ok() {
                            d.put(message.clone());
                        }
                    });
                });
                if self.thread.get_untracked() == Some((message.channel, message.seq)) {
                    self.replies.update(|list| {
                        if let Some(first) = list.first_mut() {
                            *first = message.clone();
                        }
                    });
                }
            }
            Event::Removed { channel, seq } => self.each_feed(channel, |feed| {
                feed.data.update(|d| d.remove(seq));
            }),
            Event::Sent {
                nonce,
                message,
                thread,
            } => {
                self.pending
                    .update(|list| list.retain(|p| p.nonce != nonce));
                self.place_message(Rc::new(message), thread);
            }
            Event::Failed { nonce } => self.fail(nonce),
            Event::Progress { nonce, done } => {
                self.update_pending(nonce, |p| p.done = done);
            }
            Event::Typing { channel, user } => {
                let stamp = self.next_id();
                self.typing.update(|list| {
                    list.retain(|&(c, u, _)| (c, u) != (channel, user));
                    list.push((channel, user, stamp));
                });
                let typing = self.typing;
                self.cx.timeout(Duration::from_secs(4), move || {
                    typing.update(|list| list.retain(|&(_, _, s)| s != stamp));
                });
            }
            Event::Presence(changes) => {
                self.users.update(|users| {
                    for &(id, status) in &changes {
                        if let Some(user) = users.get_mut(&id) {
                            Rc::make_mut(user).status = status;
                        }
                    }
                });
                if let Some(roster) = self.roster.get_untracked() {
                    let touched = roster
                        .members
                        .iter()
                        .any(|m| changes.iter().any(|&(id, _)| id == m.user.id));
                    if touched {
                        let members = roster
                            .members
                            .iter()
                            .cloned()
                            .map(|mut m| {
                                if let Some(&(_, status)) =
                                    changes.iter().find(|&&(id, _)| id == m.user.id)
                                {
                                    m.user.status = status;
                                }
                                m
                            })
                            .collect();
                        self.roster.set(Some(Roster {
                            community: roster.community,
                            members,
                        }));
                    }
                }
                self.presence.update(|p| *p += 1);
            }
            Event::Badges(list) => {
                self.badges.update(|badges| {
                    for (channel, badge) in list {
                        badges.insert(channel, badge);
                    }
                });
            }
            Event::Roster { community, members } => {
                self.users.update(|users| {
                    for m in members.iter() {
                        users
                            .entry(m.user.id)
                            .or_insert_with(|| Rc::new(m.user.clone()));
                    }
                });
                self.roster.set(Some(Roster { community, members }));
            }
            Event::Thread {
                channel,
                root,
                messages,
            } => {
                if self.thread.get_untracked() == Some((channel, root)) {
                    let parent = self
                        .main
                        .data
                        .with_untracked(|d| d.index_of(root).ok().map(|at| d.messages[at].clone()));
                    let mut list: Vec<Rc<Message>> = parent.into_iter().collect();
                    list.extend(messages.into_iter().map(Rc::new));
                    self.replies.set(list);
                }
            }
            Event::Found { ticket, hits } => {
                self.found.set(Some((ticket, hits)));
            }
            Event::ChannelAdded { channel, category } => {
                let community = channel.community;
                let id = channel.id;
                self.channels.update(|c| {
                    c.insert(id, Rc::new(channel));
                });
                self.communities.update(|list| {
                    for c in list.iter_mut().filter(|c| Some(c.id) == community) {
                        let c = Rc::make_mut(c);
                        if let Some(cat) = c.categories.iter_mut().find(|k| k.id == category) {
                            cat.channels.push(id);
                        }
                    }
                });
                self.open(self.main, id);
            }
            Event::CommunityAdded {
                community,
                channels,
            } => {
                let first = channels.first().map(|c| c.id);
                self.channels.update(|all| {
                    for c in channels {
                        all.insert(c.id, Rc::new(c));
                    }
                });
                let id = community.id;
                self.communities
                    .update(|list| list.push(Rc::new(community)));
                self.place.set(Place::Community(id));
                if let Some(first) = first {
                    self.open(self.main, first);
                }
            }
            Event::Invite { code, .. } => {
                self.invite.set(Some(code));
            }
            Event::Voice { channel, users } => {
                self.voice.update(|voice| {
                    voice.insert(channel, users);
                });
            }
            Event::Connection(up) => self.connection(up),
        }
    }

    fn each_feed(self, channel: ChannelId, mut change: impl FnMut(Feed)) {
        for feed in self.feeds.get_untracked() {
            if feed.channel.get_untracked() == channel {
                change(feed);
                feed.refresh(self);
            }
        }
    }

    pub(super) fn update_pending(self, nonce: u64, change: impl FnOnce(&mut Pending)) {
        let mut channel = None;
        self.pending.update(|list| {
            if let Some(item) = list.iter_mut().find(|p| p.nonce == nonce) {
                channel = Some(item.channel);
                change(Rc::make_mut(item));
            }
        });
        if let Some(channel) = channel {
            self.each_feed(channel, |_| {});
        }
    }

    fn fail(self, nonce: u64) {
        self.update_pending(nonce, |p| p.failed = true);
    }

    /// Gives up on a message if no answer comes.
    pub(super) fn watch(self, nonce: u64) {
        self.cx.timeout(PATIENCE, move || {
            if self
                .pending
                .with_untracked(|list| list.iter().any(|p| p.nonce == nonce && !p.failed))
            {
                self.fail(nonce);
            }
        });
    }

    fn history(
        self,
        channel: ChannelId,
        anchor: Anchor,
        messages: Vec<Message>,
        older: bool,
        newer: bool,
    ) {
        for feed in self.feeds.get_untracked() {
            let waiting = feed.data.with_untracked(|d| d.loading == Some(anchor));
            if feed.channel.get_untracked() != channel || !waiting {
                continue;
            }
            let messages: Vec<Rc<Message>> = messages.iter().cloned().map(Rc::new).collect();
            let fresh = matches!(anchor, Anchor::Latest | Anchor::Around(_));
            feed.data.update(|d| {
                match anchor {
                    Anchor::Latest | Anchor::Around(_) => {
                        d.messages = messages;
                        d.older = older;
                        d.newer = newer;
                    }
                    Anchor::Before(_) => {
                        for m in messages {
                            d.put(m);
                        }
                        d.older = older;
                        d.trim_back();
                    }
                    Anchor::After(_) => {
                        for m in messages {
                            d.put(m);
                        }
                        d.newer = newer;
                        d.trim_front();
                    }
                }
                d.loading = None;
                d.loaded = true;
                if anchor == Anchor::Latest && d.unread_from.is_none() {
                    d.unread_from = self.unread_mark(channel);
                }
                // The mark only means something inside what is loaded.
                if let Some(mark) = d.unread_from
                    && d.index_of(mark).is_err()
                    && d.messages.first().is_some_and(|m| m.seq > mark)
                {
                    d.unread_from = None;
                }
            });
            if fresh {
                feed.restart();
            }
            feed.refresh(self);
            if feed.target.get_untracked().is_some() {
                feed.scroll_to_target();
            } else if anchor == Anchor::Latest {
                self.show_start(feed);
            }
        }
    }

    fn unread_mark(self, channel: ChannelId) -> Option<Seq> {
        let badge = self.badge(channel);
        (badge.unread() > 0).then_some(badge.read)
    }

    /// Where a newly loaded conversation starts: at the unread mark if it is
    /// far up, at the end otherwise.
    pub(super) fn show_start(self, feed: Feed) {
        // Left while reading further up: back to exactly there.
        let channel = feed.channel.get_untracked();
        let stopped = self.stopped.with_untracked(|s| s.get(&channel).cloned());
        if let Some(stopped) = stopped
            && let Some(at) = feed.row_at(stopped.first)
        {
            feed.scroll
                .scroll_to_index_aligned(at, RowAlign::At(stopped.first_top));
            return;
        }
        let far = feed.data.with_untracked(|d| {
            d.unread_from
                .and_then(|mark| d.index_of(mark).ok())
                .filter(|&at| d.messages.len() - at > 8)
        });
        if far.is_some() {
            let at = feed
                .rows
                .with_untracked(|rows| rows.iter().position(|r| matches!(r, super::Row::Unread)));
            if let Some(at) = at {
                feed.scroll.scroll_to_index(at);
                return;
            }
        }
        feed.scroll.jump_to_end();
    }

    fn arrived(self, message: Message, thread: Option<Seq>) {
        let message = Rc::new(message);
        self.typing.update(|list| {
            list.retain(|&(c, u, _)| (c, u) != (message.channel, message.author));
        });
        self.place_message(message.clone(), thread);
        self.consider_notice(&message);
    }

    fn place_message(self, message: Rc<Message>, thread: Option<Seq>) {
        if let Some(root) = thread {
            if self.thread.get_untracked() == Some((message.channel, root)) {
                self.replies.update(|list| list.push(message));
            }
            return;
        }
        let channel = message.channel;
        self.cache_update(channel, &message);
        for feed in self.feeds.get_untracked() {
            if feed.channel.get_untracked() != channel || feed.data.with_untracked(|d| !d.loaded) {
                continue;
            }
            // Looking at the past: the message is not next to what is shown.
            if feed.data.with_untracked(|d| d.newer) {
                feed.below.update(|n| *n += 1);
                continue;
            }
            let follow = feed.scroll.info().at_end() || message.author == ME;
            feed.data.update(|d| {
                d.put(message.clone());
                if follow {
                    d.trim_front();
                }
            });
            feed.refresh(self);
            if follow {
                feed.scroll.jump_to_end();
                self.mark_read(feed);
            } else {
                feed.below.update(|n| *n += 1);
            }
        }
    }

    fn consider_notice(self, message: &Message) {
        let channel = message.channel;
        let Some(info) = self.channel(channel) else {
            return;
        };
        if message.author == ME || self.muted.with_untracked(|m| m.contains(&channel)) {
            return;
        }
        let direct = matches!(info.kind, ChannelKind::Direct | ChannelKind::Group);
        let mentions = message.body.contains(&format!("<@{ME}>"));
        if !(direct || mentions || !self.settings.mention_only.get_untracked()) {
            return;
        }
        let watching = self.window_focused.get_untracked()
            && self
                .feeds
                .with_untracked(|f| f.iter().any(|f| f.channel.get_untracked() == channel));
        if watching {
            return;
        }
        let who = self.user_name(message.author);
        let title = if direct {
            who.to_string()
        } else {
            format!("{who} in #{}", info.name)
        };
        self.notice.set(Some(Notice {
            channel,
            seq: message.seq,
            title: title.into(),
            body: crate::markup::plain(&message.body, |id| self.user_name(id)).into(),
        }));
    }

    fn connection(self, up: bool) {
        self.connected.set(up);
        if !up {
            return;
        }
        if !self.ready.get_untracked() {
            self.send(Request::Connect);
            return;
        }
        // Ask again for what may have been lost on the way.
        for feed in self.feeds.get_untracked() {
            let channel = feed.channel.get_untracked();
            self.send(Request::Look(channel));
            let (anchor, newest) = feed.data.with_untracked(|d| {
                (
                    d.loading,
                    d.messages.last().filter(|_| !d.newer).map(|m| m.seq),
                )
            });
            if let Some(anchor) = anchor {
                feed.request(self, anchor);
            } else if let Some(newest) = newest {
                feed.request(self, Anchor::After(newest));
            }
        }
    }
}
