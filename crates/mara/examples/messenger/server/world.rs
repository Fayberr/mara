//! The fixed part of the made-up world: people, communities and channels.

use super::rng::Rng;
use super::text;
use super::{
    Category, Channel, ChannelId, ChannelKind, Community, CommunityId, RosterEntry, Status, User,
    UserId,
};
use std::sync::Arc;

pub const ME: UserId = 0;
pub const COMMUNITIES: u16 = 40;
pub const CHANNELS: u32 = 600;
pub const USERS: u32 = 20_000;
pub const MEMBERS_IN_BIG: u32 = USERS;
pub const BIG_COMMUNITY: CommunityId = 0;
/// The busy channel of the big community.
pub const BIG_CHANNEL: ChannelId = 2;
pub const HISTORY_IN_BIG: u32 = 200_000;
/// Channel ids from here on are direct messages and groups.
pub const FIRST_DIRECT: ChannelId = 10_000;
const DIRECTS: u32 = 24;
const GROUPS: u32 = 8;
const BIG_CHANNELS: u32 = 54;

pub struct World {
    pub seed: u64,
    pub communities: Vec<Community>,
    pub channels: Vec<Channel>,
    /// Members of each community but the big one, which everyone is in.
    members: Vec<Vec<UserId>>,
}

pub fn user(seed: u64, id: UserId) -> User {
    let mut rng = Rng::of(seed, 1, u64::from(id));
    let (first, last) = if id == ME {
        ("Robin", "Hale")
    } else {
        (*rng.pick(&text::FIRST), *rng.pick(&text::LAST))
    };
    let name: Arc<str> = format!("{first} {last}").into();
    let handle = if id < 200 {
        first.to_lowercase()
    } else {
        format!("{}.{}", first.to_lowercase(), id)
    };
    let status = match rng.below(100) {
        0..25 => Status::Online,
        25..33 => Status::Away,
        33..38 => Status::Busy,
        _ => Status::Offline,
    };
    User {
        id,
        name,
        handle: handle.into(),
        tint: rng.below(8) as u8,
        status: if id == ME { Status::Online } else { status },
    }
}

/// The role a person has in every community they are in.
pub fn role_of(seed: u64, id: UserId) -> u8 {
    if id == ME {
        return 1;
    }
    match Rng::of(seed, 2, u64::from(id)).below(1000) {
        0..2 => 0,
        2..12 => 1,
        12..90 => 2,
        _ => 3,
    }
}

impl World {
    pub fn new(seed: u64) -> World {
        let mut rng = Rng::of(seed, 3, 0);
        let mut communities = Vec::new();
        let mut channels: Vec<Channel> = Vec::new();
        let mut members = Vec::new();
        let mut next_category = 1;
        // Spread the channels that are left over the other communities.
        let others = CHANNELS - BIG_CHANNELS;
        let each = others / u32::from(COMMUNITIES - 1);
        let extra = others % u32::from(COMMUNITIES - 1);
        for index in 0..COMMUNITIES {
            let (name, count) = if index == BIG_COMMUNITY {
                ("Tidewater Makers".to_owned(), BIG_CHANNELS)
            } else {
                let place = text::PLACES[usize::from(index - 1) % text::PLACES.len()];
                let craft = text::CRAFTS[usize::from(index) * 7 % text::CRAFTS.len()];
                let count = each + u32::from(u32::from(index - 1) < extra);
                (format!("{place} {craft}"), count)
            };
            let initials: String = name.split(' ').filter_map(|w| w.chars().next()).collect();
            let size = if index == BIG_COMMUNITY {
                MEMBERS_IN_BIG
            } else {
                rng.range(12, 900) as u32
            };
            let mut list = Vec::new();
            if index != BIG_COMMUNITY {
                list.push(ME);
                let from = rng.range(1, u64::from(USERS - 1000)) as u32;
                list.extend(from..from + size - 1);
            }
            members.push(list);
            let group_count = if index == BIG_COMMUNITY {
                7
            } else {
                rng.range(3, 4) as u32
            };
            let mut categories = Vec::new();
            let per_group = count.div_ceil(group_count);
            let mut made = 0;
            for group in 0..group_count {
                let mut ids = Vec::new();
                for _ in 0..per_group {
                    if made >= count {
                        break;
                    }
                    let id = channels.len() as ChannelId;
                    let voice = made > 3 && made % 11 == 10;
                    let name = if voice {
                        ["Workbench", "Porch", "Kettle", "Loft", "Shed"][made as usize % 5]
                            .to_owned()
                    } else if made < 3 {
                        ["welcome", "announcements", "general"][made as usize].to_owned()
                    } else {
                        let at = (usize::from(index) * 5 + made as usize) % text::CHANNELS.len();
                        text::CHANNELS[at.max(3)].to_owned()
                    };
                    channels.push(Channel {
                        id,
                        community: Some(index),
                        kind: if voice {
                            ChannelKind::Voice
                        } else if made == 1 {
                            ChannelKind::News
                        } else {
                            ChannelKind::Text
                        },
                        name: name.into(),
                        topic: rng.pick(&text::TOPICS).to_string().into(),
                        people: Vec::new(),
                    });
                    ids.push(id);
                    made += 1;
                }
                categories.push(Category {
                    id: next_category,
                    name: text::CATEGORIES[(group as usize + usize::from(index)) % 10].into(),
                    channels: ids,
                });
                next_category += 1;
            }
            if let Some(first) = categories.first_mut() {
                first.name = "Start here".into();
            }
            communities.push(Community {
                id: index,
                name: name.into(),
                initials: initials.into(),
                tint: (index % 8) as u8,
                members: size,
                categories,
            });
        }
        for i in 0..DIRECTS + GROUPS {
            let group = i >= DIRECTS;
            let other = 1 + i * 7 % 180;
            let people = if group {
                vec![other, other + 3, other + 11]
            } else {
                vec![other]
            };
            let name = people
                .iter()
                .map(|&p| {
                    let name = user(seed, p).name;
                    if group {
                        name.split(' ').next().unwrap_or_default().to_owned()
                    } else {
                        name.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            channels.push(Channel {
                id: FIRST_DIRECT + i,
                community: None,
                kind: if group {
                    ChannelKind::Group
                } else {
                    ChannelKind::Direct
                },
                name: name.into(),
                topic: "".into(),
                people,
            });
        }
        World {
            seed,
            communities,
            channels,
            members,
        }
    }

    pub fn channel(&self, id: ChannelId) -> Option<&Channel> {
        match self.channels.get(id as usize) {
            Some(c) if c.id == id => Some(c),
            _ => self.channels.iter().find(|c| c.id == id),
        }
    }

    /// Who may write in a channel, as a count and a way to name the nth.
    pub fn speakers<'a>(&'a self, channel: &'a Channel) -> Speakers<'a> {
        match channel.community {
            None => Speakers::Few(&channel.people),
            Some(BIG_COMMUNITY) => Speakers::Range(USERS),
            Some(c) => Speakers::Few(self.members.get(usize::from(c)).map_or(&[], Vec::as_slice)),
        }
    }

    pub fn roster(&self, community: CommunityId) -> Arc<[RosterEntry]> {
        let entry = |id| RosterEntry {
            user: user(self.seed, id),
            role: role_of(self.seed, id),
        };
        if community == BIG_COMMUNITY {
            (0..USERS).map(entry).collect()
        } else {
            self.members
                .get(usize::from(community))
                .into_iter()
                .flatten()
                .map(|&id| entry(id))
                .collect()
        }
    }
}

#[derive(Clone, Copy)]
pub enum Speakers<'a> {
    Few(&'a [UserId]),
    Range(u32),
}

impl Speakers<'_> {
    pub fn count(&self) -> u32 {
        match self {
            Speakers::Few(list) => list.len() as u32,
            Speakers::Range(n) => *n,
        }
    }

    pub fn nth(&self, at: u32) -> UserId {
        match self {
            Speakers::Few(list) => list
                .get(at as usize % list.len().max(1))
                .copied()
                .unwrap_or(ME),
            Speakers::Range(n) => at % n,
        }
    }
}
