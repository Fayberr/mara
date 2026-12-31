use mara::prelude::*;

use crate::{chat, controls, dashboard, home, lab, music, studio, style::*, type_motion, windows};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Chat,
    Lab,
    Dashboard,
    Studio,
    Music,
    Controls,
    TypeMotion,
    Windows,
    Home,
}

impl Page {
    pub const ALL: &[Self] = &[
        Self::Home,
        Self::Chat,
        Self::Lab,
        Self::Dashboard,
        Self::Studio,
        Self::Music,
        Self::Controls,
        Self::TypeMotion,
        Self::Windows,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Lab => "Visual Lab",
            Self::Dashboard => "Dashboard",
            Self::Studio => "Studio",
            Self::Music => "Music",
            Self::Controls => "Controls",
            Self::TypeMotion => "Type & Motion",
            Self::Windows => "Windows",
            Self::Home => "Home",
        }
    }

    #[cfg(test)]
    pub fn scroll_id(self) -> &'static str {
        match self {
            Self::Chat => "chat-timeline",
            Self::Lab => "visual-lab-scroll",
            Self::Dashboard => "dashboard-table",
            Self::Studio => "studio-tree",
            Self::Music => "music-queue",
            Self::Controls => "controls-scroll",
            Self::TypeMotion => "type-motion-scroll",
            Self::Windows => "windows-scroll",
            Self::Home => "home-scroll",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Chat => "chat",
            Self::Lab => "visual-lab",
            Self::Dashboard => "dashboard",
            Self::Studio => "studio",
            Self::Music => "music",
            Self::Controls => "controls",
            Self::TypeMotion => "type-and-motion",
            Self::Windows => "windows",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Chat => CHAT,
            Self::Lab => "M12 2L22 18L4 22Z M4 22L15 14L22 18 M12 2L15 14",
            Self::Dashboard => "M4 4V20H21 M8 16V11 M13 16V6 M18 16V9",
            Self::Studio => "M3 4H21V20H3Z M7 9L10 12L7 15 M12 15H17",
            Self::Controls => SETTINGS,
            Self::TypeMotion => "M4 5H19 M11.5 5V19 M7 19H16 M3 9V5 M20 9V5",
            Self::Windows => "M3 7H16V21H3Z M8 7V3H21V16H16",
            Self::Home => "M3 11L12 3L21 11 M6 10V21H18V10 M10 21V15H14V21",
            Self::Music => {
                "M9 17V5L20 3V15 M9 17C9 21 3 21 3 18C3 15 9 14 9 17 M20 15C20 19 14 19 14 16C14 13 20 12 20 15"
            }
        }
    }
}

pub fn view(cx: Scope, initial: Page, light: bool, live: bool) -> Element {
    let settings = Settings::new(cx, light);
    let chrome = settings.install(cx);
    let page = cx.signal(initial);
    let nav_offset = animated(
        move || {
            Page::ALL
                .iter()
                .position(|&item| item == page.get())
                .unwrap_or(0) as f32
                * 44.0
        },
        (ms(135), Ease::OUT),
    );
    let monitor = cx.use_context::<home::Monitor>().unwrap_or_default();
    let chat = chat::Chat::new(cx);
    let lab = lab::Lab::new(cx);
    let dashboard = dashboard::Dashboard::new(cx);
    let studio = studio::Studio::new(cx);
    let music = music::Music::new(cx);
    let controls = controls::Controls::new(cx);
    let type_motion = type_motion::TypeMotion::new(cx);
    cx.effect(move || {
        let showing = page.get();
        let cover = (showing == Page::Music).then(|| music.accent());
        chrome.set(settings.theme_for(showing.slug(), cover));
    });
    let toasts = Toasts::new(cx);
    let windows = windows::Windows::new(cx, toasts);
    let palette = cx.signal(false);
    let query = cx.signal(String::new());
    let prefs = cx.signal(false);
    let anchor = cx.node_ref();

    let bar = titlebar_drag(
        row()
            .height(36.0)
            .shrink(0.0)
            .align(Align::Center)
            .bg_rx(tone(|p| p.sunken))
            .child(
                row()
                    .padding_x(14.0)
                    .align(Align::Center)
                    .gap(8.0)
                    .child(brand(16.0))
                    .child(text("Mara Workshop").font_weight(620).font_size(12.0)),
            )
            .child(spacer().grow(1.0))
            .child(titlebar_interactive(
                action("Find a command", SEARCH, move || {
                    query.set(String::new());
                    palette.set(true);
                })
                .test_id("command-open"),
            ))
            .child(titlebar_interactive(
                action("Appearance", SETTINGS, move || {
                    prefs.update(|on| *on = !*on);
                })
                .node_ref(anchor)
                .test_id("appearance"),
            ))
            .child(captions(cx)),
    );

    column()
        .full()
        .font_family("Inter Variable")
        .font_size_rx(settings.text_size)
        .color_rx(tone(|p| p.text))
        .bg_rx(tone(|p| p.canvas))
        .on_key_down_capture(move |e| {
            if e.key()
                .is_some_and(|k| k.code == KeyCode::KeyK && k.modifiers.control)
            {
                query.set(String::new());
                palette.update(|on| *on = !*on);
                e.prevent_default();
                e.stop_propagation();
            }
        })
        .child(bar)
        .child(
            row()
                .grow(1.0)
                .min_height(0.0)
                .child(navigation(cx, settings, page, nav_offset))
                .child(dynamic(move |cx| {
                    let showing = page.get();
                    let cover = move || (showing == Page::Music).then(|| music.accent());
                    let local = cx.signal(untrack(|| settings.theme_for(showing.slug(), cover())));
                    cx.effect(move || local.set(settings.theme_for(showing.slug(), cover())));
                    let chat = chat.clone();
                    let dashboard = dashboard.clone();
                    let windows = windows.clone();
                    let monitor = monitor.clone();
                    themed(local, move |cx| match showing {
                        Page::Chat => chat::view(cx, chat.clone(), toasts, live),
                        Page::Lab => lab::view(cx, lab),
                        Page::Dashboard => dashboard::view(cx, dashboard.clone(), toasts),
                        Page::Studio => studio::view(cx, studio, toasts),
                        Page::Music => music::view(cx, music),
                        Page::Controls => controls::view(cx, controls, toasts),
                        Page::TypeMotion => type_motion::view(type_motion, toasts),
                        Page::Windows => windows::view(cx, windows.clone(), toasts),
                        Page::Home => home::view(cx, page, monitor.clone(), music.accent()),
                    })
                })),
        )
        .child(mara::ui::overlay(
            prefs,
            Overlay::popover().anchor(anchor).gap(8.0),
            move |_| appearance(settings),
        ))
        .child(mara::ui::overlay(palette, Overlay::dialog(), move |cx| {
            commands(cx, page, settings, palette, query, toasts)
        }))
        .child(toaster(toasts))
}

fn navigation(cx: Scope, settings: Settings, page: Signal<Page>, offset: Animated<f32>) -> Element {
    let labels = cx.memo({
        let size = try_use_window().map(|w| w.size());
        move || size.is_some_and(|size| size.get().width >= 1480.0)
    });
    let accent = tone(|p| p.accent_text);
    let gray = tone(|p| p.text_secondary);
    let base = tone(|p| p.sunken);
    let filled = tone(|p| p.on_accent);
    let active = accent;
    column()
        .width_rx(move || if labels.get() { 154.0 } else { 54.0 })
        .shrink(0.0)
        .padding((12.0, 7.0))
        .gap(8.0)
        .align(Align::Center)
        .bg_rx(base)
        .child(
            row()
                .absolute()
                .left(0.0)
                .top(18.0)
                .width(3.0)
                .height(24.0)
                .radius(2.0)
                .pointer_events(false)
                .bg_rx(active)
                .translate_rx(move || (0.0, offset.get())),
        )
        .children(Page::ALL.iter().copied().map(|target| {
            // In the light theme a tint of the accent is too faint, so the tile is filled.
            let ink = move || {
                if page.get() != target {
                    gray()
                } else if settings.light.get() {
                    filled()
                } else {
                    active()
                }
            };
            row()
                .width(pct(100.0))
                .height(36.0)
                .shrink(0.0)
                .gap(8.0)
                .padding_x(8.0)
                .align(Align::Center)
                .justify_rx(move || {
                    if labels.get() {
                        Justify::Start
                    } else {
                        Justify::Center
                    }
                })
                .radius_rx(settings.radius)
                .role(Role::Button)
                .aria_label(target.label())
                .focusable(true)
                .cursor(CursorIcon::Pointer)
                .hover(|s| s.bg(Color::rgba8(140, 144, 156, 35)))
                .active(|s| s.opacity(0.82))
                .bg_rx(move || {
                    if page.get() != target {
                        Color::TRANSPARENT
                    } else if settings.light.get() {
                        active()
                    } else {
                        base().mix(active(), 0.24)
                    }
                })
                .tooltip(mara::widgets::tooltip(target.label()))
                .test_id(format!("page-{}", target.label()))
                .on_click(move || {
                    if page.get_untracked() != target {
                        page.set(target);
                    }
                })
                .child(glyph(target.icon(), 17.0, ink))
                .child(show(labels, move |_| {
                    text(target.label())
                        .font_weight(620)
                        .color_rx(ink)
                        .ellipsis(true)
                }))
        }))
}

pub fn brand(size: f32) -> Element {
    glyph(
        "M12 2L22 12L12 22L2 12Z M7 12L12 7L17 12L12 17Z",
        size,
        tone(|p| p.accent_text),
    )
}

fn captions(cx: Scope) -> Element {
    let window = mara::try_use_window();
    let min = window.clone();
    let max = window.clone();
    let maximized = max.as_ref().map(WindowHandle::maximized);
    let caption = |name, path, close, restore, run: Box<dyn FnMut()>| {
        let over = cx.signal(false);
        let tint = tone(|p| p.text);
        row()
            .width(46.0)
            .height(36.0)
            .center()
            .role(Role::Button)
            .aria_label(name)
            .focusable(true)
            .hover(move |s| {
                s.bg(if close {
                    Color::hex(0xb32238)
                } else {
                    Color::rgba8(111, 157, 145, 32)
                })
            })
            .active(move |s| {
                s.bg(if close {
                    Color::hex(0x92192c)
                } else {
                    Color::rgba8(111, 157, 145, 56)
                })
            })
            .on_pointer_enter(move |_| over.set(true))
            .on_pointer_leave(move |_| over.set(false))
            .on_click(run)
            .child(dynamic(move |_| {
                let restored = restore && maximized.is_some_and(|max| max.get());
                let path = if restored {
                    "M8 7V3H21V16H17 M3 7H17V21H3Z"
                } else {
                    path
                };
                glyph(path, 13.0, move || {
                    if close && over.get() {
                        Color::WHITE
                    } else {
                        tint()
                    }
                })
            }))
    };
    row()
        .child(titlebar_interactive(caption(
            "Minimize",
            "M4 12H20",
            false,
            false,
            Box::new(move || {
                if let Some(w) = &min {
                    w.minimize();
                }
            }),
        )))
        .child(titlebar_maximize(caption(
            "Maximize or restore",
            "M4 4H20V20H4Z",
            false,
            true,
            Box::new(move || {
                if let Some(w) = &max {
                    w.toggle_maximize();
                }
            }),
        )))
        .child(titlebar_interactive(caption(
            "Close window",
            CLOSE,
            true,
            false,
            Box::new(move || {
                if let Some(w) = &window {
                    w.close();
                }
            }),
        )))
}

fn appearance(s: Settings) -> Element {
    let setting = |label, value: Signal<f32>, from, to, step| {
        column()
            .gap(4.0)
            .child(
                row()
                    .justify(Justify::SpaceBetween)
                    .child(text(label))
                    .child(
                        text_rx(move || format!("{:.1}", value.get()))
                            .color_rx(tone(|p| p.text_muted)),
                    ),
            )
            .child(slider(value).range(from, to).step(step).aria_label(label))
    };
    surface(column())
        .width(276.0)
        .padding(18.0)
        .gap(12.0)
        .child(text("Appearance").font_weight(650).font_size(17.0))
        .child(switch(s.light).label("Light theme").test_id("theme-switch"))
        .child(
            column()
                .gap(6.0)
                .child(text("Accent"))
                .child(row().gap(6.0).children(ACCENTS.iter().enumerate().map(
                    |(i, &(name, color, _))| {
                        let tint = tone(|p| p.text);
                        row()
                            .center()
                            .cursor(CursorIcon::Pointer)
                            .focusable(true)
                            .role(Role::Button)
                            .width(48.0)
                            .height(28.0)
                            .aria_label(name)
                            .tooltip(mara::widgets::tooltip(name))
                            .radius_rx(s.radius)
                            .hover(|s| s.bg(Color::rgba8(120, 166, 152, 32)))
                            .border_rx(move || {
                                (
                                    1.0,
                                    if s.accent.get() == i {
                                        tint()
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                )
                            })
                            .child(
                                svg_path("M12 2L22 12L12 22L2 12Z")
                                    .view_box(0.0, 0.0, 24.0, 24.0)
                                    .fill(Color::hex(color))
                                    .size(14.0),
                            )
                            .on_click(move || s.accent.set(i))
                    },
                ))),
        )
        .child(setting("Corner radius", s.radius, 2.0, 16.0, 1.0))
        .child(setting("Text size", s.text_size, 11.0, 16.0, 1.0))
        .child(setting("Density", s.density, 0.8, 1.2, 0.1))
        .child(switch(s.reduced).label("Reduce motion"))
}

#[derive(Clone, Copy)]
enum Command {
    Open(Page),
    Theme,
    Motion,
}

impl Command {
    fn label(self) -> &'static str {
        match self {
            Self::Open(p) => p.label(),
            Self::Theme => "Toggle light theme",
            Self::Motion => "Toggle reduced motion",
        }
    }

    fn run(self, page: Signal<Page>, s: Settings, toasts: Toasts) {
        match self {
            Self::Open(target) => {
                if page.get_untracked() != target {
                    page.set(target);
                }
            }
            Self::Theme => {
                s.light.update(|v| *v = !*v);
            }
            Self::Motion => {
                s.reduced.update(|v| *v = !*v);
                toasts.show(toast(if s.reduced.get_untracked() {
                    "Motion reduced"
                } else {
                    "System motion restored"
                }));
            }
        }
    }
}

fn fuzzy(query: &str, label: &str) -> Option<usize> {
    let mut from = label.bytes().enumerate();
    let mut score = 0;
    for ch in query.bytes().filter(|ch| !ch.is_ascii_whitespace()) {
        let (i, _) = from.find(|(_, letter)| letter.eq_ignore_ascii_case(&ch))?;
        score += i;
    }
    Some(score)
}

fn commands(
    cx: Scope,
    page: Signal<Page>,
    s: Settings,
    open: Signal<bool>,
    query: Signal<String>,
    toasts: Toasts,
) -> Element {
    let results = cx.memo(move || {
        let mut matches: Vec<_> = Page::ALL
            .iter()
            .copied()
            .map(Command::Open)
            .chain([Command::Theme, Command::Motion])
            .filter_map(|command| {
                fuzzy(&query.get(), command.label()).map(|score| (score, command))
            })
            .collect();
        matches.sort_by_key(|(score, _)| *score);
        matches
            .into_iter()
            .map(|(_, c)| c.label())
            .collect::<Vec<_>>()
    });
    let execute = move |label| {
        if let Some(c) = Page::ALL
            .iter()
            .copied()
            .map(Command::Open)
            .chain([Command::Theme, Command::Motion])
            .find(|c| c.label() == label)
        {
            open.set(false);
            c.run(page, s, toasts);
        }
    };
    surface(column())
        .width(456.0)
        .max_width(pct(90.0))
        .padding(16.0)
        .gap(10.0)
        .child(
            text_input(query)
                .placeholder("Go to a page or run an action")
                .autofocus()
                .test_id("command-query")
                .on_key_down(move |e| {
                    if e.key().is_some_and(|k| k.code == KeyCode::Enter)
                        && let Some(label) = results.with_untracked(|items| items.first().copied())
                    {
                        execute(label);
                        e.prevent_default();
                        e.stop_propagation();
                    }
                }),
        )
        .child(dynamic(move |_| {
            let found = results.get();
            let list = column()
                .max_height(380.0)
                .overflow_y(Overflow::Scroll)
                .gap(4.0);
            if found.is_empty() {
                list.child(muted("No matching commands").padding(8.0))
            } else {
                list.children(
                    found
                        .into_iter()
                        .map(|label| button(label).ghost().on_click(move || execute(label))),
                )
            }
        }))
}
