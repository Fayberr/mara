//! A simulated chat service that runs in the same process, on its own thread.
//!
//! The app talks to it the way it would talk to a real server: it sends
//! [`Request`]s and receives [`Event`]s, some time later, possibly out of order,
//! and sometimes not at all while the connection is down. Everything it makes up
//! comes from one seed, so two runs show the same world.

mod core;
mod history;
mod link;
mod rng;
mod text;
mod traffic;
mod world;

pub use self::core::{Config, Core};
#[cfg(test)]
pub use link::LocalLink;
pub use link::{Link, ThreadLink};
pub use text::LINKS;
pub use world::{BIG_CHANNEL, BIG_COMMUNITY, ME};

use std::sync::Arc;

pub type UserId = u32;
pub type CommunityId = u16;
pub type ChannelId = u32;
/// The position of a message in its channel. Never reused.
pub type Seq = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Offline,
    Online,
    Away,
    Busy,
}

/// What the server knows about a person, sent along when the app may need it.
#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: UserId,
    pub name: Arc<str>,
    pub handle: Arc<str>,
    /// Index into the avatar colors.
    pub tint: u8,
    pub status: Status,
}

/// One person in a community's member list.
#[derive(Clone, Debug, PartialEq)]
pub struct RosterEntry {
    pub user: User,
    /// 0 is the highest, see [`ROLES`].
    pub role: u8,
}

pub const ROLES: [&str; 4] = ["Stewards", "Guides", "Regulars", "Members"];

#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub id: u32,
    pub name: Arc<str>,
    pub channels: Vec<ChannelId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Community {
    pub id: CommunityId,
    pub name: Arc<str>,
    pub initials: Arc<str>,
    pub tint: u8,
    pub members: u32,
    pub categories: Vec<Category>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    Text,
    News,
    Voice,
    Direct,
    Group,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub id: ChannelId,
    pub community: Option<CommunityId>,
    pub kind: ChannelKind,
    pub name: Arc<str>,
    pub topic: Arc<str>,
    /// The other people of a direct message or group.
    pub people: Vec<UserId>,
}

/// How far behind the user is in one channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Badge {
    /// The sequence number of the newest message, plus one.
    pub end: Seq,
    /// The first message the user has not seen, if any.
    pub read: Seq,
    pub mentions: u16,
}

impl Badge {
    pub fn unread(self) -> u32 {
        self.end.saturating_sub(self.read)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Image,
    /// An animated GIF.
    Animation,
    File,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// Seeds the picture the app draws for it.
    pub id: u64,
    pub name: Arc<str>,
    pub bytes: u64,
    pub kind: FileKind,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    /// A Unicode emoji or `:name:` of a custom one.
    pub emoji: Arc<str>,
    pub count: u32,
    pub mine: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    Normal,
    /// Someone joined the community.
    Joined,
    /// Someone pinned a message.
    Pinned,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub seq: Seq,
    pub author: UserId,
    pub snippet: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadInfo {
    pub replies: u32,
    /// Minutes since the world began.
    pub last: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub channel: ChannelId,
    pub seq: Seq,
    pub author: UserId,
    /// Minutes since the world began.
    pub at: u32,
    pub kind: MessageKind,
    /// Markdown-like text with `<@id>` mentions and `:name:` custom emoji.
    pub body: Arc<str>,
    pub reply: Option<Quote>,
    pub edited: bool,
    pub reactions: Vec<Reaction>,
    pub attachments: Vec<Attachment>,
    pub sticker: Option<u8>,
    pub thread: Option<ThreadInfo>,
}

/// Where a page of history starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Latest,
    Before(Seq),
    After(Seq),
    Around(Seq),
}

/// A file the user attached to a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Upload {
    pub name: Arc<str>,
    pub bytes: u64,
    pub kind: FileKind,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug)]
pub enum Request {
    Connect,
    /// The channel on screen, so that the service sends its news first.
    Look(ChannelId),
    History {
        channel: ChannelId,
        anchor: Anchor,
        limit: u32,
    },
    Send {
        nonce: u64,
        channel: ChannelId,
        body: Arc<str>,
        reply: Option<Seq>,
        files: Vec<Upload>,
        sticker: Option<u8>,
        /// Set for a reply inside a thread.
        thread: Option<Seq>,
    },
    Edit {
        channel: ChannelId,
        seq: Seq,
        body: Arc<str>,
    },
    Delete {
        channel: ChannelId,
        seq: Seq,
    },
    React {
        channel: ChannelId,
        seq: Seq,
        emoji: Arc<str>,
        on: bool,
    },
    Read {
        channel: ChannelId,
        upto: Seq,
    },
    Roster(CommunityId),
    Thread {
        channel: ChannelId,
        root: Seq,
    },
    Search {
        ticket: u64,
        query: String,
        community: Option<CommunityId>,
    },
    CreateChannel {
        community: CommunityId,
        category: u32,
        name: String,
        voice: bool,
    },
    CreateCommunity(String),
    CreateInvite(CommunityId),
    /// Join a voice channel, or leave with `None`.
    Voice(Option<ChannelId>),
    /// Pretend the network went away, or came back.
    Unplug(bool),
}

/// Everything the app needs to draw its first screen.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub me: User,
    pub communities: Vec<Community>,
    pub channels: Vec<Channel>,
    pub badges: Vec<(ChannelId, Badge)>,
    pub users: Vec<User>,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub message: Message,
    pub score: u32,
}

#[derive(Clone, Debug)]
pub enum Event {
    Ready(Box<Snapshot>),
    /// People mentioned by the events around it.
    Users(Vec<User>),
    History {
        channel: ChannelId,
        anchor: Anchor,
        messages: Vec<Message>,
        older: bool,
        newer: bool,
    },
    Arrived {
        message: Message,
        /// Set for a reply in a thread; the message is not part of the channel.
        thread: Option<Seq>,
    },
    Changed(Message),
    Removed {
        channel: ChannelId,
        seq: Seq,
    },
    Sent {
        nonce: u64,
        message: Message,
        thread: Option<Seq>,
    },
    Failed {
        nonce: u64,
    },
    Progress {
        nonce: u64,
        done: f32,
    },
    Typing {
        channel: ChannelId,
        user: UserId,
    },
    Presence(Vec<(UserId, Status)>),
    Badges(Vec<(ChannelId, Badge)>),
    Roster {
        community: CommunityId,
        members: Arc<[RosterEntry]>,
    },
    Thread {
        channel: ChannelId,
        root: Seq,
        messages: Vec<Message>,
    },
    Found {
        ticket: u64,
        hits: Vec<Hit>,
    },
    ChannelAdded {
        channel: Channel,
        category: u32,
    },
    CommunityAdded {
        community: Community,
        channels: Vec<Channel>,
    },
    Invite {
        community: CommunityId,
        code: Arc<str>,
    },
    /// Who is in a voice channel.
    Voice {
        channel: ChannelId,
        users: Vec<UserId>,
    },
    Connection(bool),
}

/// A message as the service would send it, for measuring.
#[cfg(test)]
pub fn test_message(channel: ChannelId, seq: Seq) -> Message {
    let at = history::EPOCH_NOW + seq % 1000;
    history::plain(
        channel,
        seq,
        3,
        at,
        "A new note from the bench, nothing urgent.",
    )
}
