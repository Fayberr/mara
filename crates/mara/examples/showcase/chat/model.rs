use std::{cell::RefCell, collections::HashMap, rc::Rc};

use mara::prelude::*;
use mara::widgets::Document;

#[derive(Clone, Copy)]
pub struct Person {
    pub name: &'static str,
    pub role: &'static str,
    pub colors: [u32; 2],
}

pub const PEOPLE_DATA: &[Person] = &[
    Person {
        name: "Iona Vale",
        role: "Art direction",
        colors: [0x457a72, 0x9be0aa],
    },
    Person {
        name: "Miro Sen",
        role: "Sound design",
        colors: [0x625086, 0xbb9fe5],
    },
    Person {
        name: "Nessa Rook",
        role: "Field producer",
        colors: [0x854a4c, 0xe7a07d],
    },
    Person {
        name: "Tavi Moss",
        role: "Motion design",
        colors: [0x33668b, 0x84b9dd],
    },
    Person {
        name: "Sol Reed",
        role: "Engineering",
        colors: [0x7d663b, 0xe1c37e],
    },
    Person {
        name: "Kit Vela",
        role: "You",
        colors: [0x3d5c4c, 0xcfe8d4],
    },
    Person {
        name: "Rumi Teal",
        role: "Illustration",
        colors: [0x514278, 0xebc291],
    },
    Person {
        name: "Perrin Wren",
        role: "Cartography",
        colors: [0x26475c, 0xeea992],
    },
    Person {
        name: "Oriel Finch",
        role: "Editing",
        colors: [0x783c50, 0xf4d8a4],
    },
];

pub const DMS: [usize; 8] = [0, 1, 2, 3, 4, 6, 7, 8];
pub const STATUSES: [&str; 9] = [
    "Reviewing the ridge photos",
    "In the listening room",
    "Back from the field",
    "Drawing the trail map",
    "Away for lunch",
    "Available",
    "Sketching birds",
    "Sorting waypoints",
    "Reading through proofs",
];

pub const SERVERS: [&str; 13] = [
    "Direct messages",
    "Northstar",
    "Signal House",
    "Quiet Current",
    "Kite Assembly",
    "Bramble Press",
    "Moon Almanac",
    "East Lock",
    "Soft Relay",
    "Fable Garden",
    "Cinder Studio",
    "Tern Society",
    "Amber Current",
];

pub fn room_names(server: usize) -> [&'static str; 5] {
    match server % 4 {
        1 => [
            "field-notes",
            "announcements",
            "visuals",
            "gear-swap",
            "basecamp",
        ],
        2 => [
            "lobby",
            "listening-room",
            "work-in-progress",
            "archive",
            "control-room",
        ],
        3 => [
            "general",
            "bookmarks",
            "photography",
            "off-topic",
            "the-pier",
        ],
        _ => [
            "welcome",
            "bulletin",
            "studio-desk",
            "show-and-tell",
            "common-room",
        ],
    }
}

pub fn room_title(server: usize, room: usize) -> &'static str {
    if server == 0 {
        PEOPLE_DATA[DMS[room]].name
    } else {
        room_names(server)[room]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Note,
    Divider,
    Unread,
    Photos,
    Code,
    Spoiler,
    Embed,
    Log,
}

#[derive(Clone, PartialEq)]
pub struct Message {
    pub id: u64,
    pub person: usize,
    pub time: String,
    pub body: String,
    pub kind: Kind,
    pub grouped: bool,
    pub quote: Option<String>,
    pub edited: bool,
}

impl Message {
    fn new(
        id: u64,
        person: usize,
        time: impl Into<String>,
        body: impl Into<String>,
        kind: Kind,
    ) -> Self {
        Self {
            id,
            person,
            time: time.into(),
            body: body.into(),
            kind,
            grouped: false,
            quote: None,
            edited: false,
        }
    }
}

fn history(server: usize, room: usize) -> Vec<Message> {
    let prompts = [
        "The low trail is open again. Take the eastern approach if you are carrying a tripod.",
        "I can meet at the gate. I'll bring the spare battery and a dry bag.",
        "There is a quiet patch just past the bend. Good spot to log room tone.",
        "I added the revised timing to the notes. That gives us fifteen minutes at the lookout.",
        "Let’s keep the blue cast in the shadows. It feels much closer to the morning we had.",
        "The road closure moved to Friday. Our pickup time still works.",
        "Can someone check the wind after lunch? I'll pack the longer cable either way.",
        "The new labels make it much easier to match recordings to locations.",
    ];
    let mut list: Vec<_> = (0..3200)
        .map(|i| {
            let group = i / 3;
            let mut item = Message::new(
                i as u64,
                if server == 0 {
                    if group % 2 == 0 { DMS[room] } else { 5 }
                } else {
                    (group + room + server) % 5
                },
                format!("{:02}:{:02}", 7 + group % 13, group * 7 % 60),
                prompts[(i + room * 3 + server) % prompts.len()],
                Kind::Note,
            );
            item.grouped = i % 3 != 0;
            item
        })
        .collect();
    let lead = if server == 0 { DMS[room] } else { 0 };
    let author = |person| {
        if server == 0 {
            if person == 1 { 5 } else { lead }
        } else {
            person
        }
    };
    list.extend([
        Message::new(3200, lead, "08:57", "Friday, 18 September", Kind::Divider),
        Message::new(3201, lead, "08:58", "A useful shortcut for anyone shooting under overcast skies.", Kind::Code),
        Message::new(3202, author(1), "09:04", "Hold this coordinate until we finish the recce.", Kind::Spoiler),
        Message::new(3203, author(2), "09:12", "The longer route stays below the cloud line.", Kind::Embed),
        Message::new(3300, lead, "09:20", "New", Kind::Unread),
        Message::new(3204, lead, "09:24", "Morning from the ridge. The fog finally lifted over the inlet. Three frames from this morning are going into the field guide, so tell me which one should lead.", Kind::Photos),
        Message::new(3205, author(1), "09:27", "That green in the first frame is exactly what we were chasing. @Iona, can we use it for the cover?", Kind::Note),
        Message::new(3206, author(1), "09:28", "I’ll have the ambient recording trimmed by lunch.", Kind::Note),
        Message::new(3207, author(2), "09:31", "First frame gets my vote too. The ridge gives the title some room to breathe.", Kind::Note),
    ]);
    if let Some(line) = list.iter_mut().find(|line| line.id == 3206) {
        line.grouped = true;
    }
    if let Some(line) = list.last_mut() {
        line.quote = Some("Iona Vale · Morning from the ridge".into());
    }
    list
}

type Thread = (usize, usize);

#[derive(Clone)]
pub struct Chat {
    pub server: Signal<usize>,
    pub room: Signal<usize>,
    pub messages: ListSignal<Message>,
    pub draft: Signal<Document>,
    pub reply: Signal<Option<String>>,
    pub edit: Signal<Option<u64>>,
    pub reactions: Signal<HashMap<(Thread, u64), bool>>,
    pub members: Signal<bool>,
    pub search: Signal<bool>,
    pub query: Signal<String>,
    pub folder: Signal<bool>,
    pub channels: Signal<bool>,
    pub workrooms: Signal<bool>,
    pub unread: Signal<[bool; SERVERS.len()]>,
    pub dm_filter: Signal<String>,
    /// Unread messages of each direct conversation, shown as a badge.
    pub waiting: Signal<[u8; DMS.len()]>,
    pub muted_headphones: Signal<bool>,
    pub workspaces: Signal<[(String, bool, bool); SERVERS.len()]>,
    pub mode: Signal<Mode>,
    pub typing: Signal<bool>,
    pub muted: Signal<bool>,
    pub status: Signal<String>,
    pub scroll: ScrollHandle,
    threads: Rc<RefCell<HashMap<Thread, Vec<Message>>>>,
    drafts: Rc<RefCell<HashMap<Thread, Document>>>,
    anchors: Rc<RefCell<HashMap<Thread, (u64, f32)>>>,
    serial: Signal<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Messages,
    Voice,
    Settings,
}

impl Chat {
    pub fn new(cx: Scope) -> Self {
        let chat = Self {
            server: cx.signal(0),
            room: cx.signal(0),
            messages: cx.list_signal(history(0, 0)),
            draft: cx.signal(Document::default()),
            reply: cx.signal(None),
            edit: cx.signal(None),
            reactions: cx.signal(HashMap::new()),
            members: cx.signal(true),
            search: cx.signal(false),
            query: cx.signal(String::new()),
            folder: cx.signal(false),
            channels: cx.signal(true),
            workrooms: cx.signal(true),
            unread: cx.signal(std::array::from_fn(|i| i > 0 && i % 3 != 1)),
            dm_filter: cx.signal(String::new()),
            waiting: cx.signal([0, 2, 0, 1, 0, 0, 0, 0]),
            muted_headphones: cx.signal(false),
            workspaces: cx.signal(std::array::from_fn(|i| (SERVERS[i].into(), true, false))),
            mode: cx.signal(Mode::Messages),
            typing: cx.signal(false),
            muted: cx.signal(false),
            status: cx.signal("Available".to_owned()),
            scroll: cx.scroll_handle(),
            threads: Rc::new(RefCell::new(HashMap::new())),
            drafts: Rc::new(RefCell::new(HashMap::new())),
            anchors: Rc::new(RefCell::new(HashMap::new())),
            serial: cx.signal(100_000),
        };
        chat.scroll.jump_to_end();
        if let Some(window) = mara::try_use_window() {
            let width = cx.memo(move || window.size().get().width >= 1100.0);
            let members = chat.members;
            cx.effect(move || members.set(width.get()));
        }
        chat
    }

    pub fn thread(&self) -> Thread {
        (self.server.get(), self.room.get())
    }

    pub fn select(&self, server: usize, room: usize) {
        let was = untrack(|| self.thread());
        let next = (server, room);
        if was != next {
            let mut threads = self.threads.borrow_mut();
            let load = threads
                .remove(&next)
                .unwrap_or_else(|| history(server, room));
            threads.insert(was, self.messages.with_untracked(<[Message]>::to_vec));
            self.messages.set(load);
            let mut drafts = self.drafts.borrow_mut();
            drafts.insert(was, self.draft.get_untracked());
            self.draft.set(drafts.remove(&next).unwrap_or_default());
            self.server.set(server);
            self.room.set(room);
            self.unread.update(|all| all[server] = false);
            if server == 0 {
                self.waiting.update(|all| all[room] = 0);
            }
            self.reply.set(None);
            self.edit.set(None);
            self.typing.set(false);
            self.query.set(String::new());
            self.restore_scroll();
        }
        self.mode.set(Mode::Messages);
    }

    pub fn remember_scroll(&self, rows: RowsInView<u64>) {
        let thread = untrack(|| self.thread());
        let at_end = self.scroll.info().at_end();
        let mut anchors = self.anchors.borrow_mut();
        if at_end {
            anchors.remove(&thread);
        } else {
            anchors.insert(thread, (rows.first, rows.first_top));
        }
    }

    pub fn restore_scroll(&self) {
        let thread = untrack(|| self.thread());
        let anchor = self.anchors.borrow().get(&thread).copied();
        let at = anchor.and_then(|(id, y)| {
            self.messages
                .with_untracked(|all| all.iter().position(|m| m.id == id))
                .map(|index| (index, y))
        });
        if let Some((index, y)) = at {
            self.scroll.scroll_to_index_aligned(index, RowAlign::At(y));
        } else {
            self.scroll.jump_to_end();
        }
    }

    pub fn send(&self, body: &str) {
        let body = body.trim();
        if body.is_empty() {
            return;
        }
        let (body, kind) = if let Some(note) = body.strip_prefix("/note ") {
            (note, Kind::Log)
        } else if let Some(status) = body.strip_prefix("/status ") {
            self.status.set(status.chars().take(32).collect());
            self.draft.set(Document::default());
            return;
        } else {
            (body, Kind::Note)
        };
        let mut msg = Message::new(self.next_id(), 5, "Now", body, kind);
        msg.quote = self.reply.get_untracked();
        self.messages.push(msg);
        self.draft.set(Document::default());
        self.reply.set(None);
        self.scroll.jump_to_end();
    }

    pub fn edit(&self, id: u64, body: &str) {
        let body = body.trim();
        if body.is_empty() {
            return;
        }
        let index = self
            .messages
            .with_untracked(|all| all.iter().position(|m| m.id == id));
        if let Some(index) = index {
            self.messages.update_at(index, |m| {
                m.body = body.to_owned();
                m.edited = true;
            });
        }
        self.edit.set(None);
    }

    fn next_id(&self) -> u64 {
        let id = self.serial.get_untracked();
        self.serial.set(id + 1);
        id
    }

    pub fn receive_later(&self, scope: Scope) {
        let chat = self.clone();
        let thread = untrack(|| chat.thread());
        if chat.typing.get_untracked() {
            return;
        }
        chat.typing.set(true);
        scope.spawn(async move {
            sleep(ms(2400)).await;
            if untrack(|| chat.thread()) == thread && chat.mode.get_untracked() == Mode::Messages {
                let person = if thread.0 == 0 { DMS[thread.1] } else { 0 };
                chat.messages.push(Message::new(
                    chat.next_id(),
                    person,
                    "Now",
                    "Just saw this. I’ll add it to tomorrow’s field notes.",
                    Kind::Note,
                ));
                chat.typing.set(false);
            }
        });
    }
}
