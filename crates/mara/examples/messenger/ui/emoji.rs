//! The emoji and sticker pickers, with search over a few thousand entries.

use super::Shell;
use crate::markup::EMOJI;
use crate::store::Feed;
use crate::theme::Tint;
use mara::prelude::*;
use std::rc::Rc;
use std::sync::LazyLock;

/// Code point ranges of the emoji with a picture of their own.
const RANGES: [(u32, u32); 28] = [
    (0x1F600, 0x1F64F),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1F440, 0x1F440),
    (0x1F442, 0x1F4FC),
    (0x1F400, 0x1F43E),
    (0x1F330, 0x1F335),
    (0x1F337, 0x1F37C),
    (0x1F37E, 0x1F393),
    (0x1F300, 0x1F320),
    (0x1F3A0, 0x1F3CA),
    (0x1F3CF, 0x1F3D3),
    (0x1F3E0, 0x1F3F0),
    (0x1F4FF, 0x1F53D),
    (0x1F550, 0x1F567),
    (0x1F5FB, 0x1F5FF),
    (0x1F680, 0x1F6C5),
    (0x1F6D0, 0x1F6D2),
    (0x1F6F4, 0x1F6FC),
    (0x1F7E0, 0x1F7EB),
    (0x1FA70, 0x1FA7C),
    (0x1FA80, 0x1FA88),
    (0x1FA90, 0x1FABD),
    (0x1FACE, 0x1FADB),
    (0x1FAE0, 0x1FAE8),
    (0x1FAF0, 0x1FAF8),
    (0x2648, 0x2653),
];

/// Names for searching. Everything else can be browsed.
const NAMES: &str = "😀 grinning;😂 joy laugh tears;🤣 rofl;😊 blush smile;🙂 slight smile;😉 wink;\
😍 heart eyes;😘 kiss;😎 cool sunglasses;🤔 thinking;😐 neutral;🙄 eye roll;😴 sleeping;😢 cry;\
😭 sob;😡 angry;🥳 party face;🤯 mind blown;😅 sweat smile;😇 angel;🤗 hug;🤫 shush;🥱 yawn;\
👍 thumbs up yes;👎 thumbs down no;👏 clap applause;🙌 raised hands;🙏 thanks pray;💪 strong;\
👋 wave hello;🤝 handshake;✋ hand stop;👀 eyes look;🧠 brain;❤ heart love;🔥 fire;✨ sparkles;\
⭐ star;🎉 tada party popper;🎊 confetti;🎂 cake birthday;🍕 pizza;🍞 bread;🍯 honey;🍎 apple;\
🍵 tea;☕ coffee;🍲 soup stew;🍺 beer;🌱 seedling sprout;🌿 herb;🍀 clover luck;🌻 sunflower;\
🌲 tree evergreen;🌧 rain;🌙 moon;🌊 wave ocean water;🐝 bee;🐦 bird;🐟 fish;🐌 snail;🦊 fox;\
🐈 cat;🐕 dog;🐢 turtle;🔨 hammer;🪚 saw;🪛 screwdriver;🔧 wrench;🧰 toolbox;🧵 thread;🧶 yarn;\
🪡 needle;🎨 paint art;🖨 printer;📷 camera;📻 radio;📚 books;📝 note memo;📌 pin;📅 calendar date;\
⏰ alarm clock;🔔 bell;💡 bulb idea;🔋 battery;🔌 plug;🚲 bike bicycle;⛵ boat sail;🗺 map;\
✅ check done;❌ cross no;❓ question;❗ exclamation;⚠ warning;🎵 music note;🎸 guitar";

#[derive(Clone, PartialEq, Debug)]
pub struct Emoji {
    /// The character, or `:name:` for a custom one.
    pub glyph: Rc<str>,
    pub name: Rc<str>,
}

thread_local! {
    static ALL: LazyLock<Rc<Vec<Emoji>>> = LazyLock::new(|| Rc::new(build()));
}

fn build() -> Vec<Emoji> {
    let names: std::collections::HashMap<&str, &str> = NAMES
        .split(';')
        .filter_map(|entry| entry.trim().split_once(' '))
        .collect();
    let entry = |glyph: String| {
        let name = names
            .get(glyph.trim_end_matches('\u{FE0F}'))
            .copied()
            .unwrap_or("emoji");
        Emoji {
            name: name.into(),
            glyph: glyph.into(),
        }
    };
    // The custom ones of the community come first, as people use them most.
    let mut out: Vec<Emoji> = super::composer::CUSTOM_NAMES
        .iter()
        .map(|name| Emoji {
            glyph: format!(":{name}:").into(),
            name: (*name).into(),
        })
        .collect();
    out.extend(
        names
            .keys()
            .filter(|g| g.chars().next().is_some_and(|c| (c as u32) < 0x2800))
            .map(|g| entry(format!("{g}\u{FE0F}"))),
    );
    for (from, to) in RANGES {
        out.extend(
            (from..=to)
                .filter_map(char::from_u32)
                .map(|c| entry(c.to_string())),
        );
    }
    for base in TONED.iter().flat_map(|&(from, to)| from..=to) {
        for tone in 0x1F3FB..=0x1F3FF {
            let glyph: String = [base, tone]
                .iter()
                .filter_map(|&c| char::from_u32(c))
                .collect();
            out.push(entry(glyph));
        }
    }
    for code in FLAGS.split(' ') {
        let glyph: String = code
            .chars()
            .filter_map(|c| char::from_u32(0x1F1E6 + u32::from(c as u8 - b'A')))
            .collect();
        out.push(Emoji {
            name: format!("flag {}", code.to_lowercase()).into(),
            glyph: glyph.into(),
        });
    }
    out
}

/// The hands and people that come in five skin tones.
const TONED: [(u32, u32); 24] = [
    (0x261D, 0x261D),
    (0x270A, 0x270D),
    (0x1F385, 0x1F385),
    (0x1F3C3, 0x1F3C4),
    (0x1F3CA, 0x1F3CA),
    (0x1F442, 0x1F443),
    (0x1F446, 0x1F450),
    (0x1F466, 0x1F478),
    (0x1F481, 0x1F483),
    (0x1F485, 0x1F487),
    (0x1F4AA, 0x1F4AA),
    (0x1F590, 0x1F590),
    (0x1F595, 0x1F596),
    (0x1F645, 0x1F647),
    (0x1F64B, 0x1F64F),
    (0x1F6A3, 0x1F6A3),
    (0x1F6B4, 0x1F6B6),
    (0x1F918, 0x1F91F),
    (0x1F926, 0x1F926),
    (0x1F930, 0x1F939),
    (0x1F93D, 0x1F93E),
    (0x1F9B5, 0x1F9B6),
    (0x1F9B8, 0x1F9B9),
    (0x1F9D1, 0x1F9DD),
];

const FLAGS: &str = "AD AE AF AG AL AM AO AR AT AU AZ BA BB BD BE BF BG BH BI BJ BN BO BR BS BT BW BY BZ CA CD CF CG CH CI CL CM CN CO CR CU CV CY CZ DE DJ DK DM DO DZ EC EE EG ER ES ET FI FJ FM FR GA GB GD GE GH GM GN GQ GR GT GW GY HN HR HT HU ID IE IL IN IQ IR IS IT JM JO JP KE KG KH KI KM KN KP KR KW KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MG MH MK ML MM MN MR MT MU MV MW MX MY MZ NA NE NG NI NL NO NP NR NZ OM PA PE PG PH PK PL PT PW PY QA RO RS RU RW SA SB SC SD SE SG SI SK SL SM SN SO SR SS ST SV SY SZ TD TG TH TJ TL TM TN TO TR TT TV TZ UA UG US UY UZ VA VC VE VN VU WS YE ZA ZM ZW";

pub fn all() -> Rc<Vec<Emoji>> {
    ALL.with(|all| (**all).clone())
}

/// Entries whose name has a word starting with `query`, as `(glyph, name)`.
pub fn search(query: &str) -> Vec<(String, String)> {
    let query = query.to_lowercase();
    all()
        .iter()
        .filter(|e| e.name.split([' ', '_']).any(|w| w.starts_with(&query)))
        .map(|e| (e.glyph.to_string(), e.name.to_string()))
        .collect()
}

const PER_ROW: usize = 9;
const CELL: f32 = 36.0;

/// The grid with its search field. `pick` gets the chosen glyph.
pub fn picker(shell: Shell, pick: impl Fn(&str) + Clone + 'static) -> Element {
    let look = shell.look;
    let query = signal(String::new());
    let rows = memo(move || {
        let needle = query.get().trim().to_lowercase();
        let entries: Vec<Emoji> = all()
            .iter()
            .filter(|e| needle.is_empty() || e.name.contains(needle.as_str()))
            .cloned()
            .collect();
        entries
            .chunks(PER_ROW)
            .enumerate()
            .map(|(i, chunk)| (i, chunk.to_vec()))
            .collect::<Vec<_>>()
    });
    let count = memo(move || rows.with(|r| r.iter().map(|(_, c)| c.len()).sum::<usize>()));
    let first = pick.clone();
    column()
        .width(PER_ROW as f32 * CELL + 16.0)
        .gap(6.0)
        .child(
            text_input(query)
                .placeholder("Search emoji")
                .test_id("emoji-search")
                .aria_label("Search emoji")
                .autofocus()
                .on_submit(move |_| {
                    let top =
                        rows.with_untracked(|r| r.first().and_then(|(_, c)| c.first().cloned()));
                    if let Some(top) = top {
                        first(&top.glyph);
                    }
                }),
        )
        .child(
            virtual_list(
                rows,
                CELL,
                |(i, chunk): &(usize, Vec<Emoji>)| (*i, chunk.first().map(|e| e.glyph.clone())),
                move |_, item| {
                    let pick = pick.clone();
                    let chunk = item.get_untracked().1;
                    // The same room on both sides; the scrollbar draws into it.
                    row()
                        .height(CELL)
                        .padding_left(8.0)
                        .children(chunk.into_iter().map(move |e| {
                            let pick = pick.clone();
                            let glyph = e.glyph.clone();
                            row()
                                .size(CELL)
                                .radius(9.0)
                                .align(Align::Center)
                                .justify(Justify::Center)
                                .role(Role::Button)
                                .aria_label(e.name.to_string())
                                .focusable(true)
                                .cursor(CursorIcon::Pointer)
                                .highlights(look)
                                .on_click(move || pick(&glyph))
                                .child(face(&e.glyph))
                        }))
                },
            )
            .reset_on(query)
            .height(280.0)
            .test_id("emoji-grid")
            .aria_label("Emoji"),
        )
        .child(
            text_rx(move || match count.get() {
                0 => "Nothing found".to_owned(),
                1 => "1 emoji".to_owned(),
                n => format!("{n} emoji"),
            })
            .font_size(11.0)
            .fg(look, |p| p.muted),
        )
}

fn face(glyph: &str) -> Element {
    match glyph
        .strip_prefix(':')
        .and_then(|g| g.strip_suffix(':'))
        .and_then(crate::art::custom_emoji)
    {
        Some(picture) => image(picture).size(22.0),
        None => text(glyph.to_owned()).font_size(21.0).line_height(1.1),
    }
}

/// Types a chosen emoji into a feed's composer, at its caret.
pub fn insert(feed: Feed, glyph: &str) {
    let custom = glyph
        .strip_prefix(':')
        .and_then(|g| g.strip_suffix(':'))
        .and_then(|name| {
            super::composer::CUSTOM_NAMES
                .iter()
                .position(|&n| n == name)
        });
    match custom {
        Some(at) => feed
            .field
            .insert_object(TextObject::new(EMOJI, at as u64, glyph.to_owned())),
        None => feed.field.insert(glyph),
    };
    feed.field.focus();
}

/// The stickers, as a grid of pictures.
pub fn stickers(shell: Shell, pick: impl Fn(u8) + Clone + 'static) -> Element {
    let look = shell.look;
    grid()
        .width(4.0 * 76.0 + 12.0)
        .grid_columns([fr(1.0), fr(1.0), fr(1.0), fr(1.0)])
        .gap(4.0)
        .children((0..crate::art::STICKERS.len() as u8).map(move |at| {
            let pick = pick.clone();
            row()
                .size(76.0)
                .radius(14.0)
                .align(Align::Center)
                .justify(Justify::Center)
                .role(Role::Button)
                .aria_label(crate::art::STICKERS[usize::from(at)])
                .test_id(format!("sticker-{at}"))
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .highlights(look)
                .on_click(move || pick(at))
                .child(image(crate::art::sticker(at)).size(64.0))
        }))
}
