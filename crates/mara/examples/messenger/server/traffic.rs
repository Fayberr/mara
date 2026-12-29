//! What happens by itself: people type, write, react and come and go.

use super::core::{Core, Planned, set_reaction};
use super::history;
use super::text;
use super::world::{FIRST_DIRECT, ME};
use super::{ChannelId, ChannelKind, Event, Status, UserId};

impl Core {
    fn pick_channel(&mut self) -> Option<ChannelId> {
        let community = self
            .look
            .and_then(|c| self.world.channel(c))
            .and_then(|c| c.community);
        let roll = self.rng.below(100);
        if roll < 35
            && let Some(look) = self.look
        {
            return Some(look);
        }
        let texts: Vec<ChannelId> = self
            .world
            .channels
            .iter()
            .filter(|c| c.kind != ChannelKind::Voice && c.kind != ChannelKind::News)
            .filter(|c| {
                if roll < 70 && community.is_some() {
                    c.community == community
                } else if roll < 82 {
                    c.community.is_none()
                } else {
                    true
                }
            })
            .map(|c| c.id)
            .collect();
        (!texts.is_empty()).then(|| *self.rng.pick(&texts))
    }

    pub(super) fn talk(&mut self, now: u64) {
        if now >= self.next_talk {
            let pace = self.cfg.pace.max(10);
            self.next_talk = now + self.rng.range(pace / 2, pace * 3 / 2);
            if let Some(channel) = self.pick_channel() {
                let author = self.someone(channel);
                let typing = self.rng.range(600, 1800);
                if self.look == Some(channel) {
                    let user = self.user(author);
                    self.post(now, Event::Users(vec![user]));
                    self.post(
                        now,
                        Event::Typing {
                            channel,
                            user: author,
                        },
                    );
                }
                self.planned.push(Planned {
                    at: now + typing,
                    channel,
                    author,
                });
            }
        }
        let due: Vec<Planned> = {
            let (due, later) = std::mem::take(&mut self.planned)
                .into_iter()
                .partition(|p: &Planned| p.at <= now);
            self.planned = later;
            due
        };
        for plan in due {
            self.say(now, plan.channel, plan.author);
        }
        if now >= self.next_presence {
            self.next_presence = now + 9000;
            let mut changed = Vec::new();
            for _ in 0..8 {
                let id = 1 + self.rng.below(600) as u32;
                let status = match self.rng.below(4) {
                    0 => Status::Offline,
                    1 => Status::Away,
                    2 => Status::Busy,
                    _ => Status::Online,
                };
                self.statuses.insert(id, status);
                changed.push((id, status));
            }
            self.post(now, Event::Presence(changed));
        }
    }

    fn someone(&mut self, channel: ChannelId) -> UserId {
        let Some(info) = self.world.channel(channel) else {
            return 1;
        };
        if info.community.is_none() {
            return info
                .people
                .get(self.rng.below(info.people.len() as u64) as usize)
                .copied()
                .unwrap_or(1);
        }
        let speakers = self.world.speakers(info);
        let at = self.rng.below(u64::from(speakers.count().min(400))) as u32;
        speakers.nth(at * 3).max(1)
    }

    fn say(&mut self, now: u64, channel: ChannelId, author: UserId) {
        let direct = channel >= FIRST_DIRECT;
        let end = self.history.end(channel);
        // Sometimes someone reacts or fixes a typo instead.
        if self.look == Some(channel) && end > 3 && self.rng.chance(14) {
            let seq = end - 1 - self.rng.below(3) as u32;
            let emoji = *self.rng.pick(&text::REACTIONS);
            let changed = self.history.change(&self.world, channel, seq, |m| {
                set_reaction(m, emoji, true, false);
            });
            if let Some(message) = changed {
                self.reply(now, Event::Changed(message));
            }
            return;
        }
        let mention = self.rng.chance(4);
        let mut body = (*self.rng.pick(&text::SENTENCES)).to_owned();
        if mention {
            body = format!("<@{ME}> {body}");
        } else if self.rng.chance(12) {
            body = format!("{body} {}", self.rng.pick(&text::CUSTOM));
        }
        let message = history::plain(channel, 0, author, self.minute(now), &body);
        let message = self.history.push(message);
        let looked = self.look == Some(channel);
        let mut badge = self.badge(channel);
        badge.end = message.seq + 1;
        if !looked {
            badge.mentions = badge.mentions.saturating_add(u16::from(mention || direct));
        } else {
            badge.read = badge.end;
        }
        self.badges.insert(channel, badge);
        let messages = [message.clone()];
        let users = self.users_of(&messages);
        let (low, high) = self.cfg.latency;
        let at = now + self.rng.range(low, high.max(low));
        self.post(at, Event::Users(users));
        self.post(
            at,
            Event::Arrived {
                message,
                thread: None,
            },
        );
        if !looked {
            self.post(at, Event::Badges(vec![(channel, badge)]));
        }
    }
}
