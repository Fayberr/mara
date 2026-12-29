//! The service: answers requests after a delay, makes up traffic, and now and
//! then loses the connection.

use super::history::{self, EPOCH_NOW, History};
use super::rng::Rng;
use super::world::{self, FIRST_DIRECT, ME, World};
use super::{
    Attachment, Badge, Channel, ChannelId, ChannelKind, Community, CommunityId, Event, Message,
    Quote, Request, Snapshot, Status, User, UserId,
};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub seed: u64,
    /// Other people write, type, react and come and go.
    pub traffic: bool,
    /// The connection drops now and then.
    pub drops: bool,
    /// Shortest and longest delay of an answer in milliseconds.
    pub latency: (u64, u64),
    /// How many sends in a hundred fail.
    pub fail: u64,
    /// Average time between two messages of the made-up traffic.
    pub pace: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            seed: 7,
            traffic: true,
            drops: true,
            latency: (30, 220),
            fail: 4,
            pace: 2500,
        }
    }
}

struct Due {
    at: u64,
    order: u64,
    event: Event,
}

impl PartialEq for Due {
    fn eq(&self, other: &Self) -> bool {
        (self.at, self.order) == (other.at, other.order)
    }
}
impl Eq for Due {}
impl PartialOrd for Due {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Due {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.at, self.order).cmp(&(other.at, other.order))
    }
}

/// A made-up message somebody is typing.
pub(super) struct Planned {
    pub at: u64,
    pub channel: ChannelId,
    pub author: UserId,
}

pub struct Core {
    pub(super) cfg: Config,
    pub(super) world: World,
    pub(super) history: History,
    pub(super) rng: Rng,
    queue: BinaryHeap<Reverse<Due>>,
    order: u64,
    /// False while the line is down.
    up: bool,
    unplugged: bool,
    pub(super) look: Option<ChannelId>,
    pub(super) badges: HashMap<ChannelId, Badge>,
    pub(super) statuses: HashMap<UserId, Status>,
    pub(super) planned: Vec<Planned>,
    pub(super) next_talk: u64,
    pub(super) next_presence: u64,
    next_drop: u64,
    up_again: u64,
    voice: HashMap<ChannelId, Vec<UserId>>,
    now: u64,
}

impl Core {
    pub fn new(cfg: Config) -> Core {
        let world = World::new(cfg.seed);
        let history = History::new(&world);
        let badges = world
            .channels
            .iter()
            .map(|c| (c.id, history.first_badge(&world, c.id)))
            .collect();
        let mut rng = Rng::of(cfg.seed, 11, 0);
        let voice = world
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Voice)
            .filter_map(|c| {
                let busy = rng.chance(30) || c.community == Some(world::BIG_COMMUNITY);
                let speakers = world.speakers(c);
                busy.then(|| {
                    let users = (0..rng.range(1, 3))
                        .map(|_| speakers.nth(rng.below(400) as u32 * 3).max(1))
                        .collect();
                    (c.id, users)
                })
            })
            .collect();
        Core {
            cfg,
            history,
            rng,
            queue: BinaryHeap::new(),
            order: 0,
            up: true,
            unplugged: false,
            look: None,
            badges,
            statuses: HashMap::new(),
            planned: Vec::new(),
            next_talk: cfg.pace,
            next_presence: 9000,
            next_drop: 150_000,
            up_again: 0,
            voice,
            world,
            now: 0,
        }
    }

    pub(super) fn user(&self, id: UserId) -> User {
        let mut user = world::user(self.cfg.seed, id);
        if let Some(&status) = self.statuses.get(&id) {
            user.status = status;
        }
        user
    }

    /// Minutes since the world began, at `now` milliseconds into the run.
    pub(super) fn minute(&self, now: u64) -> u32 {
        EPOCH_NOW + (now / 60_000) as u32
    }

    pub(super) fn post(&mut self, at: u64, event: Event) {
        self.order += 1;
        self.queue.push(Reverse(Due {
            at,
            order: self.order,
            event,
        }));
    }

    /// Answers arrive after a delay, so they may overtake each other.
    pub(super) fn reply(&mut self, now: u64, event: Event) {
        let (low, high) = self.cfg.latency;
        let at = now + self.rng.range(low, high.max(low));
        self.post(at, event);
    }

    pub(super) fn users_of<'a>(
        &self,
        messages: impl IntoIterator<Item = &'a Message>,
    ) -> Vec<User> {
        let mut ids = HashSet::new();
        for m in messages {
            ids.insert(m.author);
            if let Some(reply) = &m.reply {
                ids.insert(reply.author);
            }
            for mention in mentions(&m.body) {
                ids.insert(mention);
            }
        }
        ids.into_iter().map(|id| self.user(id)).collect()
    }

    /// Sends the people a set of messages needs just before them.
    fn reply_with_users(&mut self, now: u64, messages: &[Message], event: Event) {
        let users = self.users_of(messages);
        let (low, high) = self.cfg.latency;
        let at = now + self.rng.range(low, high.max(low));
        self.post(at, Event::Users(users));
        self.post(at, event);
    }

    pub(super) fn badge(&mut self, channel: ChannelId) -> Badge {
        *self.badges.entry(channel).or_default()
    }

    pub fn request(&mut self, request: Request, now: u64) {
        self.now = now;
        if let Request::Unplug(on) = request {
            self.unplugged = on;
            if on {
                self.drop_line(now, u64::MAX);
            } else {
                self.up_again = now + 800;
            }
            return;
        }
        // A request sent into a dead line is lost.
        if !self.up {
            return;
        }
        match request {
            Request::Unplug(_) => {}
            Request::Connect => self.connect(now),
            Request::Look(channel) => self.look = Some(channel),
            Request::History {
                channel,
                anchor,
                limit,
            } => {
                let (messages, older, newer) =
                    self.history
                        .page(&self.world, channel, anchor, limit.min(200));
                let event = Event::History {
                    channel,
                    anchor,
                    messages: messages.clone(),
                    older,
                    newer,
                };
                self.reply_with_users(now, &messages, event);
            }
            Request::Send {
                nonce,
                channel,
                body,
                reply,
                files,
                sticker,
                thread,
            } => {
                if body.contains("/fail") || self.rng.chance(self.cfg.fail) {
                    self.reply(now, Event::Failed { nonce });
                    return;
                }
                let mut message = history::plain(channel, 0, ME, self.minute(now), &body);
                message.sticker = sticker;
                message.reply = reply.and_then(|seq| {
                    let to = self.history.get(&self.world, channel, seq)?;
                    Some(Quote {
                        seq,
                        author: to.author,
                        snippet: snippet(&to.body),
                    })
                });
                message.attachments = files
                    .iter()
                    .map(|f| Attachment {
                        id: self.rng.next() | 1,
                        name: f.name.clone(),
                        bytes: f.bytes,
                        kind: f.kind,
                        width: f.width,
                        height: f.height,
                    })
                    .collect();
                let mut ready = now;
                if !files.is_empty() {
                    let total: u64 = files.iter().map(|f| f.bytes).sum();
                    let time = 700 + (total / 4000).min(4000);
                    for step in 1..10 {
                        let done = step as f32 / 10.0;
                        self.post(now + time * step / 10, Event::Progress { nonce, done });
                    }
                    ready = now + time;
                }
                let message = match thread {
                    Some(root) => self.history.push_reply(&self.world, root, message),
                    None => {
                        let message = self.history.push(message);
                        let badge = self.badges.entry(channel).or_default();
                        badge.end = message.seq + 1;
                        badge.read = badge.end;
                        message
                    }
                };
                if let Some(root) = thread
                    && let Some(root) = self.history.get(&self.world, channel, root)
                {
                    self.reply(ready, Event::Changed(root));
                }
                self.reply(
                    ready,
                    Event::Sent {
                        nonce,
                        message,
                        thread,
                    },
                );
            }
            Request::Edit { channel, seq, body } => {
                let changed = self.history.change(&self.world, channel, seq, |m| {
                    m.body = body;
                    m.edited = true;
                });
                if let Some(message) = changed {
                    self.reply(now, Event::Changed(message));
                }
            }
            Request::Delete { channel, seq } => {
                self.history.delete(channel, seq);
                self.reply(now, Event::Removed { channel, seq });
            }
            Request::React {
                channel,
                seq,
                emoji,
                on,
            } => {
                let changed = self.history.change(&self.world, channel, seq, |m| {
                    set_reaction(m, &emoji, on, true);
                });
                if let Some(message) = changed {
                    self.reply(now, Event::Changed(message));
                }
            }
            Request::Read { channel, upto } => {
                let badge = self.badges.entry(channel).or_default();
                badge.read = upto.min(badge.end).max(badge.read);
                // Only reading to the end says that every mention was seen.
                if badge.read >= badge.end {
                    badge.mentions = 0;
                }
                let badge = *badge;
                self.reply(now, Event::Badges(vec![(channel, badge)]));
            }
            Request::Roster(community) => {
                let mut members = self.world.roster(community);
                if !self.statuses.is_empty() {
                    members = members
                        .iter()
                        .cloned()
                        .map(|mut entry| {
                            if let Some(&status) = self.statuses.get(&entry.user.id) {
                                entry.user.status = status;
                            }
                            entry
                        })
                        .collect();
                }
                self.reply(now, Event::Roster { community, members });
            }
            Request::Thread { channel, root } => {
                let messages = self.history.thread(&self.world, channel, root);
                let event = Event::Thread {
                    channel,
                    root,
                    messages: messages.clone(),
                };
                self.reply_with_users(now, &messages, event);
            }
            Request::Search {
                ticket,
                query,
                community,
            } => {
                let channels: Vec<ChannelId> = self
                    .world
                    .channels
                    .iter()
                    .filter(|c| community.is_none() || c.community == community)
                    .map(|c| c.id)
                    .collect();
                let hits = self.history.search(&self.world, &query, &channels, 60);
                let messages: Vec<Message> = hits.iter().map(|h| h.message.clone()).collect();
                self.reply_with_users(now, &messages, Event::Found { ticket, hits });
            }
            Request::CreateChannel {
                community,
                category,
                name,
                voice,
            } => {
                let id = self
                    .world
                    .channels
                    .iter()
                    .map(|c| c.id)
                    .filter(|&c| c < FIRST_DIRECT)
                    .max();
                let channel = Channel {
                    id: id.map_or(0, |id| id + 1),
                    community: Some(community),
                    kind: if voice {
                        ChannelKind::Voice
                    } else {
                        ChannelKind::Text
                    },
                    name: name.into(),
                    topic: "".into(),
                    people: Vec::new(),
                };
                self.history.add_channel(channel.id);
                self.world.channels.push(channel.clone());
                self.reply(now, Event::ChannelAdded { channel, category });
            }
            Request::CreateCommunity(name) => self.create_community(now, name),
            Request::CreateInvite(community) => {
                let code: String = (0..8)
                    .map(|_| {
                        let letters = b"abcdefghjkmnpqrstuvwxyz23456789";
                        char::from(letters[self.rng.below(letters.len() as u64) as usize])
                    })
                    .collect();
                self.reply(
                    now,
                    Event::Invite {
                        community,
                        code: format!("alder.chat/{code}").into(),
                    },
                );
            }
            Request::Voice(channel) => self.join_voice(now, channel),
        }
    }

    fn create_community(&mut self, now: u64, name: String) {
        let id = self.world.communities.len() as CommunityId;
        let first = self
            .world
            .channels
            .iter()
            .map(|c| c.id)
            .filter(|&c| c < FIRST_DIRECT)
            .max()
            .map_or(0, |c| c + 1);
        let channels: Vec<Channel> = ["welcome", "general"]
            .iter()
            .enumerate()
            .map(|(i, name)| Channel {
                id: first + i as u32,
                community: Some(id),
                kind: ChannelKind::Text,
                name: (*name).into(),
                topic: "".into(),
                people: Vec::new(),
            })
            .collect();
        let initials: String = name
            .split(' ')
            .filter_map(|w| w.chars().next())
            .take(3)
            .collect();
        let community = Community {
            id,
            name: name.into(),
            initials: initials.into(),
            tint: (id % 8) as u8,
            members: 1,
            categories: vec![super::Category {
                id: 100_000 + u32::from(id),
                name: "Start here".into(),
                channels: channels.iter().map(|c| c.id).collect(),
            }],
        };
        for channel in &channels {
            self.history.add_channel(channel.id);
        }
        self.world.channels.extend(channels.clone());
        self.world.communities.push(community.clone());
        self.reply(
            now,
            Event::CommunityAdded {
                community,
                channels,
            },
        );
    }

    fn join_voice(&mut self, now: u64, channel: Option<ChannelId>) {
        let left: Vec<ChannelId> = self
            .voice
            .iter()
            .filter(|(_, users)| users.contains(&ME))
            .map(|(&c, _)| c)
            .collect();
        for c in left {
            if let Some(users) = self.voice.get_mut(&c) {
                users.retain(|&u| u != ME);
                let users = users.clone();
                self.reply(now, Event::Voice { channel: c, users });
            }
        }
        let Some(channel) = channel else {
            return;
        };
        let users = self.voice.entry(channel).or_default();
        users.push(ME);
        let users = users.clone();
        let who: Vec<User> = users.iter().map(|&u| self.user(u)).collect();
        self.reply(now, Event::Users(who));
        self.reply(now, Event::Voice { channel, users });
    }

    fn connect(&mut self, now: u64) {
        let badges: Vec<(ChannelId, Badge)> = self.badges.iter().map(|(&c, &b)| (c, b)).collect();
        let mut ids: HashSet<UserId> = self
            .world
            .channels
            .iter()
            .flat_map(|c| c.people.iter().copied())
            .collect();
        ids.extend(self.voice.values().flatten().copied());
        ids.insert(ME);
        let snapshot = Snapshot {
            me: self.user(ME),
            communities: self.world.communities.clone(),
            channels: self.world.channels.clone(),
            badges,
            users: ids.into_iter().map(|id| self.user(id)).collect(),
        };
        self.reply(now, Event::Ready(Box::new(snapshot)));
        let voice: Vec<(ChannelId, Vec<UserId>)> =
            self.voice.iter().map(|(&c, u)| (c, u.clone())).collect();
        for (channel, users) in voice {
            self.reply(now, Event::Voice { channel, users });
        }
    }

    fn drop_line(&mut self, now: u64, for_ms: u64) {
        if !self.up {
            return;
        }
        self.up = false;
        self.up_again = now.saturating_add(for_ms);
        // Whatever was on its way is gone, except the answers to sends, which
        // the service repeats once the line is back.
        let kept: Vec<Due> = std::mem::take(&mut self.queue)
            .into_iter()
            .map(|Reverse(due)| due)
            .filter(|due| matches!(due.event, Event::Sent { .. } | Event::Failed { .. }))
            .collect();
        self.planned.clear();
        self.post(now, Event::Connection(false));
        for due in kept {
            let at = self.up_again.saturating_add(100).max(due.at);
            self.post(at.min(u64::MAX - 1), due.event);
        }
    }

    /// What happens by itself up to `now`, and every answer that is due.
    pub fn poll(&mut self, now: u64) -> Vec<Event> {
        self.now = now;
        if !self.up && !self.unplugged && now >= self.up_again {
            self.up = true;
            self.post(now, Event::Connection(true));
            self.next_drop = now + self.rng.range(120_000, 220_000);
            self.next_talk = now + self.cfg.pace;
        }
        if self.up && self.cfg.traffic {
            self.talk(now);
        }
        if self.up && self.cfg.drops && now >= self.next_drop {
            let for_ms = self.rng.range(2500, 6000);
            self.drop_line(now, for_ms);
        }
        let mut out = Vec::new();
        while let Some(Reverse(due)) = self.queue.peek() {
            if due.at > now {
                break;
            }
            // While down, only the news of the drop gets through.
            if !self.up && !matches!(due.event, Event::Connection(_)) {
                break;
            }
            if let Some(Reverse(due)) = self.queue.pop() {
                out.push(due.event);
            }
        }
        out
    }

    /// When `poll` next has something to do.
    pub fn next_due(&self) -> Option<u64> {
        if !self.up {
            return (!self.unplugged).then_some(self.up_again);
        }
        let mut next = self.queue.peek().map(|Reverse(d)| d.at);
        let mut also = |at: u64| next = Some(next.map_or(at, |n| n.min(at)));
        if self.cfg.traffic {
            also(self.next_talk);
            also(self.next_presence);
            if let Some(at) = self.planned.iter().map(|p| p.at).min() {
                also(at);
            }
        }
        if self.cfg.drops {
            also(self.next_drop);
        }
        next
    }
}

pub(super) fn set_reaction(message: &mut Message, emoji: &str, on: bool, mine: bool) {
    let found = message.reactions.iter().position(|r| &*r.emoji == emoji);
    match found {
        Some(at) => {
            let r = &mut message.reactions[at];
            if mine && r.mine == on {
                return;
            }
            if on {
                r.count += 1;
                r.mine |= mine;
            } else {
                r.count = r.count.saturating_sub(1);
                r.mine &= !mine;
            }
            if r.count == 0 {
                message.reactions.remove(at);
            }
        }
        None if on => message.reactions.push(super::Reaction {
            emoji: Arc::from(emoji),
            count: 1,
            mine,
        }),
        None => {}
    }
}

/// The ids mentioned in a body as `<@id>`.
pub fn mentions(body: &str) -> impl Iterator<Item = UserId> + '_ {
    body.match_indices("<@").filter_map(|(at, _)| {
        let rest = &body[at + 2..];
        rest[..rest.find('>')?].parse().ok()
    })
}

fn snippet(body: &str) -> Arc<str> {
    let line = body
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Attachment");
    let cut: String = line.chars().take(90).collect();
    cut.into()
}
