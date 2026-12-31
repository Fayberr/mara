mod art;

pub use art::warm;

use mara::prelude::*;

use crate::style::*;

const PLAY: &str = "M8 4L20 12L8 20Z";
const PAUSE: &str = "M8 4V20 M16 4V20";
const NEXT: &str = "M5 5L16 12L5 19Z M19 5V19";
const PREV: &str = "M19 5L8 12L19 19Z M5 5V19";
const LOOP: &str = "M19 8H5V12 M16 5L19 8L16 11 M5 16H19V12 M8 13L5 16L8 19";

struct Track {
    title: &'static str,
    artist: &'static str,
    length: u32,
    album: usize,
}

const TRACKS: [Track; 22] = [
    Track {
        title: "Slow Meridian",
        artist: "Vesper Coast",
        length: 216,
        album: 0,
    },
    Track {
        title: "Paper Moons",
        artist: "The Silt Line",
        length: 198,
        album: 1,
    },
    Track {
        title: "Borrowed Weather",
        artist: "Vesper Coast",
        length: 244,
        album: 2,
    },
    Track {
        title: "Beacon in the Fog",
        artist: "Marsh Radio",
        length: 173,
        album: 3,
    },
    Track {
        title: "Lichen Study",
        artist: "The Silt Line",
        length: 227,
        album: 4,
    },
    Track {
        title: "Signal Drift",
        artist: "Marsh Radio",
        length: 201,
        album: 5,
    },
    Track {
        title: "Dusk Crossing",
        artist: "Vesper Coast",
        length: 264,
        album: 6,
    },
    Track {
        title: "Tide Tables",
        artist: "Vesper Coast",
        length: 187,
        album: 0,
    },
    Track {
        title: "Moth Hours",
        artist: "The Silt Line",
        length: 232,
        album: 1,
    },
    Track {
        title: "Low Cloud Atlas",
        artist: "Vesper Coast",
        length: 209,
        album: 2,
    },
    Track {
        title: "Harbour Lamp",
        artist: "Marsh Radio",
        length: 254,
        album: 3,
    },
    Track {
        title: "Stone Garden",
        artist: "The Silt Line",
        length: 178,
        album: 4,
    },
    Track {
        title: "Short Wave",
        artist: "Marsh Radio",
        length: 221,
        album: 5,
    },
    Track {
        title: "Last Ferry Home",
        artist: "Vesper Coast",
        length: 246,
        album: 6,
    },
    Track {
        title: "Salt Ledger",
        artist: "Marsh Radio",
        length: 232,
        album: 3,
    },
    Track {
        title: "Night Survey",
        artist: "The Silt Line",
        length: 205,
        album: 1,
    },
    Track {
        title: "Open Water",
        artist: "Vesper Coast",
        length: 268,
        album: 0,
    },
    Track {
        title: "Fern Index",
        artist: "The Silt Line",
        length: 187,
        album: 4,
    },
    Track {
        title: "Grey Signal",
        artist: "Marsh Radio",
        length: 243,
        album: 5,
    },
    Track {
        title: "Winter Buoy",
        artist: "Vesper Coast",
        length: 214,
        album: 2,
    },
    Track {
        title: "Long Shallows",
        artist: "Marsh Radio",
        length: 259,
        album: 6,
    },
    Track {
        title: "First Light Ferry",
        artist: "The Silt Line",
        length: 196,
        album: 3,
    },
];

/// Height of the floating playback bar and its margin, which the panels keep clear.
const BAR: f32 = 66.0;
const BAR_GAP: f32 = 14.0;

const LINES: [&[&str]; 3] = [
    &[
        "The water holds the last of the day",
        "A beacon warms the edge of the bay",
        "Fold up the map and leave it by the door",
        "The wind can find the shoreline on its own",
        "I hear the pilings answer one by one",
        "We watch the harbor turn toward the sun",
        "The view goes quiet when we let it go",
        "A little light is all we need to know",
    ],
    &[
        "A paper moon hangs over the tracks",
        "You turn the ticket over and back",
        "The station lights are turning into snow",
        "We take the long way everywhere we go",
        "A window shows the fields as they unwind",
        "I leave the folded night a step behind",
    ],
    &[
        "There is a weather I can only borrow",
        "A sliver of the sky before tomorrow",
        "I put the colored glass against the pane",
        "And watched the street turn silver in the rain",
        "The clouds had scattered by the time you called",
        "The air was still as we walked past the wall",
    ],
];

#[derive(Clone, Copy)]
pub struct Music {
    queue: Signal<Vec<usize>>,
    current: Signal<usize>,
    progress: Signal<f32>,
    playing: Signal<bool>,
    repeat: Signal<bool>,
    tab: Signal<usize>,
}

impl Music {
    pub fn new(cx: Scope) -> Self {
        Self {
            queue: cx.signal((0..TRACKS.len()).collect()),
            current: cx.signal(0),
            progress: cx.signal(0.18),
            playing: cx.signal(false),
            repeat: cx.signal(false),
            tab: cx.signal(0),
        }
    }

    pub fn accent(self) -> [u32; 2] {
        let [base, _, light] = art::ALBUMS[TRACKS[self.current.get()].album];
        [light, base]
    }

    fn play(self, track: usize) {
        self.current.set(track);
        self.progress.set(0.0);
        self.playing.set(true);
    }

    fn step(self, direction: isize) {
        let current = self.current.get_untracked();
        if let Some(next) = self.queue.with_untracked(|queue| {
            let at = queue.iter().position(|&id| id == current)?;
            Some(queue[(at as isize + direction).rem_euclid(queue.len() as isize) as usize])
        }) {
            self.current.set(next);
            self.progress.set(0.0);
        }
    }
}

pub fn view(cx: Scope, music: Music) -> Element {
    let motion = show(music.playing, move |cx| {
        cx.interval(ms(125), move || {
            let current = music.current.get_untracked();
            let next = music.progress.get_untracked() + 0.125 / TRACKS[current].length as f32;
            if next < 1.0 {
                music.progress.set(next);
            } else if music.repeat.get_untracked() {
                music.progress.set(0.0);
            } else {
                music.step(1);
            }
        });
        row().size(0.0)
    });
    let listen = row()
        .min_height(0.0)
        .grow(1.0)
        .gap(16.0)
        .child(now_playing(music))
        .child(
            glass(column(), 0.72)
                .grow(1.0)
                .basis(0.0)
                .min_width(0.0)
                .min_height(0.0)
                .padding((14.0, 14.0, 0.0, 14.0))
                .gap(10.0)
                .child(
                    row()
                        .align(Align::Center)
                        .justify(Justify::SpaceBetween)
                        .gap(4.0)
                        .child(
                            text_rx(move || {
                                if music.tab.get() == 0 {
                                    "Up next"
                                } else {
                                    "Song words"
                                }
                            })
                            .font_weight(650),
                        )
                        .child(segmented(music.tab, ["Queue", "Lyrics"])),
                )
                .child(show_else(
                    move || music.tab.get() == 0,
                    move |cx| queue(cx, music),
                    move |cx| lyrics(cx, music),
                )),
        );
    let wash = tone(|p| p.canvas);
    let light = settings().light;
    stack()
        .grow(1.0)
        .min_width(0.0)
        .min_height(0.0)
        .overflow(Overflow::Hidden)
        .child(dynamic(move |_| {
            image(art::backdrop(TRACKS[music.current.get()].album))
                .full()
                .absolute()
                .top(0.0)
                .left(0.0)
        }))
        .child(
            row()
                .full()
                .absolute()
                .top(0.0)
                .left(0.0)
                .bg_rx(move || wash().with_alpha(if light.get() { 0.78 } else { 0.55 })),
        )
        .child(
            column()
                .full()
                .min_height(0.0)
                .padding((22.0, 24.0, BAR_GAP, 24.0))
                .gap(14.0)
                .child(page_title("Music", "Afterlight Sessions"))
                .child(listen),
        )
        .child(
            transport(cx, music)
                .absolute()
                .left(24.0 + 8.0)
                .right(24.0 + 8.0)
                .bottom(BAR_GAP + 8.0),
        )
        .child(motion)
}

/// A translucent panel over the page's blurred cover.
fn glass(element: Element, alpha: f32) -> Element {
    let raised = tone(|p| p.raised);
    let line = tone(|p| p.border);
    element
        .radius_rx({
            let radius = settings().radius;
            move || radius.get() + 4.0
        })
        .bg_rx(move || raised().with_alpha(alpha))
        .border_rx(move || (1.0, line()))
}

fn now_playing(music: Music) -> Element {
    let title_size = settings().text_size;
    let radius = settings().radius;
    glass(column(), 0.72)
        .grow(1.0)
        .basis(0.0)
        .min_height(0.0)
        .min_width(0.0)
        .padding((16.0, 16.0, BAR + 48.0, 16.0))
        .gap(10.0)
        .child(kicker("NOW PLAYING"))
        .child(
            canvas(move |p, area| {
                let album = TRACKS[music.current.get()].album;
                let side = area.width.min(area.height - 12.0).clamp(0.0, 560.0).round();
                let frame = Rect::new(
                    ((area.width - side) * 0.5).round(),
                    ((area.height - side) * 0.5).round(),
                    side,
                    side,
                );
                let corner = radius.get() + 2.0;
                p.shadow(
                    frame,
                    corner,
                    Shadow::new(0.0, 8.0, 18.0, Color::rgba8(0, 0, 0, 100)),
                );
                p.fill_rounded(frame, corner, art::cover(album));
            })
            .grow(1.0)
            .min_height(96.0),
        )
        .child(
            text_rx(move || TRACKS[music.current.get()].title)
                .font_size_rx(move || title_size.get() + 13.0)
                .font_weight(670)
                .letter_spacing(-0.4)
                .ellipsis(true),
        )
        .child(text_rx(move || TRACKS[music.current.get()].artist).color_rx(tone(|p| p.text_muted)))
        .child(show_else(
            music.playing,
            move |_| {
                let phase = Keyframes::new(ms(2200), [(0.0, 0.0), (1.0, 1.0)])
                    .forever()
                    .play();
                spectrum(phase)
            },
            |_| spectrum(|| 0.0),
        ))
}

fn spectrum(time: impl Reactive<f32>) -> Element {
    let tint = tone(|p| p.accent_text);
    canvas(move |p, size| {
        let phase = time.get() * std::f32::consts::TAU;
        let space = size.width / 55.0;
        for i in 0..55 {
            let u = i as f32 / 54.0;
            let wave = (phase + u * 18.0).sin().abs();
            let shape = 0.16 + 0.84 * (u * std::f32::consts::PI).sin();
            let h = (4.0 + wave * shape * (size.height - 4.0)).round();
            let x = (space * i as f32).round();
            let y = ((size.height - h) / 2.0).round();
            p.fill_rounded(
                Rect::new(x, y, (space - 2.0).max(1.0).round(), h),
                1.5,
                tint().with_alpha(0.30 + u * 0.65),
            );
        }
    })
    .height(37.0)
    .shrink(0.0)
}

fn queue(cx: Scope, m: Music) -> Element {
    let reorder = Reorder::new(cx, m.queue).on_move(move |Move { key, before }| {
        m.queue.update(|queue| {
            queue.retain(|&id| id != key);
            let to = before
                .and_then(|id| queue.iter().position(|&k| k == id))
                .unwrap_or(queue.len());
            queue.insert(to, key);
        });
    });
    let item = reorder.clone();
    reorder
        .area(
            column()
                .grow(1.0)
                .min_height(0.0)
                .overflow_y(Overflow::Scroll)
                .gap(4.0)
                .padding_bottom(BAR + BAR_GAP + 8.0)
                .test_id("music-queue")
                .child(each(
                    m.queue,
                    |id| *id,
                    move |cx, id| {
                        let id = id.get_untracked();
                        item.item(cx, id, track_row(m, id, true), move |_| {
                            track_row(m, id, false)
                        })
                    },
                )),
        )
        .grow(1.0)
        .min_height(0.0)
}

fn track_row(m: Music, id: usize, interactive: bool) -> Element {
    let track = &TRACKS[id];
    let selected = tone(|p| p.accent_subtle);
    let list_row = row()
        .height(56.0)
        .shrink(0.0)
        .padding_x(8.0)
        .gap(8.0)
        .align(Align::Center)
        .radius_rx(settings().radius)
        .child(
            image(art::cover(track.album))
                .size(34.0)
                .shrink(0.0)
                .radius(5.0),
        )
        .child(
            column()
                .grow(1.0)
                .min_width(0.0)
                .gap(3.0)
                .child(text(track.title).font_weight(620).ellipsis(true))
                .child(muted(track.artist).font_size(11.0).ellipsis(true)),
        )
        .child(
            muted(clock(track.length))
                .font_family("JetBrains Mono")
                .font_size(10.0),
        )
        .child(glyph(
            "M8 6H16 M8 12H16 M8 18H16",
            14.0,
            tone(|p| p.text_muted),
        ));
    if interactive {
        list_row
            .bg_rx(move || {
                if m.current.get() == id {
                    selected()
                } else {
                    Color::TRANSPARENT
                }
            })
            .role(Role::Button)
            .aria_label(track.title)
            .focusable(true)
            .test_id(format!("track-{id}"))
            .hover(|s| s.bg(Color::rgba8(126, 161, 151, 34)))
            .active(|s| s.opacity(0.72))
            .on_click(move || m.play(id))
    } else {
        surface(list_row)
    }
}

fn lyrics(cx: Scope, m: Music) -> Element {
    let scroll = cx.scroll_handle();
    let line = cx.memo(move || {
        let length = LINES[m.current.get() % LINES.len()].len();
        ((m.progress.get() * length as f32) as usize).min(length - 1)
    });
    cx.effect(move || {
        scroll.scroll_to_index_aligned(line.get(), RowAlign::Center);
    });
    let words = cx.memo(move || {
        LINES[m.current.get() % LINES.len()]
            .iter()
            .copied()
            .enumerate()
            .collect::<Vec<_>>()
    });
    let accent = tone(|p| p.accent_text);
    let muted_color = tone(|p| p.text_secondary);
    virtual_list(
        words,
        55.0,
        |item| item.0,
        move |_, item| {
            let index = item.with_untracked(|p| p.0);
            row()
                .height(55.0)
                .padding_x(6.0)
                .align(Align::Center)
                .role(Role::Button)
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .on_click(move || {
                    let n = LINES[m.current.get_untracked() % LINES.len()].len();
                    m.progress.set((index as f32 + 0.01) / n as f32);
                })
                .child(
                    text_rx(move || item.with(|p| p.1))
                        .font_weight(620)
                        .color_rx(move || {
                            if line.get() == index {
                                accent()
                            } else {
                                muted_color()
                            }
                        }),
                )
        },
    )
    .scroll_handle(scroll)
    .grow(1.0)
    .min_height(0.0)
}

fn transport(cx: Scope, m: Music) -> Element {
    let elapsed =
        cx.memo(move || (m.progress.get() * TRACKS[m.current.get()].length as f32) as u32);
    let active = tone(|p| p.accent_subtle);
    glass(row(), 0.58)
        .height(BAR)
        .padding_x(12.0)
        .gap(10.0)
        .align(Align::Center)
        .backdrop_blur(10.0)
        .child(action("Previous track", PREV, move || m.step(-1)))
        .child(dynamic(move |_| {
            let playing = m.playing.get();
            action(
                if playing {
                    "Pause playback"
                } else {
                    "Start playback"
                },
                if playing { PAUSE } else { PLAY },
                move || m.playing.update(|v| *v = !*v),
            )
            .bg_rx(active)
            .test_id("music-play")
        }))
        .child(action("Next track", NEXT, move || m.step(1)))
        .child(
            text_rx(move || clock(elapsed.get()))
                .font_family("JetBrains Mono")
                .font_size(11.0)
                .width(39.0),
        )
        .child(
            slider(m.progress)
                .range(0.0, 1.0)
                .step(0.001)
                .grow(1.0)
                .min_width(80.0)
                .aria_label("Seek"),
        )
        .child(
            text_rx(move || clock(TRACKS[m.current.get()].length))
                .font_family("JetBrains Mono")
                .font_size(11.0)
                .width(39.0),
        )
        .child(
            action("Repeat track", LOOP, move || m.repeat.update(|v| *v = !*v)).bg_rx(move || {
                if m.repeat.get() {
                    active()
                } else {
                    Color::TRANSPARENT
                }
            }),
        )
}

fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
