//! The parts that talk to the desktop.

use super::{Target, follow, parse_link};
use crate::store::{Client, Notice};
use mara::desktop::{
    EventRx, MenuItem, Notification, NotificationEvent, Notifier, RgbaIcon, SingleInstance,
    TrayConfig, TrayEvent, TrayIcon, WindowPlacement, event_channel, load_placement,
    save_placement,
};
use mara::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "dev.alder.Messenger";

/// Held while the app runs.
pub struct Guard {
    _instance: Option<SingleInstance>,
    arguments: Option<EventRx<Vec<String>>>,
}

/// Takes the single instance lock. `None` means another instance runs and has
/// been given the arguments.
pub fn claim(cx: Scope, args: &[String]) -> Option<Guard> {
    let (tx, rx) = event_channel::<Vec<String>>(cx);
    match SingleInstance::acquire(APP_ID, args, tx) {
        Ok(Some(instance)) => Some(Guard {
            _instance: Some(instance),
            arguments: Some(rx),
        }),
        Ok(None) => None,
        // Without the lock the app still works.
        Err(error) => {
            eprintln!("messenger: no single instance lock: {error}");
            Some(Guard {
                _instance: None,
                arguments: None,
            })
        }
    }
}

impl Guard {
    /// The arguments of later launches, for [`attach`].
    pub fn launches(&mut self) -> Option<Launches> {
        self.arguments.take()
    }
}

/// The arguments of later launches.
pub type Launches = EventRx<Vec<String>>;

/// A later launch brings the window back and follows its link, if it has one.
fn second_launch(cx: Scope, client: Client, window: Option<WindowHandle>, rx: Launches) {
    rx.on_event(cx, move |args: Vec<String>| {
        if let Some(window) = &window {
            window.bring_to_front();
        }
        if let Some(target) = args.iter().find_map(|a| parse_link(a)) {
            follow(cx, client, target);
        }
    });
}

fn state_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("alder-messenger").join("window.txt"))
}

/// Opens `window` the way it was last closed, if that is remembered.
pub fn restore(window: Window) -> Window {
    let Some(saved) = state_file().and_then(|path| load_placement(&path).ok().flatten()) else {
        return window;
    };
    window
        .bounds(WindowBounds {
            position: (saved.x != UNKNOWN).then_some((saved.x, saved.y)),
            size: Size::new(saved.width.max(480) as f32, saved.height.max(420) as f32),
        })
        .maximized(saved.maximized)
}

/// The saved `x` where the system does not say where a window is.
const UNKNOWN: i32 = i32::MIN;

/// Saves where the window is whenever it settles.
pub fn remember(cx: Scope) {
    let Some(window) = try_use_window() else {
        return;
    };
    let (bounds, maximized) = (window.bounds(), window.maximized());
    let pending = Rc::new(RefCell::new(None::<mara::reactive::TimerHandle>));
    cx.effect(move || {
        let (bounds, maximized) = (bounds.get(), maximized.get());
        if let Some(timer) = pending.borrow_mut().take() {
            timer.cancel();
        }
        let timer = cx.timeout(Duration::from_millis(600), move || {
            let Some(path) = state_file() else {
                return;
            };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let (x, y) = bounds.position.unwrap_or((UNKNOWN, UNKNOWN));
            let place = WindowPlacement {
                x,
                y,
                width: bounds.size.width.max(0.0).round() as u32,
                height: bounds.size.height.max(0.0).round() as u32,
                maximized,
            };
            if let Err(error) = save_placement(&path, &place) {
                eprintln!("messenger: window place not saved: {error}");
            }
        });
        *pending.borrow_mut() = Some(timer);
    });
}

fn mark() -> RgbaIcon {
    RgbaIcon::solid(32, Color::hex(0x9c4526))
}

/// Tray icon with a count of mentions, system notifications while the window
/// is in the background, and the ways back to the window.
pub fn attach(cx: Scope, client: Client, launches: Option<Launches>) {
    let window = try_use_window();
    if let Some(rx) = launches {
        second_launch(cx, client, window.clone(), rx);
    }
    tray(cx, client, window.clone());
    notifications(cx, client, window);
}

fn tray(cx: Scope, client: Client, window: Option<WindowHandle>) {
    let (tx, rx) = event_channel::<TrayEvent>(cx);
    let config = TrayConfig {
        id: APP_ID.into(),
        title: "Alder".into(),
        tooltip: "Alder".into(),
        icon: mark(),
        overlay_icon: None,
        badge: None,
        menu: vec![
            // Some panels open the menu on a click instead of reporting it.
            MenuItem::action("show", "Show Alder"),
            MenuItem::check("quiet", "Pause notifications", false),
            MenuItem::Separator,
            MenuItem::action("quit", "Quit Alder"),
        ],
    };
    let icon = match TrayIcon::new(config, tx) {
        Ok(icon) => Rc::new(icon),
        Err(error) => {
            eprintln!("messenger: no tray icon: {error}");
            return;
        }
    };
    rx.on_event(cx, move |event| {
        let Some(window) = &window else {
            return;
        };
        match event {
            TrayEvent::Click | TrayEvent::DoubleClick => window.bring_to_front(),
            TrayEvent::MenuClick(id) if id == "show" => window.bring_to_front(),
            TrayEvent::MenuClick(id) if id == "quit" => {
                if let Some(id) = window.id() {
                    let _ = mara::close_window(id);
                }
            }
            TrayEvent::MenuToggle { id, checked } if id == "quiet" => {
                client.settings.desktop_notices.set(!checked);
            }
            _ => {}
        }
    });
    let count = cx.memo(move || {
        client
            .badges
            .with(|b| b.values().map(|b| u32::from(b.mentions)).sum::<u32>())
    });
    cx.effect(move || {
        let n = count.get();
        let _ = icon.set_badge((n > 0).then_some(n));
    });
}

fn notifications(cx: Scope, client: Client, window: Option<WindowHandle>) {
    let (tx, rx) = event_channel::<NotificationEvent>(cx);
    let notifier = match Notifier::new(APP_ID, "Alder", tx) {
        Ok(notifier) => Rc::new(notifier),
        Err(error) => {
            eprintln!("messenger: no notifications: {error}");
            return;
        }
    };
    let shown: Rc<RefCell<HashMap<u32, Target>>> = Rc::default();
    let targets = shown.clone();
    let clicked = window.clone();
    rx.on_event(cx, move |event| {
        if let NotificationEvent::Clicked { id } = event {
            let target = targets.borrow().get(&id).copied();
            if let Some(target) = target {
                follow(cx, client, target);
                if let Some(window) = &clicked {
                    window.bring_to_front();
                }
            }
        }
    });
    cx.effect(move || {
        let Some(Notice {
            channel,
            seq,
            title,
            body,
        }) = client.notice.get()
        else {
            return;
        };
        if client.window_focused.get_untracked() || !client.settings.desktop_notices.get_untracked()
        {
            return;
        }
        if let Some(window) = &window {
            window.request_attention(Attention::Normal);
        }
        let result = notifier.show(&Notification {
            group: Some(format!("channel-{channel}")),
            title: title.to_string(),
            body: body.to_string(),
            silent: !client.settings.sounds.get_untracked(),
            ..Notification::default()
        });
        if let Ok(id) = result {
            let mut shown = shown.borrow_mut();
            if shown.len() > 50 {
                shown.clear();
            }
            let target = Target {
                channel,
                message: Some(seq),
            };
            shown.insert(id, target);
        }
    });
}
