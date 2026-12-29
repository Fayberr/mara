use mara::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub const HISTORY: usize = 5_000;
pub const CHANNELS: [&str; 6] = [
    "field-notes",
    "survey-log",
    "trail-conditions",
    "the-kitchen",
    "reading-room",
    "weekend-plans",
];

pub struct Person {
    pub name: &'static str,
    pub initials: &'static str,
    pub tint: u32,
    pub presence: &'static str,
}

pub const PEOPLE: [Person; 6] = [
    Person {
        name: "Maya Chen",
        initials: "MC",
        tint: 0xb9d8c6,
        presence: "In the field",
    },
    Person {
        name: "Sam Rivera",
        initials: "SR",
        tint: 0xf0c6a9,
        presence: "Available",
    },
    Person {
        name: "Nora Bell",
        initials: "NB",
        tint: 0xc9c9e8,
        presence: "Available",
    },
    Person {
        name: "Eli Foster",
        initials: "EF",
        tint: 0xdcd9ae,
        presence: "Away",
    },
    Person {
        name: "June Park",
        initials: "JP",
        tint: 0xbcdade,
        presence: "Offline",
    },
    Person {
        name: "Alex Morgan",
        initials: "AM",
        tint: 0xdbc0cc,
        presence: "Available",
    },
];

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Day,
    Note,
    Rich,
    Reply,
    Map,
    Code,
}

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub author: usize,
    pub time: SharedStr,
    pub body: SharedStr,
    pub quote: Option<SharedStr>,
    pub kind: Kind,
    pub grouped: bool,
    pub edited: bool,
    pub reactions: u32,
    pub reacted: bool,
}

impl Entry {
    fn new(id: u64, author: usize, body: impl Into<SharedStr>) -> Self {
        Self {
            id,
            author,
            body: body.into(),
            time: "09:42".into(),
            quote: None,
            kind: Kind::Note,
            grouped: false,
            edited: false,
            reactions: 0,
            reacted: false,
        }
    }
}

fn history(channel: usize) -> Vec<Entry> {
    let count = if channel == 0 { HISTORY } else { 23 };
    let mut list = Vec::new();
    let notes = [
        "The north path is clear again. The tide left a narrow strip of shingle by the steps.",
        "I moved the spare field kit to the blue cupboard. There are fresh batteries in the lid.",
        "The smaller pools warmed up a lot after lunch. Let's sample those first tomorrow.",
        "I could see the old landing from the ridge. It's much easier to find on a clear day.",
        "Lunch is at the shelter if the rain holds off. I'll bring the flask.",
        "I've plotted the sightings from this morning. The clusters line up with the sheltered side.",
        "Has anyone checked the gate by the footbridge? It was sticking on the way out.",
        "The low route is usable for about an hour either side of low water.",
    ];
    let side: [&[&str]; 6] = [
        &[],
        &[
            "Logged the 08:30 salinity readings at the north marker. Up slightly from Tuesday.",
            "Thanks, I copied the calibration sheet into the dry folder beside the binder.",
            "Low water window looks best tomorrow between 09:10 and 10:40.",
            "Battery pack B is back on the charger and should hit full before lunch.",
        ],
        &[
            "The west steps are slick after last night's rain. Take the path past the shelter.",
            "Cleared a fallen pine branch near the footbridge so the cart gets through.",
            "Wind gusts picked up along the bluff after noon, calmer down in the cove.",
            "Gate latch by the upper fence is still sticking. Give it a lift before pulling.",
        ],
        &[
            "Fresh sourdough on the counter and lentil soup simmering on the back burner.",
            "I picked up another bag of whole beans from the harbor roaster.",
            "Who left the enamel mug on the porch rail? It survived the drizzle.",
            "Putting the kettle on in five if anyone wants a cup.",
        ],
        &[
            "Left the updated estuary atlas on the shelf by the reading lamp.",
            "Chapter four on tidal flats pairs well with the notes from this week.",
            "There's a nice short essay on field sketching tucked in the front cover.",
            "Borrowing the plant guide for the weekend, I'll bring it back Monday.",
        ],
        &[
            "Catching the early Saturday bus if anyone wants to split a cab from the station.",
            "Forecast says clear skies Sunday morning, good chance for a long walk south.",
            "I can bring extra thermoses and sandwiches if we do the ridge loop.",
            "Count me in after ten once the laundry is sorted.",
        ],
    ];
    for i in 0..count {
        if i % 36 == 0 || (channel == 0 && i == count - 5) {
            let label = if i == count - 5 || channel != 0 {
                "Today · Friday, May 22".into()
            } else {
                format!("Survey day {}", i / 36 + 1)
            };
            let mut day = Entry::new(1_000_000 + i as u64, 0, label);
            day.kind = Kind::Day;
            list.push(day);
        }
        let author = (i / 3 + channel) % 5;
        let id = (channel as u64) * 10_000 + i as u64;
        let mut item = Entry::new(
            id,
            author,
            if channel == 0 {
                notes[(i * 3 + i / 5) % notes.len()]
            } else {
                side[channel][i % side[channel].len()]
            },
        );
        item.time = format!("{:02}:{:02}", 8 + (i % 36) / 6, i % 6 * 10).into();
        item.grouped = i % 3 != 0;
        item.kind = match i % 47 {
            0 => Kind::Code,
            17 => Kind::Map,
            25 => Kind::Rich,
            32 => Kind::Reply,
            _ => Kind::Note,
        };
        item.edited = i % 17 == 0;
        item.reactions = if i % 9 == 0 { 2 } else { 0 };
        if item.kind == Kind::Reply {
            item.quote = Some("The lower footpath opens up once the tide turns.".into());
        }
        if channel == 0 && i >= count - 5 {
            let (author, time, body, kind) = match count - i {
                5 => (
                    0,
                    "09:18",
                    "The harbor route is clear this morning. I marked the two spots where the footpath drops close to the water.",
                    Kind::Rich,
                ),
                4 => (
                    1,
                    "09:27",
                    "This is the sketch I promised. The little cove on the left is a good lunch stop.",
                    Kind::Map,
                ),
                3 => (
                    1,
                    "09:28",
                    "Keep an eye on the wind at the bend. It picks up fast there. 👍",
                    Kind::Note,
                ),
                2 => (
                    2,
                    "09:34",
                    "Perfect. I'll take the lower route and log the readings when I'm back.",
                    Kind::Reply,
                ),
                _ => (
                    0,
                    "09:42",
                    "Here are the settings for the next sample. Keep the same interval for all three stations.",
                    Kind::Code,
                ),
            };
            item = Entry::new(id, author, body);
            item.time = time.into();
            item.kind = kind;
            item.grouped = i == count - 3;
            item.edited = kind == Kind::Map;
            item.reactions = if kind == Kind::Map {
                4
            } else if kind == Kind::Code {
                2
            } else {
                0
            };
            item.quote = (kind == Kind::Reply)
                .then(|| "Sam Rivera · The little cove on the left is a good lunch stop.".into());
        }
        list.push(item);
    }
    list
}

#[derive(Clone)]
pub struct Chat {
    pub channel: Signal<usize>,
    pub messages: Signal<Vec<Entry>>,
    pub draft: Signal<String>,
    pub reply: Signal<Option<SharedStr>>,
    pub unread: Signal<[u32; 6]>,
    pub pending: Signal<u32>,
    pub dark: Signal<bool>,
    pub width: Signal<f32>,
    pub channels_open: Signal<bool>,
    pub members_open: Signal<bool>,
    pub scroll: ScrollHandle,
    pub typing: Signal<bool>,
    histories: Rc<RefCell<Vec<Vec<Entry>>>>,
    serial: Signal<u64>,
}

impl Chat {
    pub fn new(cx: Scope, dark: bool, width: f32, live: bool) -> Self {
        let messages = history(0);
        let chat = Self {
            channel: cx.signal(0),
            messages: cx.signal(messages),
            draft: cx.signal(String::new()),
            reply: cx.signal(None),
            unread: cx.signal([0, 3, 1, 0, 2, 0]),
            pending: cx.signal(0),
            dark: cx.signal(dark),
            width: cx.signal(width),
            channels_open: cx.signal(width >= 720.0),
            members_open: cx.signal(width >= 1100.0),
            scroll: cx.scroll_handle(),
            typing: cx.signal(live),
            histories: Rc::new(RefCell::new(
                (0..6)
                    .map(|i| if i == 0 { Vec::new() } else { history(i) })
                    .collect(),
            )),
            serial: cx.signal(2_000_000),
        };
        chat.scroll.jump_to_end();
        if let Some(win) = try_use_window() {
            let responsive = chat.clone();
            let win_size = win.size();
            cx.effect(move || {
                responsive.apply_width(win_size.get().width);
            });
        }
        if live {
            chat.start_inbox(cx);
        }
        chat
    }

    pub fn apply_width(&self, next: f32) {
        let previous = self.width.get_untracked();
        if (next - previous).abs() < f32::EPSILON {
            return;
        }
        self.width.set(next);
        if (previous >= 1100.0) != (next >= 1100.0) {
            self.members_open.set(next >= 1100.0);
        }
        if (previous >= 720.0) != (next >= 720.0) {
            self.channels_open.set(next >= 720.0);
        }
    }

    pub fn select(&self, channel: usize) {
        let previous = self.channel.get_untracked();
        if previous == channel {
            return;
        }
        let next = std::mem::take(&mut self.histories.borrow_mut()[channel]);
        self.messages.update(|active| {
            self.histories.borrow_mut()[previous] = std::mem::replace(active, next)
        });
        self.channel.set(channel);
        self.unread.update(|all| all[channel] = 0);
        self.draft.set(String::new());
        self.reply.set(None);
        self.jump();
    }

    pub fn jump(&self) {
        self.pending.set(0);
        self.scroll.jump_to_end();
    }

    pub fn send(&self) {
        let text = self.draft.get_untracked();
        if text.trim().is_empty() {
            return;
        }
        let mut item = Entry::new(self.next_id(), 5, text.trim().to_owned());
        item.time = "Now".into();
        item.quote = self.reply.get_untracked();
        if item.quote.is_some() {
            item.kind = Kind::Reply;
        }
        self.messages.update(|list| list.push(item));
        self.draft.set(String::new());
        self.reply.set(None);
        self.jump();
    }

    pub fn receive(&self, tick: u32) {
        let follow = self.scroll.info().at_end();
        let body = [
            "The wind has dropped at the headland. I'll take one more reading before heading in.",
            "I've put the spare rain covers by the back door. Help yourself if you're going out.",
            "Just checked the tide board. We have an extra twenty minutes on the lower trail.",
            "The new marker is in place by the gate. It's much easier to see from the path.",
        ];
        let mut item = Entry::new(
            self.next_id(),
            tick as usize % 4,
            body[tick as usize % body.len()],
        );
        item.time = "Now".into();
        self.messages.update(|list| list.push(item));
        if follow {
            self.jump();
        } else {
            self.pending.update(|n| *n += 1);
        }
    }

    pub fn react(&self, id: u64) {
        self.messages.update(|list| {
            if let Some(item) = list.iter_mut().find(|item| item.id == id) {
                item.reactions = if item.reacted {
                    item.reactions.saturating_sub(1)
                } else {
                    item.reactions + 1
                };
                item.reacted = !item.reacted;
            }
        });
    }

    fn next_id(&self) -> u64 {
        let id = self.serial.get_untracked();
        self.serial.set(id + 1);
        id
    }

    fn start_inbox(&self, cx: Scope) {
        let chat = self.clone();
        cx.spawn(async move {
            let mut n = 1_u32;
            loop {
                let delay = if n.is_multiple_of(2) { 5 } else { 3 };
                sleep(Duration::from_secs(delay)).await;
                chat.typing.set(n.is_multiple_of(2));
                if !n.is_multiple_of(2) {
                    untrack(|| chat.receive((n - 1) / 2));
                }
                n = n.wrapping_add(1);
            }
        });
    }
}
