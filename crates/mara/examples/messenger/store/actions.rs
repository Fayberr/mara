//! What the user does: each one changes the state at once where it can and
//! tells the service.

use super::{Client, Data, Feed, Mode, Pending, PendingFile, Place, RowKey};
use crate::server::{Anchor, ChannelId, ChannelKind, CommunityId, ME, Request, Seq, Upload};
use mara::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

/// Conversations kept around so that going back is instant.
const CACHED: usize = 6;

impl Client {
    /// Shows a channel in a feed, keeping the draft of the one left behind.
    pub fn open(self, feed: Feed, channel: ChannelId) {
        let old = feed.channel.get_untracked();
        if old == channel {
            return;
        }
        batch(|| {
            self.keep(feed, old);
            feed.channel.set(channel);
            let draft = self
                .drafts
                .with_untracked(|d| d.get(&channel).cloned())
                .unwrap_or_default();
            feed.draft.set(draft);
            feed.files.set(Vec::new());
            feed.mode.set(Mode::Write);
            feed.target.set(None);
            feed.flash.set(None);
            feed.revealed.set(Vec::new());
            // Only the main window decides what the sidebar shows.
            let place = self.community_of(channel).map_or_else(
                || self.channel(channel).map(|_| Place::Directs),
                |c| Some(Place::Community(c)),
            );
            if let Some(place) = place
                && feed == self.main
            {
                self.place.set(place);
                self.last_in.update(|m| {
                    m.insert(place, channel);
                });
            }
            self.send(Request::Look(channel));
            let cached = self.cache.with_untracked(|c| {
                c.iter()
                    .find(|(id, _)| *id == channel)
                    .map(|(_, d)| d.clone())
            });
            match cached {
                Some(mut data) => {
                    data.unread_from = self
                        .badge(channel)
                        .unread()
                        .gt(&0)
                        .then(|| self.badge(channel).read);
                    data.loading = None;
                    let newest = data.messages.last().filter(|_| !data.newer).map(|m| m.seq);
                    feed.data.set(data);
                    feed.restart();
                    feed.refresh(self);
                    self.show_start(feed);
                    if let Some(newest) = newest {
                        feed.request(self, Anchor::After(newest));
                    }
                }
                None => {
                    feed.data.set(Data::default());
                    feed.restart();
                    feed.refresh(self);
                    feed.request(self, Anchor::Latest);
                }
            }
        });
    }

    /// Remembers the draft and the loaded messages of a channel being left.
    fn keep(self, feed: Feed, channel: ChannelId) {
        let draft = feed.draft.get_untracked();
        self.drafts.update(|d| {
            if draft.plain_text().trim().is_empty() {
                d.remove(&channel);
            } else {
                d.insert(channel, draft);
            }
        });
        let at_end = feed.scroll.info().at_end();
        let seen = feed.seen.get_untracked();
        self.stopped.update(|s| match seen.filter(|_| !at_end) {
            Some(seen) => {
                s.insert(channel, seen);
            }
            None => {
                s.remove(&channel);
            }
        });
        let data = feed.data.get_untracked();
        if data.loaded && !data.newer {
            self.cache.update(|c| {
                c.retain(|(id, _)| *id != channel);
                c.insert(0, (channel, data));
                c.truncate(CACHED);
            });
        }
    }

    pub(super) fn cache_update(self, channel: ChannelId, message: &Rc<crate::server::Message>) {
        let cached = self
            .cache
            .with_untracked(|c| c.iter().any(|(id, _)| *id == channel));
        if cached {
            self.cache.update(|c| {
                if let Some((_, data)) = c.iter_mut().find(|(id, _)| *id == channel) {
                    data.put(message.clone());
                    data.trim_front();
                }
            });
        }
    }

    /// Switches the sidebar to a community or the direct messages.
    pub fn go_to(self, place: Place) {
        self.place.set(place);
        let channels = self.channels.get_untracked();
        let remembered = self.last_in.with_untracked(|m| m.get(&place).copied());
        let channel = remembered.or_else(|| match place {
            Place::Community(id) => self
                .community(id)?
                .categories
                .iter()
                .flat_map(|c| c.channels.iter().copied())
                .find(|c| channels.get(c).is_some_and(|c| c.kind == ChannelKind::Text)),
            Place::Directs => channels
                .values()
                .filter(|c| c.community.is_none())
                .map(|c| c.id)
                .min(),
        });
        if let Some(channel) = channel {
            self.open(self.main, channel);
        }
    }

    /// Drops the remembered place of a channel, which then opens at its start.
    pub fn forget_place(self, channel: ChannelId) {
        self.stopped.update(|s| {
            s.remove(&channel);
        });
    }

    pub fn mark_read(self, feed: Feed) {
        let channel = feed.channel.get_untracked();
        let badge = self.badge(channel);
        if (badge.unread() == 0 && badge.mentions == 0)
            || !self.window_focused.get_untracked()
            || feed.data.with_untracked(|d| d.newer)
        {
            return;
        }
        self.badges.update(|b| {
            if let Some(b) = b.get_mut(&channel) {
                b.read = b.end;
                b.mentions = 0;
            }
        });
        self.send(Request::Read {
            channel,
            upto: badge.end,
        });
    }

    /// Marks what is on screen as read, and no more than that.
    pub fn mark_visible(self, feed: Feed) {
        match feed.seen.get_untracked().map(|rows| rows.last) {
            Some(RowKey::Message(seq)) => self.mark_seen(feed, seq),
            // Own messages on their way come after all the others.
            Some(RowKey::Sending(_)) => self.mark_read(feed),
            _ => {}
        }
    }

    /// Marks the messages up to `last` as read.
    pub fn mark_seen(self, feed: Feed, last: Seq) {
        let channel = feed.channel.get_untracked();
        let badge = self.badge(channel);
        let upto = (last + 1).min(badge.end);
        if upto <= badge.read || !self.window_focused.get_untracked() {
            return;
        }
        self.badges.update(|b| {
            if let Some(b) = b.get_mut(&channel) {
                b.read = upto;
                if upto >= b.end {
                    b.mentions = 0;
                }
            }
        });
        self.send(Request::Read { channel, upto });
    }

    /// Sends what is in the composer, or saves the edit.
    pub fn submit(self, feed: Feed) {
        let text = encode(&feed.draft.get_untracked());
        let text = text.trim();
        let channel = feed.channel.get_untracked();
        if let Mode::Edit(seq) = feed.mode.get_untracked() {
            if text.is_empty() {
                return;
            }
            self.send(Request::Edit {
                channel,
                seq,
                body: text.into(),
            });
            feed.mode.set(Mode::Write);
            feed.draft.set(Document::default());
            return;
        }
        let files: Vec<Upload> = feed
            .files
            .with_untracked(|f| f.iter().map(|f| f.upload.clone()).collect());
        if text.is_empty() && files.is_empty() {
            return;
        }
        let reply = match feed.mode.get_untracked() {
            Mode::Reply(seq) => Some(seq),
            _ => None,
        };
        batch(|| {
            self.post(channel, None, text.into(), reply, files, None);
            feed.draft.set(Document::default());
            feed.files.set(Vec::new());
            feed.mode.set(Mode::Write);
            feed.jump_to_latest(self);
        });
    }

    /// Puts a message on its way, shown at once as sending.
    pub fn post(
        self,
        channel: ChannelId,
        thread: Option<Seq>,
        body: Arc<str>,
        reply: Option<Seq>,
        files: Vec<Upload>,
        sticker: Option<u8>,
    ) {
        let nonce = self.next_id();
        let item = Pending {
            nonce,
            channel,
            thread,
            body,
            reply,
            files,
            sticker,
            failed: false,
            done: 0.0,
        };
        self.send_pending(&item);
        self.pending.update(|list| list.push(Rc::new(item)));
        for feed in self.feeds.get_untracked() {
            if feed.channel.get_untracked() == channel {
                feed.refresh(self);
                feed.scroll.jump_to_end();
            }
        }
    }

    fn send_pending(self, item: &Pending) {
        self.send(Request::Send {
            nonce: item.nonce,
            channel: item.channel,
            body: item.body.clone(),
            reply: item.reply,
            files: item.files.clone(),
            sticker: item.sticker,
            thread: item.thread,
        });
        self.watch(item.nonce);
    }

    pub fn retry(self, nonce: u64) {
        let mut again = None;
        self.update_pending(nonce, |p| {
            p.failed = false;
            p.done = 0.0;
            // The reply that asked for failure would fail for ever.
            p.body = p.body.replace("/fail", "").trim().into();
            again = Some(p.clone());
        });
        if let Some(item) = again {
            self.send_pending(&item);
        }
    }

    pub fn discard(self, nonce: u64) {
        self.pending
            .update(|list| list.retain(|p| p.nonce != nonce));
        for feed in self.feeds.get_untracked() {
            feed.refresh(self);
        }
    }

    pub fn react(self, channel: ChannelId, seq: Seq, emoji: &str, on: bool) {
        self.send(Request::React {
            channel,
            seq,
            emoji: emoji.into(),
            on,
        });
    }

    pub fn delete(self, channel: ChannelId, seq: Seq) {
        self.send(Request::Delete { channel, seq });
    }

    pub fn begin_reply(self, feed: Feed, seq: Seq) {
        feed.mode.set(Mode::Reply(seq));
    }

    pub fn begin_edit(self, feed: Feed, seq: Seq) {
        let body = feed
            .data
            .with_untracked(|d| d.index_of(seq).ok().map(|at| d.messages[at].body.clone()));
        if let Some(body) = body {
            feed.mode.set(Mode::Edit(seq));
            feed.draft.set(decode(&body, |id| self.user_name(id)));
        }
    }

    pub fn cancel_mode(self, feed: Feed) {
        if let Mode::Edit(_) = feed.mode.get_untracked() {
            feed.draft.set(Document::default());
        }
        feed.mode.set(Mode::Write);
    }

    /// The newest message of the user in view, for editing with arrow up.
    pub fn last_own(self, feed: Feed) -> Option<Seq> {
        feed.data.with_untracked(|d| {
            d.messages
                .iter()
                .rev()
                .find(|m| m.author == ME)
                .map(|m| m.seq)
        })
    }

    pub fn attach(self, feed: Feed, upload: Upload, preview: Option<Image>) {
        let id = self.next_id();
        feed.files.update(|f| {
            if f.len() < 8 {
                f.push(PendingFile {
                    id,
                    upload,
                    preview,
                });
            }
        });
    }

    pub fn open_thread(self, channel: ChannelId, root: Seq) {
        let parent = self
            .main
            .data
            .with_untracked(|d| d.index_of(root).ok().map(|at| d.messages[at].clone()));
        batch(|| {
            self.thread.set(Some((channel, root)));
            self.replies.set(parent.into_iter().collect());
        });
        self.send(Request::Thread { channel, root });
    }

    pub fn toggle_mute(self, channel: ChannelId) {
        self.muted.update(|m| {
            if !m.remove(&channel) {
                m.insert(channel);
            }
        });
    }

    pub fn toggle_category(self, id: u32) {
        self.collapsed.update(|c| {
            if !c.remove(&id) {
                c.insert(id);
            }
        });
    }

    /// Moves a category of a community above another one, or to the end.
    pub fn move_category(self, community: CommunityId, category: u32, before: Option<u32>) {
        self.communities.update(|list| {
            if let Some(c) = list.iter_mut().find(|c| c.id == community) {
                let c = Rc::make_mut(c);
                if let Some(from) = c.categories.iter().position(|k| k.id == category) {
                    let item = c.categories.remove(from);
                    let at = before.and_then(|b| c.categories.iter().position(|k| k.id == b));
                    c.categories.insert(at.unwrap_or(c.categories.len()), item);
                }
            }
        });
    }

    /// Moves a channel to where a row of the channel list is.
    pub fn move_channel(self, community: CommunityId, channel: ChannelId, before: Before) {
        self.communities.update(|list| {
            let Some(c) = list.iter_mut().find(|c| c.id == community) else {
                return;
            };
            let c = Rc::make_mut(c);
            for k in &mut c.categories {
                k.channels.retain(|&id| id != channel);
            }
            // The category and the place in it; above a heading is the end of
            // the one before.
            let found = match before {
                Before::Channel(other) => {
                    c.categories.iter().enumerate().find_map(|(at, k)| {
                        Some((at, k.channels.iter().position(|&id| id == other)?))
                    })
                }
                Before::Category(next) => c
                    .categories
                    .iter()
                    .position(|k| k.id == next)
                    .and_then(|at| at.checked_sub(1))
                    .map(|at| (at, usize::MAX)),
                Before::End => c.categories.len().checked_sub(1).map(|at| (at, usize::MAX)),
            };
            if let Some((at, to)) = found {
                let channels = &mut c.categories[at].channels;
                channels.insert(to.min(channels.len()), channel);
            }
        });
    }

    pub fn join_voice(self, channel: Option<ChannelId>) {
        self.call.set(channel);
        self.send(Request::Voice(channel));
    }
}

/// What a moved channel is put above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    Channel(ChannelId),
    Category(u32),
    End,
}

/// The draft as the service stores it: mentions as `<@id>`, the rest as typed.
pub fn encode(draft: &Document) -> String {
    let mut out = String::new();
    for piece in draft.pieces() {
        match piece {
            mara::widgets::Piece::Text(text) => out.push_str(text),
            mara::widgets::Piece::Object(object) if object.kind == crate::markup::PERSON => {
                out.push_str(&format!("<@{}>", object.id));
            }
            mara::widgets::Piece::Object(object) => out.push_str(&object.text),
        }
    }
    out
}

/// The other way round, for editing a sent message.
pub fn decode(body: &str, name: impl Fn(crate::server::UserId) -> Arc<str>) -> Document {
    let mut document = Document::default();
    let mut rest = body;
    while let Some(at) = rest.find("<@") {
        let Some(end) = rest[at..].find('>') else {
            break;
        };
        match rest[at + 2..at + end].parse::<u32>() {
            Ok(id) => {
                document.push_str(&rest[..at]);
                document.push_object(TextObject::new(
                    crate::markup::PERSON,
                    u64::from(id),
                    format!("@{}", name(id)),
                ));
            }
            Err(_) => document.push_str(&rest[..at + end + 1]),
        }
        rest = &rest[at + end + 1..];
    }
    document.push_str(rest);
    document
}
