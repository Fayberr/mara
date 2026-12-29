//! One open conversation: the window of messages it holds, where it is
//! scrolled, what is being written. The main window has one, a popped out
//! window has its own.

use super::{Client, Pending};
use crate::server::{Anchor, ChannelId, Message, MessageKind, Request, Seq};
use mara::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Messages kept in memory per conversation before the far end is let go.
pub const MOST: usize = 300;
pub const PAGE: u32 = 50;

#[derive(Clone, Default)]
pub struct Data {
    pub messages: Vec<Rc<Message>>,
    /// There are messages before and after what is loaded.
    pub older: bool,
    pub newer: bool,
    pub loading: Option<Anchor>,
    pub loaded: bool,
    /// The first message that was unread when the conversation was opened.
    pub unread_from: Option<Seq>,
}

impl Data {
    pub fn index_of(&self, seq: Seq) -> Result<usize, usize> {
        self.messages.binary_search_by_key(&seq, |m| m.seq)
    }

    /// Adds or replaces a message, keeping the order.
    pub fn put(&mut self, message: Rc<Message>) {
        match self.index_of(message.seq) {
            Ok(at) => self.messages[at] = message,
            Err(at) => self.messages.insert(at, message),
        }
    }

    pub fn remove(&mut self, seq: Seq) {
        if let Ok(at) = self.index_of(seq) {
            self.messages.remove(at);
        }
    }

    pub fn trim_front(&mut self) {
        if self.messages.len() > MOST {
            self.messages.drain(..self.messages.len() - MOST);
            self.older = true;
        }
    }

    pub fn trim_back(&mut self) {
        if self.messages.len() > MOST {
            self.messages.truncate(MOST);
            self.newer = true;
        }
    }
}

/// One line of the timeline.
#[derive(Clone)]
pub enum Row {
    /// The beginning of the channel, or more history on its way.
    Top {
        older: bool,
    },
    Day(u32),
    Unread,
    Message {
        message: Rc<Message>,
        grouped: bool,
    },
    Sending(Rc<Pending>),
    Bottom,
}

impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Row::Top { older: a }, Row::Top { older: b }) => a == b,
            (Row::Day(a), Row::Day(b)) => a == b,
            (Row::Unread, Row::Unread) | (Row::Bottom, Row::Bottom) => true,
            (
                Row::Message {
                    message: a,
                    grouped: x,
                },
                Row::Message {
                    message: b,
                    grouped: y,
                },
            ) => x == y && (Rc::ptr_eq(a, b) || a == b),
            (Row::Sending(a), Row::Sending(b)) => a == b,
            _ => false,
        }
    }
}

/// What stays the same about a row while its content changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Top,
    Day(u32),
    Unread,
    Message(Seq),
    Sending(u64),
    Bottom,
}

impl Row {
    pub fn key(&self) -> RowKey {
        match self {
            Row::Top { .. } => RowKey::Top,
            Row::Day(day) => RowKey::Day(*day),
            Row::Unread => RowKey::Unread,
            Row::Message { message, .. } => RowKey::Message(message.seq),
            Row::Sending(pending) => RowKey::Sending(pending.nonce),
            Row::Bottom => RowKey::Bottom,
        }
    }
}

pub fn day_of(minute: u32) -> u32 {
    minute / 1440
}

fn rows_of(data: &Data, sending: &[Rc<Pending>]) -> Vec<Row> {
    if !data.loaded {
        return Vec::new();
    }
    let mut rows = Vec::with_capacity(data.messages.len() + 8);
    rows.push(Row::Top { older: data.older });
    let mut day = None;
    let mut last: Option<&Message> = None;
    for message in &data.messages {
        let today = day_of(message.at);
        if day != Some(today) {
            day = Some(today);
            last = None;
            rows.push(Row::Day(today));
        }
        if data.unread_from == Some(message.seq) {
            last = None;
            rows.push(Row::Unread);
        }
        let grouped = last.is_some_and(|before| {
            before.author == message.author
                && before.kind == MessageKind::Normal
                && message.kind == MessageKind::Normal
                && message.reply.is_none()
                && message.at.saturating_sub(before.at) < 12
        });
        rows.push(Row::Message {
            message: message.clone(),
            grouped,
        });
        last = Some(message);
    }
    if data.newer {
        rows.push(Row::Bottom);
    } else {
        rows.extend(sending.iter().cloned().map(Row::Sending));
    }
    rows
}

/// What the composer is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Write,
    Reply(Seq),
    Edit(Seq),
}

#[derive(Clone, Copy, PartialEq)]
pub struct Feed {
    pub scope: Scope,
    pub channel: Signal<ChannelId>,
    pub data: Signal<Data>,
    pub rows: Signal<Vec<Row>>,
    /// Changes when the list shows something unrelated to before.
    pub generation: Signal<u64>,
    pub scroll: ScrollHandle,
    /// The rows on screen.
    pub seen: Signal<Option<RowsInView<RowKey>>>,
    /// Messages that arrived below the visible part.
    pub below: Signal<u32>,
    /// The message to bring into view once its row exists.
    pub target: Signal<Option<Seq>>,
    /// The message that is flashed after a jump.
    pub flash: Signal<Option<Seq>>,
    pub mode: Signal<Mode>,
    pub draft: Signal<Document>,
    /// The composer that writes the draft, for what is put in at its caret.
    pub field: TextHandle,
    pub files: Signal<Vec<super::PendingFile>>,
    /// The row under the pointer, whose actions show.
    pub hovered: Signal<Option<Seq>>,
    /// Spoilers the user has opened.
    pub revealed: Signal<Vec<(Seq, usize)>>,
    /// Focus handles of the mounted messages, for moving with the arrows.
    pub rows_focus: Signal<Rc<RefCell<BTreeMap<Seq, FocusHandle>>>>,
}

impl Feed {
    pub fn new(cx: Scope, channel: ChannelId) -> Feed {
        let scope = cx.child_scope();
        let scroll = scope.scroll_handle();
        Feed {
            scope,
            channel: scope.signal(channel),
            data: scope.signal(Data::default()),
            rows: scope.signal(Vec::new()),
            generation: scope.signal(0),
            scroll,
            seen: scope.signal(None),
            below: scope.signal(0),
            target: scope.signal(None),
            flash: scope.signal(None),
            mode: scope.signal(Mode::Write),
            draft: scope.signal(Document::default()),
            field: scope.text_handle(),
            files: scope.signal(Vec::new()),
            hovered: scope.signal(None),
            revealed: scope.signal(Vec::new()),
            rows_focus: scope.signal(Rc::default()),
        }
    }

    /// Builds the rows again from the data and the messages on their way.
    pub fn refresh(self, client: Client) {
        let channel = self.channel.get_untracked();
        let sending: Vec<Rc<Pending>> = client.pending.with_untracked(|list| {
            list.iter()
                .filter(|p| p.channel == channel && p.thread.is_none())
                .cloned()
                .collect()
        });
        let rows = self.data.with_untracked(|d| rows_of(d, &sending));
        self.rows.set(rows);
    }

    /// Shows the rows without any history to keep in place.
    pub fn restart(self) {
        self.generation.update(|g| *g += 1);
        self.seen.set(None);
        self.hovered.set(None);
        self.below.set(0);
    }

    pub fn request(self, client: Client, anchor: Anchor) {
        let channel = self.channel.get_untracked();
        self.data.update(|d| d.loading = Some(anchor));
        client.send(Request::History {
            channel,
            anchor,
            limit: PAGE,
        });
    }

    /// Scrolls to the newest message, loading it first if the view is in the
    /// past.
    pub fn jump_to_latest(self, client: Client) {
        self.below.set(0);
        client.forget_place(self.channel.get_untracked());
        if self.data.with_untracked(|d| d.newer) {
            self.request(client, Anchor::Latest);
        } else {
            self.scroll.jump_to_end();
            client.mark_read(self);
        }
    }

    /// Goes to a message, loading the history around it if needed.
    pub fn reveal(self, client: Client, seq: Seq) {
        self.flash.set(Some(seq));
        self.target.set(Some(seq));
        if self.data.with_untracked(|d| d.index_of(seq).is_err()) {
            self.request(client, Anchor::Around(seq));
        } else {
            self.scroll_to_target();
        }
        let flash = self.flash;
        self.scope
            .timeout(std::time::Duration::from_millis(2200), move || {
                if flash.get_untracked() == Some(seq) {
                    flash.set(None);
                }
            });
    }

    /// Where the row with `key` is in the list.
    pub fn row_at(self, key: RowKey) -> Option<usize> {
        self.rows
            .with_untracked(|rows| rows.iter().position(|r| r.key() == key))
    }

    pub fn scroll_to_target(self) {
        let Some(seq) = self.target.get_untracked() else {
            return;
        };
        if let Some(at) = self.row_at(RowKey::Message(seq)) {
            self.scroll.scroll_to_index_aligned(at, RowAlign::Center);
            self.target.set(None);
        }
    }
}
