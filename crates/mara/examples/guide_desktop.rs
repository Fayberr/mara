//! Start with the system, links that open the app, a tray icon that changes, the last place.

use mara::desktop::{
    MenuItem, ProgressState, Result, RgbaIcon, SingleInstance, Taskbar, TrayConfig, TrayEvent,
    TrayIcon, WindowPlacement, autostart, deeplink, event_channel, format_placement,
    parse_placement,
};
use mara::prelude::*;
use std::path::Path;
use std::rc::Rc;

const APP_ID: &str = "com.example.notes";

/// A switch in the settings. The system keeps the answer, not the app.
fn start_with_system(cx: Scope) -> Element {
    let on = cx.signal(autostart::is_autostart_enabled(APP_ID).unwrap_or(false));
    switch(on)
        .label("Start when I sign in")
        .on_change(move |wanted| {
            let done = std::env::current_exe().map_err(Into::into).and_then(|exe| {
                autostart::set_autostart(APP_ID, "Notes", &exe, &["--in-tray"], wanted)
            });
            if let Err(error) = done {
                eprintln!("autostart: {error}");
                on.set(!wanted);
            }
        })
        .into_element()
}

/// Opens `notes://tea` links, also while the app already runs.
/// `None` means that another one runs and got the link: then end this one.
fn follow_links(cx: Scope, open: impl Fn(&str) + 'static) -> Result<Option<SingleInstance>> {
    let (sender, later) = event_channel::<Vec<String>>(cx);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(only) = SingleInstance::acquire(APP_ID, &args, sender)? else {
        return Ok(None);
    };
    if !deeplink::is_scheme_registered("notes")? {
        deeplink::register_scheme("notes", "Notes", &std::env::current_exe()?)?;
    }
    let follow = move |args: Vec<String>| {
        // Anybody can write a link, so it only ever names something to show.
        if let Some(name) = args.iter().find_map(|a| a.strip_prefix("notes://")) {
            open(name);
        }
    };
    follow(args);
    later.on_event(cx, follow);
    Ok(Some(only))
}

/// A tray icon that follows the app.
fn tray(cx: Scope, unread: Signal<u32>, paused: Signal<bool>) -> Result<()> {
    let menu = |paused: bool| {
        vec![
            MenuItem::action("read", "Mark all as read"),
            MenuItem::Separator,
            MenuItem::check("pause", "Pause", paused),
        ]
    };
    let blue = RgbaIcon::solid(32, Color::hex(0x2563eb));
    let gray = RgbaIcon::solid(32, Color::hex(0x64748b));
    let (sender, events) = event_channel(cx);
    let icon = TrayIcon::new(
        TrayConfig {
            id: APP_ID.into(),
            title: "Notes".into(),
            tooltip: "Notes".into(),
            icon: blue.clone(),
            overlay_icon: None,
            badge: None,
            menu: menu(false),
        },
        sender,
    )?;
    events.on_event(cx, move |event| match event {
        TrayEvent::MenuClick(id) if id == "read" => {
            unread.set(0);
        }
        TrayEvent::MenuToggle { id, checked } if id == "pause" => {
            paused.set(checked);
        }
        _ => {}
    });
    // The effect owns the icon, so it stays as long as the view.
    cx.effect(move || {
        let (unread, paused) = (unread.get(), paused.get());
        let _ = icon.set_icon(if paused { gray.clone() } else { blue.clone() });
        let _ = icon.set_badge(Some(unread).filter(|n| *n > 0));
        let _ = icon.set_tooltip(&format!("Notes, {unread} unread"));
        let _ = icon.set_menu(menu(paused));
    });
    Ok(())
}

/// A number and a progress bar on the button in the taskbar.
fn taskbar(cx: Scope, hwnd: Option<isize>, unread: Signal<u32>, done: Signal<f32>) -> Result<()> {
    let bar = Rc::new(Taskbar::new("com.example.notes.desktop", hwnd)?);
    let badge = bar.clone();
    cx.effect(move || badge.set_badge(Some(unread.get())));
    cx.effect(move || match done.get() {
        share if share < 1.0 => bar.set_progress(ProgressState::Normal, share),
        _ => bar.set_progress(ProgressState::None, 0.0),
    });
    Ok(())
}

/// Writes down where the window is, once it has rested there for half a second.
fn remember_place(cx: Scope, file: &'static Path) {
    let window = use_window();
    let (bounds, maximized) = (window.bounds(), window.maximized());
    let mut waiting: Option<TimerHandle> = None;
    cx.effect(move || {
        let (now, maximized) = (bounds.get(), maximized.get());
        if let Some(earlier) = waiting.take() {
            earlier.cancel();
        }
        waiting = Some(cx.timeout(ms(500), move || {
            // Without a position, as on Wayland, the size is still worth keeping.
            let (x, y) = now.position.unwrap_or_default();
            let text = format_placement(&WindowPlacement {
                x,
                y,
                width: now.size.width.round() as u32,
                height: now.size.height.round() as u32,
                maximized,
            });
            if let Err(error) = std::fs::write(file, text) {
                eprintln!("window place: {error}");
            }
        }));
    });
}

/// The window as it was last, or as on the first day.
fn window(file: &Path) -> Window {
    let window = Window::new("Notes").size(760.0, 480.0);
    let text = std::fs::read_to_string(file).unwrap_or_default();
    match parse_placement(&text) {
        Some(place) => window
            .bounds(WindowBounds {
                position: Some((place.x, place.y)),
                size: Size::new(place.width as f32, place.height as f32),
            })
            .maximized(place.maximized),
        None => window,
    }
}

fn main() -> mara::Result<()> {
    let file = Path::new("notes-window.json");
    App::new()
        .window(window(file), move |cx| {
            let unread = cx.signal(3);
            let paused = cx.signal(false);
            let shown = cx.signal(String::from("All notes"));
            let window = use_window();
            remember_place(cx, file);
            let only = follow_links(cx, move |name| {
                shown.set(name.trim_end_matches('/').to_owned());
                window.bring_to_front();
            });
            match only {
                Ok(Some(only)) => cx.provide_context(Rc::new(only)),
                Ok(None) => use_window().close(),
                Err(error) => eprintln!("links: {error}"),
            }
            if let Err(error) = tray(cx, unread, paused) {
                eprintln!("tray: {error}");
            }
            // See the guide for where the number comes from on Windows.
            if let Err(error) = taskbar(cx, None, unread, cx.signal(0.4)) {
                eprintln!("taskbar: {error}");
            }
            column()
                .padding(24.0)
                .gap(12.0)
                .child(text_rx(shown))
                .child(start_with_system(cx))
        })
        .run()
}
