//! What the app knows. Every field is a signal, so [`Client`] is `Copy` and can
//! be handed to any view or handler. Events from the service come in through
//! [`Client::apply`]; views only read.

mod actions;
pub use actions::Before;
mod apply;
mod feed;

#[cfg(test)]
pub use feed::MOST;
pub use feed::{Data, Feed, Mode, Row, RowKey, day_of};

use crate::server::{
    Badge, Channel, ChannelId, Community, CommunityId, Hit, Link, Message, Request, RosterEntry,
    Seq, Status, Upload, User, UserId,
};
use crate::theme::{Accent, Density};
use mara::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Which community, or the direct messages, the sidebar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Community(CommunityId),
    Directs,
}

/// A message that has not arrived back from the service yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub nonce: u64,
    pub channel: ChannelId,
    pub thread: Option<Seq>,
    pub body: Arc<str>,
    pub reply: Option<Seq>,
    pub files: Vec<Upload>,
    pub sticker: Option<u8>,
    pub failed: bool,
    /// Upload progress from 0 to 1, when there are files.
    pub done: f32,
}

/// A file picked for the next message.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingFile {
    pub id: u64,
    pub upload: Upload,
    pub preview: Option<Image>,
}

/// Something the user should hear about.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub channel: ChannelId,
    pub seq: Seq,
    pub title: Arc<str>,
    pub body: Arc<str>,
}

/// The people of one community, sorted for the member list.
#[derive(Clone, Debug, PartialEq)]
pub struct Roster {
    pub community: CommunityId,
    pub members: Arc<[RosterEntry]>,
}

/// The user's choices.
#[derive(Clone, Copy)]
pub struct Settings {
    pub dark: Signal<bool>,
    pub accent: Signal<Accent>,
    pub density: Signal<Density>,
    pub zoom: Signal<f32>,
    pub desktop_notices: Signal<bool>,
    pub in_app_notices: Signal<bool>,
    pub mention_only: Signal<bool>,
    pub sounds: Signal<bool>,
    pub show_members: Signal<bool>,
    /// `None` follows the system.
    pub reduce_motion: Signal<Option<bool>>,
    pub use_24h: Signal<bool>,
}

impl Settings {
    fn new(cx: Scope, dark: bool) -> Settings {
        Settings {
            dark: cx.signal(dark),
            accent: cx.signal(Accent::Clay),
            density: cx.signal(Density::Cozy),
            zoom: cx.signal(1.0),
            desktop_notices: cx.signal(true),
            in_app_notices: cx.signal(true),
            mention_only: cx.signal(true),
            sounds: cx.signal(false),
            show_members: cx.signal(true),
            reduce_motion: cx.signal(None),
            use_24h: cx.signal(true),
        }
    }
}

type SharedLink = Rc<dyn Link>;
pub type Users = HashMap<UserId, Rc<User>>;

#[derive(Clone, Copy)]
pub struct Client {
    pub cx: Scope,
    link: Signal<Connection>,
    pub connected: Signal<bool>,
    pub ready: Signal<bool>,
    pub me: Signal<Option<Rc<User>>>,
    pub communities: Signal<Vec<Rc<Community>>>,
    pub channels: Signal<HashMap<ChannelId, Rc<Channel>>>,
    pub place: Signal<Place>,
    /// The channel last looked at in each place.
    last_in: Signal<HashMap<Place, ChannelId>>,
    pub badges: Signal<HashMap<ChannelId, Badge>>,
    pub muted: Signal<HashSet<ChannelId>>,
    pub collapsed: Signal<HashSet<u32>>,
    pub users: Signal<Users>,
    /// Counts presence changes, for views that show a status.
    pub presence: Signal<u64>,
    pub feeds: Signal<Vec<Feed>>,
    pub main: Feed,
    pub pending: Signal<Vec<Rc<Pending>>>,
    pub typing: Signal<Vec<(ChannelId, UserId, u64)>>,
    pub roster: Signal<Option<Roster>>,
    pub thread: Signal<Option<(ChannelId, Seq)>>,
    pub replies: Signal<Vec<Rc<Message>>>,
    pub found: Signal<Option<(u64, Vec<Hit>)>>,
    pub invite: Signal<Option<Arc<str>>>,
    pub voice: Signal<HashMap<ChannelId, Vec<UserId>>>,
    pub call: Signal<Option<ChannelId>>,
    pub mic_muted: Signal<bool>,
    pub deafened: Signal<bool>,
    pub notice: Signal<Option<Notice>>,
    pub settings: Settings,
    drafts: Signal<HashMap<ChannelId, Document>>,
    /// Where reading stopped in channels that were left before their end.
    stopped: Signal<HashMap<ChannelId, RowsInView<RowKey>>>,
    cache: Signal<Vec<(ChannelId, Data)>>,
    serial: Signal<u64>,
    /// Whether the window has the keyboard, which decides what counts as read.
    pub window_focused: Signal<bool>,
}

#[derive(Clone)]
struct Connection(SharedLink);

impl Client {
    pub fn new(cx: Scope, link: SharedLink, dark: bool) -> Client {
        let main = Feed::new(cx, ChannelId::MAX);
        let client = Client {
            cx,
            link: cx.signal(Connection(link)),
            connected: cx.signal(true),
            ready: cx.signal(false),
            me: cx.signal(None),
            communities: cx.signal(Vec::new()),
            channels: cx.signal(HashMap::new()),
            place: cx.signal(Place::Community(crate::server::BIG_COMMUNITY)),
            last_in: cx.signal(HashMap::new()),
            badges: cx.signal(HashMap::new()),
            muted: cx.signal(HashSet::new()),
            collapsed: cx.signal(HashSet::new()),
            users: cx.signal(HashMap::new()),
            presence: cx.signal(0),
            feeds: cx.signal(vec![main]),
            main,
            pending: cx.signal(Vec::new()),
            typing: cx.signal(Vec::new()),
            roster: cx.signal(None),
            thread: cx.signal(None),
            replies: cx.signal(Vec::new()),
            found: cx.signal(None),
            invite: cx.signal(None),
            voice: cx.signal(HashMap::new()),
            call: cx.signal(None),
            mic_muted: cx.signal(false),
            deafened: cx.signal(false),
            notice: cx.signal(None),
            settings: Settings::new(cx, dark),
            drafts: cx.signal(HashMap::new()),
            stopped: cx.signal(HashMap::new()),
            cache: cx.signal(Vec::new()),
            serial: cx.signal(1),
            window_focused: cx.signal(true),
        };
        client.send(Request::Connect);
        client
    }

    pub fn send(self, request: Request) {
        self.link.with_untracked(|link| link.0.send(request));
    }

    pub fn next_id(self) -> u64 {
        let id = self.serial.get_untracked();
        self.serial.set(id + 1);
        id
    }

    pub fn user(self, id: UserId) -> Option<Rc<User>> {
        self.users.with_untracked(|u| u.get(&id).cloned())
    }

    pub fn user_name(self, id: UserId) -> Arc<str> {
        self.user(id)
            .map_or_else(|| "Someone".into(), |u| u.name.clone())
    }

    /// Reactive: follows presence changes.
    pub fn status(self, id: UserId) -> Status {
        self.presence.get();
        self.user(id).map_or(Status::Offline, |u| u.status)
    }

    pub fn channel(self, id: ChannelId) -> Option<Rc<Channel>> {
        self.channels.with_untracked(|c| c.get(&id).cloned())
    }

    pub fn community(self, id: CommunityId) -> Option<Rc<Community>> {
        self.communities
            .with_untracked(|list| list.iter().find(|c| c.id == id).cloned())
    }

    /// The community of the channel a feed shows.
    pub fn community_of(self, channel: ChannelId) -> Option<CommunityId> {
        self.channel(channel)?.community
    }

    pub fn badge(self, channel: ChannelId) -> Badge {
        self.badges
            .with_untracked(|b| b.get(&channel).copied())
            .unwrap_or_default()
    }

    /// Unread messages and mentions of a place, muted channels left out of the
    /// first. Reactive.
    pub fn place_badge(self, place: Place) -> (bool, u32) {
        let muted = self.muted.get();
        let channels = self.channels.get();
        self.badges.with(|badges| {
            let mut unread = false;
            let mut mentions = 0;
            for (id, badge) in badges {
                let Some(channel) = channels.get(id) else {
                    continue;
                };
                let here = match place {
                    Place::Community(c) => channel.community == Some(c),
                    Place::Directs => channel.community.is_none(),
                };
                if !here || muted.contains(id) {
                    continue;
                }
                unread |= badge.unread() > 0;
                mentions += u32::from(badge.mentions);
            }
            (unread, mentions)
        })
    }
}
