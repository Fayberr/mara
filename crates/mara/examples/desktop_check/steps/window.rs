//! Steps about the window itself: its bar and edges, full screen, a small one on top, and the
//! second screen.

use crate::session::*;
use crate::win::{self, Place};
use mara::prelude::*;
use mara::types::IntRect;
use std::time::Duration;

/// Which half of the screen a window was snapped to.
pub fn snapped(p: &Place) -> Option<&'static str> {
    let near = |a: i32, b: i32| (a - b).abs() as f32 <= 16.0 * p.scale;
    let (w, area) = (p.window, p.work);
    let high = near(w.y, area.y) && near(w.bottom(), area.bottom());
    let part = w.width as f32 / area.width.max(1) as f32;
    if p.maximized || !high || !(0.2..0.8).contains(&part) {
        return None;
    }
    match (near(w.x, area.x), near(w.right(), area.right())) {
        (true, false) => Some("left"),
        (false, true) => Some("right"),
        _ => None,
    }
}

/// Which edges were pulled between two looks. Empty if the window was moved as a whole.
pub fn pulled(before: IntRect, after: IntRect) -> Vec<&'static str> {
    let moved = |a: i32, b: i32| (a - b).abs() > 1;
    let sides = [
        ("left", moved(before.x, after.x)),
        ("right", moved(before.right(), after.right())),
        ("top", moved(before.y, after.y)),
        ("bottom", moved(before.bottom(), after.bottom())),
    ];
    let pulled: Vec<_> = sides.iter().filter(|s| s.1).map(|s| s.0).collect();
    // One hand pulls one side or one corner.
    let both = |a, b| pulled.contains(&a) && pulled.contains(&b);
    match both("left", "right") || both("top", "bottom") {
        true => Vec::new(),
        false => pulled,
    }
}

/// What a maximized window has to fill: the screen without the taskbar. Where a taskbar hides itself
/// Mara leaves one pixel at that edge, or the taskbar could not be called up any more.
pub fn room(work: IntRect, hides_at: [bool; 4]) -> IntRect {
    let [left, top, right, bottom] = hides_at.map(i32::from);
    IntRect::from_ltrb(
        work.x + left,
        work.y + top,
        work.right() - right,
        work.bottom() - bottom,
    )
}

pub fn words_of(r: IntRect) -> String {
    format!("{} x {} at {}, {}", r.width, r.height, r.x, r.y)
}

pub fn edges(cx: Scope, probe: Probe) -> Element {
    for (key, label) in [
        ("move", "Move the window by its title bar"),
        (
            "maximize",
            "Double click the title bar: the window fills the screen",
        ),
        ("restore", "Double click again: the window is as before"),
        (
            "light",
            "Rest the pointer on the middle one of the three buttons: it lights up",
        ),
        ("layouts", "And Windows shows its layouts below it"),
        (
            "snap",
            "Pull the window against the left or right side of the screen until it takes half of it",
        ),
        (
            "minimize",
            "Put the window away with the left one of the three buttons, and get it back from the taskbar",
        ),
        (
            "edges",
            "Pull at all four edges: left, right, top and bottom",
        ),
    ] {
        probe.expect(key, label);
    }
    if let Some(window) = try_use_window() {
        watch_hidden(cx, window.occluded(), move |hidden| match hidden {
            true => probe.event("put away"),
            false => probe.ok("minimize", ""),
        });
    }
    rest_on_maximize(cx, probe);
    let mut last: Option<Place> = None;
    let mut normal: Option<IntRect> = None;
    let mut done: Vec<&str> = Vec::new();
    watch(cx, 150, move || {
        let Some(now) = here() else { return };
        let Some(before) = last.replace(now) else {
            probe.info("window at the start", words_of(now.window));
            return;
        };
        if now == before {
            return;
        }
        if now.minimized || before.minimized {
            return;
        }
        if now.maximized != before.maximized {
            probe.event(if now.maximized {
                "maximized"
            } else {
                "no longer maximized"
            });
            if now.maximized {
                normal = Some(before.window);
                // The frame of a maximized window hangs over the edges, its content must not.
                let hides_at = win::window(TITLE).map(win::taskbar_hides_at);
                let room = room(now.work, hides_at.unwrap_or_default());
                let fits = now.content == room;
                let text = format!("content {}", words_of(now.content));
                let more = match (fits, room == now.work) {
                    (true, true) => String::new(),
                    (true, false) => ", one pixel is left for the hidden taskbar".into(),
                    (false, _) => format!(", expected {}", words_of(room)),
                };
                probe.judge("maximize", fits, text + &more);
            } else if let Some(normal) = normal {
                let text = match now.window == normal {
                    true => String::new(),
                    // Pulling the bar also ends it, and then another place is right.
                    false => format!("{}, before {}", words_of(now.window), words_of(normal)),
                };
                probe.judge("restore", now.window.width == normal.width, text);
            }
            return;
        }
        if now.maximized {
            return;
        }
        if let Some(side) = snapped(&now) {
            probe.ok("snap", format!("{side}, {}", words_of(now.window)));
            return;
        }
        if snapped(&before).is_some() {
            return;
        }
        let (a, b) = (before.window, now.window);
        if (a.width, a.height) == (b.width, b.height) {
            probe.ok("move", "");
            return;
        }
        for side in pulled(a, b) {
            if !done.contains(&side) {
                done.push(side);
                probe.event(format!("pulled {side}: {}", words_of(b)));
            }
        }
        if done.len() == 4 {
            probe.ok("edges", "");
        }
    });
    // The window itself is what is tried here.
    show(|| false, |_| column())
}

/// Measures what happens while the pointer rests on the maximize button. If nothing does, the file
/// tells whose fault it is: Windows asks the window what is there and gets another answer, another
/// window is in between, or the answer is right and Windows still shows nothing.
fn rest_on_maximize(cx: Scope, probe: Probe) {
    const LOOK: u64 = 150;
    // The layouts appear after about half a second.
    const RESTED: u32 = 1500 / LOOK as u32;
    let mut at = None;
    let mut looks = 0;
    watch(cx, LOOK, move || {
        let Some(now) = win::window(TITLE).and_then(win::under_pointer) else {
            return;
        };
        if at.replace(now.at) != Some(now.at) {
            looks = 0;
            return;
        }
        looks += 1;
        let lit = probe.session.on_maximize.get_untracked();
        // Either side may be the one that is wrong.
        if looks != RESTED || !(now.maximize || lit) {
            return;
        }
        probe.judge("light", lit, "");
        probe.judge("layouts", now.other_below, "");
        probe.event(format!("rested on the maximize button: {}", now.words));
    });
}

/// Switches full screen, or sets it, and measures the result a moment later.
pub fn set_full(session: Session, window: Option<&WindowHandle>, on: Option<bool>, by: &str) {
    let on = on.unwrap_or(!session.full.get_untracked());
    let before = here();
    session.full.set(on);
    if let Some(window) = window {
        window.set_fullscreen(on);
    }
    let probe = Probe { session, step: 1 };
    if session.current.get_untracked() != probe.step {
        return;
    }
    probe.event(format!("{} by {by}", if on { "on" } else { "off" }));
    let by_key = by == "F11";
    let Some(before) = before else { return };
    let was = session.record.with_untracked(|r| {
        let check = r.check(probe.step, "place before");
        check.map(|c| c.detail.clone())
    });
    let about = format!(
        "{}{}",
        if before.maximized { "maximized, " } else { "" },
        words_of(before.window)
    );
    if on {
        probe.info("place before", about);
    }
    // Not in the scope of the button, which full screen replaces by another one.
    session.scope.spawn(async move {
        // Windows may animate the change.
        sleep(Duration::from_millis(700)).await;
        let Some(now) = here().filter(|_| session.full.get_untracked() == on) else {
            return;
        };
        if on {
            let covered = win::window(TITLE).and_then(win::covers_taskbar);
            let fills = now.content == now.monitor;
            let text = format!(
                "content {}, screen {}{}",
                words_of(now.content),
                words_of(now.monitor),
                match covered {
                    Some(true) => ", the taskbar is covered",
                    Some(false) => ", the taskbar is NOT covered",
                    None => "",
                }
            );
            let good = fills && covered != Some(false);
            probe.judge(if by_key { "key" } else { "button" }, good, text.clone());
            if before.maximized {
                probe.judge("maximized", good, text);
            }
            return;
        }
        let maximized = if now.maximized { "maximized, " } else { "" };
        let text = format!("{maximized}{}", words_of(now.window));
        let Some(was) = was else { return };
        let same = was == text;
        probe.judge(
            "back",
            same,
            if same {
                text
            } else {
                format!("{text}, before {was}")
            },
        );
    });
}

pub fn full_screen(cx: Scope, probe: Probe) -> Element {
    let session = probe.session;
    for (key, label) in [
        (
            "button",
            "Full screen with the button covers the whole screen",
        ),
        (
            "key",
            "Full screen with the key F11 covers the whole screen",
        ),
        ("back", "Afterwards the window is where it was"),
        (
            "maximized",
            "The same with a window that was as large as possible",
        ),
    ] {
        probe.expect(key, label);
    }
    let window = try_use_window();
    // Leaving the step leaves full screen too.
    let leaving = window.clone();
    cx.on_cleanup(move || {
        if session.full.try_get() == Some(true) {
            session.full.set(false);
            if let Some(window) = &leaving {
                window.set_fullscreen(false);
            }
        }
    });
    let press = move || set_full(session, window.as_ref(), None, "the button");
    line()
        .child(show_else(
            session.full,
            {
                let press = press.clone();
                move |_| {
                    button("Leave full screen")
                        .large()
                        .primary()
                        .on_click(press.clone())
                }
            },
            move |_| {
                button("Full screen")
                    .large()
                    .primary()
                    .on_click(press.clone())
            },
        ))
        .child(hint("or the key F11, and Esc to leave"))
}

const SMALL: &str = "Small window";

fn small_view(theme: Signal<Theme>) -> impl FnOnce(Scope) -> Element {
    move |_| {
        let window = try_use_window();
        themed(theme, move |_| {
            let close = window.clone();
            titlebar_drag(
                column()
                    .full()
                    .padding(18.0)
                    .gap(10.0)
                    .justify(Justify::SpaceBetween)
                    .bg_rx(tone(|p| p.surface))
                    .child(words("I stay above other programs. Pull me anywhere."))
                    .child(row().child(titlebar_interactive(row().child(
                        button("Close me").on_click(move || {
                            if let Some(window) = &close {
                                window.close();
                            }
                        }),
                    )))),
            )
        })
    }
}

pub fn small(cx: Scope, probe: Probe) -> Element {
    for (key, label) in [
        ("open", "The small window opens"),
        ("above", "It stays above while another program is used"),
        ("move", "It can be moved"),
        ("close", "It closes with its button"),
    ] {
        probe.expect(key, label);
    }
    let theme = use_theme();
    let shown = cx.signal(None::<mara::WindowId>);
    let close = move || {
        if let Some(id) = shown.try_get().flatten() {
            // It may be closed already.
            let _ = mara::close_window(id);
        }
    };
    cx.on_cleanup(close);
    let open = move || {
        close();
        let window = Window::new(SMALL)
            .size(300.0, 160.0)
            .resizable(false)
            .frameless(true)
            .always_on_top(true)
            .bg(theme.with_untracked(|t| t.colors.surface));
        match mara::open_window(window, small_view(theme)) {
            Ok(id) => {
                shown.set(Some(id));
                probe.event("opened");
            }
            Err(error) => probe.differs("open", error.to_string()),
        }
    };
    let mut first: Option<Place> = None;
    watch(cx, 200, move || {
        let found = win::window(SMALL);
        let Some((window, now)) = found.and_then(|w| Some((w, win::place(w)?))) else {
            if first.take().is_some() {
                probe.ok("close", "");
            }
            return;
        };
        let start = *first.get_or_insert(now);
        let about = format!("{} at {:.0} %", words_of(now.window), now.scale * 100.0);
        if start == now {
            probe.judge("open", now.topmost, about);
        } else if (start.window.x, start.window.y) != (now.window.x, now.window.y) {
            probe.ok("move", "");
        }
        if let Some(above) = win::above_other_program(window) {
            probe.judge("above", above, "");
        }
    });
    line().child(
        button("Open the small window")
            .large()
            .primary()
            .on_click(open),
    )
}

/// Notes a visit to another screen. Returns its number if the window is on another one than at
/// the first call.
pub fn other_screen() -> impl FnMut() -> Option<Place> {
    let mut first: Option<IntRect> = None;
    move || {
        let now = here()?;
        let first = *first.get_or_insert(now.monitor);
        (first != now.monitor).then_some(now)
    }
}

pub fn second_screen(cx: Scope, probe: Probe) -> Element {
    let session = probe.session;
    let window = try_use_window();
    for (key, label) in [
        ("there", "The window fits the other screen"),
        ("back", "Back on the first screen it has its old size"),
    ] {
        probe.expect(key, label);
    }
    let start = window.as_ref().map(|w| w.size().get_untracked());
    let mut away = other_screen();
    let mut visited = false;
    let mut steady = None;
    let handle = window.clone();
    watch(cx, 300, move || {
        let (Some(window), Some(start), Some(now)) = (&handle, start, here()) else {
            return;
        };
        let other = away();
        // Only once it rests: while it is pulled across the edge, sizes still change.
        if steady.replace(now) != Some(now) || now.maximized || now.minimized {
            return;
        }
        let (size, scale) = (
            window.size().get_untracked(),
            window.scale_factor().get_untracked(),
        );
        let real = (now.content.width as f32, now.content.height as f32);
        let fits = (size.width * scale - real.0).abs() <= 1.0
            && (size.height * scale - real.1).abs() <= 1.0
            && scale == now.scale;
        let same = (size.width - start.width).abs() <= 2.0;
        let text = format!(
            "{:.0} %, {:.0} x {:.0} (at the start {:.0} x {:.0}), {} x {} real pixels",
            scale * 100.0,
            size.width,
            size.height,
            start.width,
            start.height,
            real.0,
            real.1
        );
        if other.is_some() {
            visited = true;
            probe.judge("there", fits && same, text);
        } else if visited {
            probe.judge("back", fits && same, text);
        }
    });
    let scale = window.map(|w| w.scale_factor());
    let one = move || session.screens.with(|s| s.len() == 1);
    // Every line is one real pixel wide: a blurred picture turns it into gray.
    let ink = tone(|p| p.text);
    let lines = canvas(move |p, size| {
        let scale = scale.map_or(1.0, |s| s.get());
        let ink = ink();
        for i in 0..(size.width * scale / 2.0) as u32 {
            let x = (i * 2) as f32 / scale;
            p.fill_rect(Rect::new(x, 0.0, 1.0 / scale, size.height), ink);
        }
    });
    column()
        .gap(14.0)
        .child(show(one, |_| {
            words("There is only one screen here, so this step can be skipped.").bold()
        }))
        .child(
            panel()
                .child(text("Ten small letters: abcdefghij").font_size(10.0))
                .child(text("Twelve: The quick brown fox jumps over the lazy dog").font_size(12.0))
                .child(text("Twenty: 0123456789").font_size(20.0))
                .child(
                    row()
                        .gap(14.0)
                        .align(Align::Center)
                        .child(lines.width(120.0).height(32.0))
                        .child(
                            hint("Fine upright lines, all equally dark")
                                .grow(1.0)
                                .min_width(0.0),
                        ),
                ),
        )
}
