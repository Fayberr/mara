//! Accent color, text size and transparency: what Windows has, what Mara says, and that all of it
//! is set back afterwards.

use crate::record::Record;
use crate::session::*;
use crate::win::{self, Settings};
use mara::prelude::*;
use mara::ui::{accent_color, less_transparency, text_scale};
use std::time::Instant;

struct Setting {
    key: &'static str,
    /// As in the reminder.
    name: &'static str,
    at_start: &'static str,
    now: &'static str,
    button: &'static str,
    /// Which page of the Windows settings.
    page: &'static str,
    value: fn(&Settings) -> String,
}

const SETTINGS: [Setting; 3] = [
    Setting {
        key: "accent",
        name: "the accent color",
        at_start: "Accent color at the start",
        now: "Accent color now",
        button: "Open the colors",
        page: "colors",
        value: |s| match s.accent {
            Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
            None => "none".into(),
        },
    },
    Setting {
        key: "text",
        name: "the text size",
        at_start: "Text size at the start",
        now: "Text size now",
        button: "Open the text size",
        page: "easeofaccess-display",
        value: |s| format!("{} %", s.text_percent),
    },
    Setting {
        key: "glass",
        name: "the transparency effects",
        at_start: "Transparency at the start",
        now: "Transparency now",
        button: "Open the visual effects",
        page: "easeofaccess-visualeffects",
        value: |s| if s.transparency { "on" } else { "off" }.into(),
    },
];

/// Which settings are not as they were at the start, with the old value.
pub fn not_back(record: &Record) -> Vec<String> {
    let changed = SETTINGS.iter().filter_map(|s| {
        let (start, now) = (record.fact(s.at_start)?, record.fact(s.now)?);
        (start != now).then(|| format!("{} ({start})", s.name))
    });
    changed.collect()
}

/// Reads the settings now and then, on every page, so that none is forgotten.
pub fn follow(cx: Scope, session: Session) {
    let look = move || {
        let Some(settings) = win::settings() else {
            return;
        };
        for setting in &SETTINGS {
            let value = (setting.value)(&settings);
            if session
                .record
                .with_untracked(|r| r.fact(setting.at_start).is_none())
            {
                session.fact(setting.at_start, value.clone());
            }
            session.fact(setting.now, value);
        }
    };
    look();
    watch(cx, 1000, look);
}

/// The settings as Mara tells them to a program.
fn by_mara() -> Settings {
    let part = |v: f32| (v * 255.0).round() as u8;
    Settings {
        accent: accent_color().map(|c| [part(c.r), part(c.g), part(c.b)]),
        text_percent: (text_scale() * 100.0).round() as u32,
        transparency: !less_transparency(),
    }
}

fn sample(key: &str) -> Element {
    let frame = row()
        .width(120.0)
        .height(56.0)
        .shrink(0.0)
        .radius(8.0)
        .center();
    match key {
        "accent" => {
            let own = tone(|p| p.accent);
            frame.bg_rx(move || accent_color().unwrap_or_else(&own))
        }
        "text" => {
            let back = tone(|p| p.sunken);
            frame
                .bg_rx(back)
                .overflow(Overflow::Hidden)
                .child(text("Text").font_size_rx(|| 16.0 * text_scale()))
        }
        _ => {
            let (solid, clear) = (tone(|p| p.raised), tone(|p| p.raised.with_alpha(0.55)));
            frame
                .bg(linear_gradient(
                    90.0,
                    [
                        (0.0, Color::hex(0x2563eb)),
                        (0.5, Color::hex(0x2563eb)),
                        (0.5, Color::hex(0xf59e0b)),
                        (1.0, Color::hex(0xf59e0b)),
                    ],
                ))
                .child(
                    row()
                        .width(88.0)
                        .height(36.0)
                        .radius(6.0)
                        .center()
                        .backdrop_blur(8.0)
                        .bg_rx(move || {
                            if less_transparency() {
                                solid()
                            } else {
                                clear()
                            }
                        })
                        .child(
                            text_rx(|| {
                                if less_transparency() {
                                    "Solid"
                                } else {
                                    "Glass"
                                }
                            })
                            .font_size(13.0),
                        ),
                )
        }
    }
}

pub fn page(cx: Scope, probe: Probe) -> Element {
    let session = probe.session;
    for s in &SETTINGS {
        let name = s.name.trim_start_matches("the ");
        probe.expect(s.key, &format!("The window follows a change of the {name}"));
        let are = if name.ends_with('s') { "are" } else { "is" };
        probe.expect(
            &format!("{} back", s.key),
            &format!("The {name} {are} as before"),
        );
    }
    let problem = cx.signal(String::new());
    let mut seen = win::settings();
    let mut since = [None::<Instant>; 3];
    watch(cx, 100, move || {
        let Some(system) = win::settings() else {
            return;
        };
        let mara = mara::ui::prelude::untrack(by_mara);
        let before = seen.replace(system).unwrap_or(system);
        for (setting, since) in SETTINGS.iter().zip(&mut since) {
            let value = setting.value;
            let now = value(&system);
            if value(&before) != now {
                *since = Some(Instant::now());
                probe.event(format!("{} is now {now}", setting.name));
            }
            let Some(changed) = *since else { continue };
            let late = changed.elapsed().as_secs_f32();
            let shown = value(&mara);
            if shown == now {
                *since = None;
                probe.ok(setting.key, format!("{now}, after {late:.1} s"));
                let start = session
                    .record
                    .with_untracked(|r| r.fact(setting.at_start).map(str::to_owned));
                if start.as_ref() == Some(&now) {
                    probe.ok(&format!("{} back", setting.key), now);
                }
            } else if late > 3.0 {
                *since = None;
                probe.differs(
                    setting.key,
                    format!("Windows has {now}, the window {shown}"),
                );
            }
        }
    });
    let entry = |setting: &'static Setting| {
        let value = setting.value;
        let start = move || {
            let fact = session
                .record
                .with(|r| r.fact(setting.at_start).map(str::to_owned));
            fact.unwrap_or_else(|| "not known".into())
        };
        let open = move || {
            let result = win::open_settings(setting.page);
            problem.set(result.err().unwrap_or_default());
        };
        row()
            .wrap(true)
            .gap(16.0)
            .align(Align::Center)
            .child(sample(setting.key))
            .child(
                column()
                    .grow(1.0)
                    .min_width(160.0)
                    .gap(2.0)
                    .child(
                        text_rx(move || format!("Now: {}", value(&by_mara())))
                            .font_size_rx(sized(|t| t.text.body))
                            .font_weight(weight::MEDIUM),
                    )
                    .child(hint_rx(move || format!("At the start: {}", start()))),
            )
            .child(button(setting.button).on_click(open))
    };
    column()
        .gap(14.0)
        .child(panel().children(SETTINGS.iter().map(entry)))
        .child(show(
            move || problem.with(|p| !p.is_empty()),
            move |_| hint_rx(move || problem.get()).color_rx(tone(|p| p.danger_text)),
        ))
}
