//! The call screen: a grid of tiles or one large one with a strip, and the
//! controls floating over the pictures.

use crate::feed::{Feed, Loops};
use crate::icons;
use mara::prelude::*;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Everyone in the call; the first is the person at this machine.
pub const PEOPLE: [&str; 25] = [
    "You",
    "Ada Brandt",
    "Bruno Reyes",
    "Chiara Sola",
    "Dmitri Oren",
    "Elin Vik",
    "Farid Aziz",
    "Greta Lund",
    "Hugo Marin",
    "Ines Costa",
    "Jonas Weber",
    "Kaya Ito",
    "Levi Stern",
    "Noor Haddad",
    "Otto Falk",
    "Pia Neri",
    "Quinn Abbott",
    "Rosa Delgado",
    "Sami Koski",
    "Tove Berg",
    "Umar Sheikh",
    "Vera Molnar",
    "Wim de Boer",
    "Yara Nasser",
    "Zeno Galli",
];

/// People whose camera is off.
const DARK_CAMERAS: [usize; 3] = [5, 13, 18];

/// Tiles of the four grids, and their columns.
pub const GRIDS: [(usize, u16); 4] = [(1, 1), (4, 2), (9, 3), (25, 5)];

/// Index of the speaker view in the layout control.
pub const SPEAKER_VIEW: usize = GRIDS.len();

const GAP: f32 = 8.0;
/// Width of the line around whoever is speaking.
const OUTLINE: f32 = 3.0;
/// Behind a picture, and the whole tile while there is none, in both themes:
/// names and pictures read best on a dark ground.
const TILE: Color = Color::hex(0x232833);
const SPEAKING: Color = Color::hex(0x34d399);
const MUTED_MARK: Color = Color::hex(0xfca5a5);

/// The signals and streams of one call.
#[derive(Clone)]
pub struct Call {
    pub sources: Arc<[VideoSource]>,
    /// Which entry of the layout control is selected.
    pub layout: Signal<usize>,
    pub speaker: Signal<usize>,
    pub muted: Signal<bool>,
    pub camera: Signal<bool>,
    own_camera: Arc<Mutex<bool>>,
}

/// The streams and what feeds them, without any interface yet.
pub fn feed(loops: Loops) -> Feed {
    Feed {
        sources: PEOPLE.iter().map(|_| VideoSource::new()).collect(),
        sending: (0..PEOPLE.len())
            .map(|i| !DARK_CAMERAS.contains(&i))
            .collect(),
        own_camera: Arc::new(Mutex::new(true)),
        loops,
    }
}

impl Call {
    pub fn new(cx: Scope, feed: &Feed, layout: usize) -> Self {
        Self {
            sources: feed.sources.clone(),
            layout: cx.signal(layout.min(SPEAKER_VIEW)),
            speaker: cx.signal(1),
            muted: cx.signal(false),
            camera: cx.signal(true),
            own_camera: feed.own_camera.clone(),
        }
    }

    fn set_camera(&self, on: bool) {
        let mut own = self
            .own_camera
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *own = on;
        if !on && let Some(source) = self.sources.first() {
            source.clear();
        }
        drop(own);
        self.camera.set(on);
    }
}

/// The name pill in the top left corner of a tile.
fn name_pill(call: &Call, name: impl Fn() -> &'static str + Copy + 'static) -> Element {
    let muted = call.muted;
    row()
        .absolute()
        .left(OUTLINE + 6.0)
        .top(OUTLINE + 6.0)
        .height(24.0)
        .padding_x(8.0)
        .gap(4.0)
        .align(Align::Center)
        .radius(8.0)
        .bg(Color::rgba8(12, 14, 20, 170))
        .child(show(
            move || name() == PEOPLE[0] && muted.get(),
            |_| {
                svg_path(icons::MIC_OFF)
                    .view_box(0.0, 0.0, 16.0, 16.0)
                    .size(14.0)
                    .color(MUTED_MARK)
            },
        ))
        .child(
            text_rx(name)
                .font_size(12.0)
                .text_wrap(false)
                .color(Color::WHITE),
        )
}

/// The picture of one person, or their initials while there is none.
fn picture(
    source: impl Fn() -> VideoSource + 'static,
    name: impl Fn() -> &'static str + Copy + 'static,
    avatar_size: f32,
) -> Element {
    video_rx(source)
        .full()
        .min_width(0.0)
        .min_height(0.0)
        .fit(ImageFit::Cover)
        .radius(12.0)
        .smoothing(0.6)
        .bg(TILE)
        .placeholder(
            column()
                .center()
                .child(dynamic(move |_| avatar(name()).size(avatar_size))),
        )
}

/// One person's tile. `outlined` says whether it draws the speaking line.
fn tile(call: &Call, person: usize, avatar_size: f32) -> Element {
    let person = person.min(PEOPLE.len() - 1);
    let source = call.sources.get(person).cloned().unwrap_or_default();
    let speaker = call.speaker;
    let name = move || PEOPLE[person];
    column()
        .min_width(0.0)
        .min_height(0.0)
        .test_id(format!("tile-{person}"))
        .child(
            picture(move || source.clone(), name, avatar_size)
                .mirror(person == 0)
                .border_rx(move || {
                    let line = if speaker.get() == person {
                        SPEAKING
                    } else {
                        Color::TRANSPARENT
                    };
                    (OUTLINE, line)
                }),
        )
        .child(name_pill(call, name))
}

fn grid_view(call: &Call, index: usize) -> Element {
    let (count, columns) = GRIDS[index.min(GRIDS.len() - 1)];
    let avatar_size = match columns {
        1 => 128.0,
        2 => 88.0,
        3 => 72.0,
        _ => 48.0,
    };
    grid()
        .grid_columns(columns)
        .grid_rows(columns)
        .gap(GAP)
        .grow(1.0)
        .min_height(0.0)
        .children((0..count).map(|person| tile(call, person, avatar_size)))
}

fn speaker_view(call: &Call) -> Element {
    let speaker = call.speaker;
    let name = move || PEOPLE[speaker.get().min(PEOPLE.len() - 1)];
    let sources = call.sources.clone();
    let current = move || sources.get(speaker.get()).cloned().unwrap_or_default();
    let large = column()
        .grow(1.0)
        .min_height(0.0)
        .test_id("large")
        .child(picture(current, name, 128.0).border(OUTLINE, SPEAKING))
        .child(name_pill(call, name))
        .child(floating_controls(call));
    let strip = row()
        .height(112.0)
        .shrink(0.0)
        .gap(GAP)
        .overflow_x(Overflow::Scroll)
        .scrollbar(false)
        .test_id("strip")
        .children(
            (0..PEOPLE.len()).map(|person| tile(call, person, 44.0).width(184.0).shrink(0.0)),
        );
    column()
        .grow(1.0)
        .min_height(0.0)
        .gap(GAP)
        .child(large)
        .child(strip)
}

fn toggle(
    on: impl Reactive<bool>,
    icon: (&'static str, &'static str),
    name: (&'static str, &'static str),
    test: &'static str,
    click: impl Fn() + Clone + 'static,
) -> Element {
    let (first, second) = (click.clone(), click);
    show_else(
        on,
        move |_| {
            icon_button(icon.0, name.0)
                .on_click(first.clone())
                .test_id(test)
        },
        move |_| {
            icon_button(icon.1, name.1)
                .on_click(second.clone())
                .test_id(test)
        },
    )
}

/// The glass bar at the bottom of whatever it is laid over.
fn floating_controls(call: &Call) -> Element {
    let theme = use_theme();
    let window = try_use_window();
    let muted = call.muted;
    let camera = call.camera;
    let own = call.clone();
    let bar = row()
        .gap(4.0)
        .padding(6.0)
        .align(Align::Center)
        .radius(18.0)
        .smoothing(0.8)
        .bg_rx(move || theme.with(|t| t.colors.raised.with_alpha(0.74)))
        .border_rx(move || (1.0, theme.with(|t| t.colors.border)))
        .backdrop_blur(16.0)
        .glass(Glass {
            refraction: 10.0,
            thickness: 16.0,
            dispersion: 1.5,
            rim_light: 0.4,
            noise: 0.01,
        })
        .shadow(Shadow::new(0.0, 8.0, 24.0, Color::rgba8(0, 0, 0, 70)))
        .test_id("controls")
        .child(toggle(
            move || !muted.get(),
            (icons::MIC, icons::MIC_OFF),
            ("Mute", "Unmute"),
            "mic",
            move || {
                muted.update(|m| *m = !*m);
            },
        ))
        .child(toggle(
            camera,
            (icons::CAMERA, icons::CAMERA_OFF),
            ("Turn camera off", "Turn camera on"),
            "camera",
            move || own.set_camera(!own.camera.get_untracked()),
        ))
        .child(
            button("Leave")
                .danger()
                .icon(icons::HANG_UP)
                .on_click(move || {
                    if let Some(window) = &window {
                        window.close();
                    }
                }),
        );
    row()
        .absolute()
        .left(0.0)
        .right(0.0)
        .bottom(16.0)
        .justify(Justify::Center)
        .child(bar)
}

fn header(call: &Call) -> Element {
    let theme = use_theme();
    let layout = call.layout;
    row()
        .height(48.0)
        .shrink(0.0)
        .padding_x(GAP)
        .gap(10.0)
        .align(Align::Baseline)
        .child(
            text("Weekly sync")
                .font_weight(weight::SEMIBOLD)
                .font_size(15.0),
        )
        .child(
            text_rx(move || match GRIDS.get(layout.get()) {
                Some((1, _)) => "Just you".to_string(),
                Some((count, _)) => format!("{count} people"),
                None => format!("{} people", PEOPLE.len()),
            })
            .color_rx(move || theme.with(|t| t.colors.text_muted)),
        )
        .child(spacer())
        .child(
            segmented(layout, ["1", "4", "9", "25", "Speaker"])
                .align_self(Align::Center)
                .test_id("layout"),
        )
}

/// The whole window, and the timer that moves the speaking line along.
pub fn view(cx: Scope, call: Call) -> Element {
    let (layout, speaker) = (call.layout, call.speaker);
    cx.interval(Duration::from_millis(1600), move || {
        let count = GRIDS.get(layout.get_untracked()).map_or(9, |g| g.0);
        speaker.update(|s| *s = (*s + 1) % count);
    });
    let stage = call.clone();
    column()
        .grow(1.0)
        .min_height(0.0)
        .padding(GAP)
        .child(header(&call))
        .child(dynamic(move |_| {
            let index = stage.layout.get();
            if index == SPEAKER_VIEW {
                speaker_view(&stage)
            } else {
                column()
                    .grow(1.0)
                    .min_height(0.0)
                    .child(grid_view(&stage, index))
                    .child(floating_controls(&stage))
            }
        }))
}
