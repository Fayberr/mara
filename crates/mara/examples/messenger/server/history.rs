//! Messages. They are made up on demand from the seed, so a channel with
//! 200,000 of them costs nothing until somebody looks. Only what changed is
//! stored.

use super::rng::Rng;
use super::text;
use super::world::{BIG_CHANNEL, FIRST_DIRECT, HISTORY_IN_BIG, ME, World};
use super::{
    Attachment, Badge, ChannelId, ChannelKind, FileKind, Hit, Message, MessageKind, Quote,
    Reaction, Seq, ThreadInfo, UserId,
};
use std::collections::HashMap;
use std::sync::Arc;

/// "Now" at the start of a run, in minutes since the world began.
pub const EPOCH_NOW: u32 = 1_051_200;

pub struct History {
    lengths: HashMap<ChannelId, u32>,
    /// `None` marks a deleted message.
    changed: HashMap<(ChannelId, Seq), Option<Message>>,
    appended: HashMap<ChannelId, Vec<Message>>,
    threads: HashMap<(ChannelId, Seq), Vec<Message>>,
}

fn base_length(world: &World, channel: ChannelId) -> u32 {
    if channel == BIG_CHANNEL {
        return HISTORY_IN_BIG;
    }
    let mut rng = Rng::of(world.seed, 4, u64::from(channel));
    match world.channel(channel).map(|c| c.kind) {
        Some(ChannelKind::Voice) | None => 0,
        Some(ChannelKind::Direct | ChannelKind::Group) => rng.range(12, 700) as u32,
        Some(ChannelKind::News) => rng.range(8, 60) as u32,
        Some(ChannelKind::Text) => rng.range(40, 900) as u32,
    }
}

/// Minutes between two messages of a channel.
fn gap(channel: ChannelId) -> u32 {
    if channel == BIG_CHANNEL {
        5
    } else if channel >= FIRST_DIRECT {
        53
    } else {
        41
    }
}

impl History {
    pub fn new(world: &World) -> History {
        History {
            lengths: world
                .channels
                .iter()
                .map(|c| (c.id, base_length(world, c.id)))
                .collect(),
            changed: HashMap::new(),
            appended: HashMap::new(),
            threads: HashMap::new(),
        }
    }

    pub fn add_channel(&mut self, channel: ChannelId) {
        self.lengths.insert(channel, 0);
    }

    fn base(&self, channel: ChannelId) -> u32 {
        self.lengths.get(&channel).copied().unwrap_or(0)
    }

    pub fn end(&self, channel: ChannelId) -> Seq {
        self.base(channel) + self.appended.get(&channel).map_or(0, |a| a.len() as u32)
    }

    pub fn get(&self, world: &World, channel: ChannelId, seq: Seq) -> Option<Message> {
        if let Some(changed) = self.changed.get(&(channel, seq)) {
            return changed.clone();
        }
        let base = self.base(channel);
        if seq < base {
            Some(self.make(world, channel, seq, base))
        } else {
            self.appended
                .get(&channel)?
                .get((seq - base) as usize)
                .cloned()
        }
    }

    /// Changes a message. Returns it as it is now.
    pub fn change(
        &mut self,
        world: &World,
        channel: ChannelId,
        seq: Seq,
        with: impl FnOnce(&mut Message),
    ) -> Option<Message> {
        let mut message = self.get(world, channel, seq)?;
        with(&mut message);
        self.changed.insert((channel, seq), Some(message.clone()));
        Some(message)
    }

    pub fn delete(&mut self, channel: ChannelId, seq: Seq) {
        self.changed.insert((channel, seq), None);
    }

    /// Stores a new message and gives it its number.
    pub fn push(&mut self, mut message: Message) -> Message {
        message.seq = self.end(message.channel);
        self.appended
            .entry(message.channel)
            .or_default()
            .push(message.clone());
        message
    }

    /// Stores a reply in the thread under `root`.
    pub fn push_reply(&mut self, world: &World, root: Seq, mut message: Message) -> Message {
        let channel = message.channel;
        let mut replies = self.thread(world, channel, root);
        message.seq = replies.last().map_or(0, |m| m.seq + 1);
        replies.push(message.clone());
        let (count, last) = (replies.len() as u32, message.at);
        self.threads.insert((channel, root), replies);
        self.change(world, channel, root, |m| {
            m.thread = Some(ThreadInfo {
                replies: count,
                last,
            });
        });
        message
    }

    pub fn thread(&self, world: &World, channel: ChannelId, root: Seq) -> Vec<Message> {
        if let Some(replies) = self.threads.get(&(channel, root)) {
            return replies.clone();
        }
        let Some(info) = self.get(world, channel, root).and_then(|m| m.thread) else {
            return Vec::new();
        };
        let mut rng = Rng::of(world.seed, 9, (u64::from(channel) << 32) | u64::from(root));
        (0..info.replies)
            .map(|i| {
                let author = self.author(world, channel, root + i * 3 + 7);
                let body = text::SENTENCES[rng.below(text::SENTENCES.len() as u64) as usize];
                plain(
                    channel,
                    i,
                    author,
                    info.last.saturating_sub((info.replies - 1 - i) * 3),
                    body,
                )
            })
            .collect()
    }

    /// A page of history and whether there is more on either side.
    pub fn page(
        &self,
        world: &World,
        channel: ChannelId,
        anchor: super::Anchor,
        limit: u32,
    ) -> (Vec<Message>, bool, bool) {
        let end = self.end(channel);
        let (from, to) = match anchor {
            super::Anchor::Latest => (end.saturating_sub(limit), end),
            super::Anchor::Before(seq) => (seq.saturating_sub(limit), seq.min(end)),
            super::Anchor::After(seq) => {
                let from = seq.saturating_add(1).min(end);
                (from, from.saturating_add(limit).min(end))
            }
            super::Anchor::Around(seq) => {
                let from = seq.saturating_sub(limit / 2);
                (from, from.saturating_add(limit).min(end))
            }
        };
        let messages = (from..to)
            .filter_map(|seq| self.get(world, channel, seq))
            .collect();
        (messages, from > 0, to < end)
    }

    fn author(&self, world: &World, channel: ChannelId, seq: Seq) -> UserId {
        let Some(info) = world.channel(channel) else {
            return ME;
        };
        let mut block = Rng::of(
            world.seed,
            5,
            (u64::from(channel) << 32) | u64::from(seq / 4),
        );
        let mut own = Rng::of(world.seed, 6, (u64::from(channel) << 32) | u64::from(seq));
        // Mostly the person who started the run, sometimes an interjection.
        let rng = if own.chance(22) { &mut own } else { &mut block };
        if info.community.is_none() {
            return match rng.below(info.people.len() as u64 + 1) {
                0 => ME,
                n => info.people[n as usize - 1],
            };
        }
        if rng.chance(3) {
            return ME;
        }
        let speakers = world.speakers(info);
        // A few hundred people do most of the talking.
        let active = speakers.count().min(400);
        speakers.nth(rng.below(u64::from(active.max(1))) as u32 * 3)
    }

    /// The message at `seq` of a channel that started with `base` messages.
    fn make(&self, world: &World, channel: ChannelId, seq: Seq, base: u32) -> Message {
        let mut rng = Rng::of(world.seed, 7, (u64::from(channel) << 32) | u64::from(seq));
        let gap = gap(channel);
        let at = EPOCH_NOW
            .saturating_sub((base - seq) * gap)
            .saturating_add(rng.below(u64::from(gap)) as u32);
        let author = self.author(world, channel, seq);
        let mut m = plain(channel, seq, author, at, "");
        if channel == BIG_CHANNEL && seq + 1 == base {
            // The newest message greets whoever opens the app.
            m.body = "Morning all. The kiln is free from ten, sign up on the board. :kiln:".into();
            m.reactions = vec![reaction("👍", 4, false), reaction(":spark:", 2, true)];
            return m;
        }
        let sentence = |rng: &mut Rng| *rng.pick(&text::SENTENCES);
        let kind = rng.below(1000);
        let direct = channel >= FIRST_DIRECT;
        let body = match kind {
            0..8 if !direct => {
                m.kind = MessageKind::Joined;
                String::new()
            }
            8..11 if !direct => {
                m.kind = MessageKind::Pinned;
                String::new()
            }
            11..30 => format!(
                "{}\n```\n{}\n```",
                sentence(&mut rng),
                rng.pick(&text::CODE)
            ),
            30..45 => format!("{} ||{}||", sentence(&mut rng), rng.pick(&text::SPOILERS)),
            45..68 => {
                let link = rng.pick(&text::LINKS).0;
                format!("{} {link}", sentence(&mut rng))
            }
            68..98 => {
                let count = match rng.below(10) {
                    0..6 => 1,
                    6..8 => 2,
                    8 => 3,
                    _ => 4,
                };
                for i in 0..count {
                    let wide = rng.chance(70);
                    m.attachments.push(Attachment {
                        id: rng.next() | 1,
                        name: (*rng.pick(&text::PICTURES)).into(),
                        bytes: rng.range(120_000, 4_000_000),
                        kind: FileKind::Image,
                        width: if wide { 1280 } else { 900 },
                        height: if wide { 820 + i as u16 * 20 } else { 1200 },
                    });
                }
                if rng.chance(60) {
                    sentence(&mut rng).to_owned()
                } else {
                    String::new()
                }
            }
            98..106 => {
                m.attachments.push(Attachment {
                    id: rng.below(6) + 1,
                    name: "loop.gif".into(),
                    bytes: 640_000,
                    kind: FileKind::Animation,
                    width: 240,
                    height: 160,
                });
                String::new()
            }
            106..118 => {
                m.attachments.push(Attachment {
                    id: rng.next() | 1,
                    name: (*rng.pick(&text::FILES)).into(),
                    bytes: rng.range(4_000, 24_000_000),
                    kind: FileKind::File,
                    width: 0,
                    height: 0,
                });
                sentence(&mut rng).to_owned()
            }
            118..138 => {
                m.sticker = Some(rng.below(12) as u8);
                String::new()
            }
            138..205 => {
                let other =
                    self.author(world, channel, seq.saturating_sub(rng.range(4, 90) as u32));
                if other == author {
                    sentence(&mut rng).to_owned()
                } else {
                    format!("<@{other}> {}", sentence(&mut rng))
                }
            }
            205..290 => format!("{} {}", sentence(&mut rng), rng.pick(&text::CUSTOM)),
            290..310 => format!(
                "**Plan for the open night**\n- {}\n- {}\n- *{}*\n\n{} {}",
                sentence(&mut rng),
                sentence(&mut rng),
                sentence(&mut rng),
                sentence(&mut rng),
                sentence(&mut rng)
            ),
            310..318 => format!("Set it with `--draft` first. {}", sentence(&mut rng)),
            _ => {
                let mut body = sentence(&mut rng).to_owned();
                for _ in 0..rng.below(3) {
                    body.push(' ');
                    body.push_str(sentence(&mut rng));
                }
                body
            }
        };
        m.body = body.into();
        if m.kind != MessageKind::Normal {
            return m;
        }
        if seq > 40 && rng.chance(6) {
            let to = seq - rng.range(1, 30) as u32;
            let author = self.author(world, channel, to);
            m.reply = Some(Quote {
                seq: to,
                author,
                snippet: (*rng.pick(&text::SENTENCES)).into(),
            });
        }
        if rng.chance(9) {
            let first = rng.below(12) as usize;
            for i in 0..rng.range(1, 3) as usize {
                let at = (first + i) % 12;
                let emoji = if at < 6 {
                    text::REACTIONS[at]
                } else {
                    text::CUSTOM[at - 6]
                };
                m.reactions
                    .push(reaction(emoji, rng.range(1, 9) as u32, rng.chance(10)));
            }
        }
        m.edited = rng.chance(4);
        if rng.below(1000) < 8 {
            m.thread = Some(ThreadInfo {
                replies: rng.range(1, 30) as u32,
                last: at + 30,
            });
        }
        m
    }

    /// Where a channel starts out unread, and how often it mentions the user.
    pub fn first_badge(&self, world: &World, channel: ChannelId) -> Badge {
        let end = self.end(channel);
        let mut rng = Rng::of(world.seed, 8, u64::from(channel));
        // Few enough to open at the end, with the unread mark in view.
        let unread = if channel == BIG_CHANNEL {
            6
        } else if rng.chance(22) {
            rng.range(1, 40) as u32
        } else {
            0
        };
        let unread = unread.min(end);
        let direct = channel >= FIRST_DIRECT;
        let mentions = if unread > 0 && (direct || rng.chance(20)) {
            if direct {
                unread.min(9) as u16
            } else {
                rng.range(1, 3) as u16
            }
        } else {
            0
        };
        Badge {
            end,
            read: end - unread,
            mentions,
        }
    }

    /// Newest matches first. A real service would have an index; this one scans.
    pub fn search(
        &self,
        world: &World,
        query: &str,
        channels: &[ChannelId],
        most: usize,
    ) -> Vec<Hit> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for &channel in channels {
            let mut found = 0;
            let end = self.end(channel);
            // The recent past of the busy channel is enough to find things in.
            let start = end.saturating_sub(30_000);
            for seq in (start..end).rev() {
                let Some(message) = self.get(world, channel, seq) else {
                    continue;
                };
                let body = message.body.to_lowercase();
                if words.iter().all(|w| body.contains(w)) {
                    hits.push(Hit { message, score: 1 });
                    found += 1;
                    if found == most {
                        break;
                    }
                }
            }
        }
        hits.sort_by_key(|h| std::cmp::Reverse(h.message.at));
        hits.truncate(most);
        hits
    }
}

fn reaction(emoji: &str, count: u32, mine: bool) -> Reaction {
    Reaction {
        emoji: Arc::from(emoji),
        count,
        mine,
    }
}

/// A message with nothing but its text.
pub fn plain(channel: ChannelId, seq: Seq, author: UserId, at: u32, body: &str) -> Message {
    Message {
        channel,
        seq,
        author,
        at,
        kind: MessageKind::Normal,
        body: body.into(),
        reply: None,
        edited: false,
        reactions: Vec::new(),
        attachments: Vec::new(),
        sticker: None,
        thread: None,
    }
}
