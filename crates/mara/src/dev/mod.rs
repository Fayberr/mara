//! The running app's part of `mara-dev`, compiled only with the `dev` feature.
//!
//! One [`Dev`] per UI thread holds what a previous process left behind, the
//! connection to the supervisor, and the signals that changes are told through.

mod overlay;
mod reload;
mod ui_state;
mod window;

pub(crate) use overlay::attach as attach_overlay;
pub(crate) use reload::live;
pub use reload::tweak;
pub(crate) use window::{WindowDev, install};

use crate::keep::{Keep, decode, encode};
use mara_dev::client::{Commands, Link, State};
use mara_dev::proto;
use mara_reactive::{Scope, Sender, Signal, channel, on_cleanup};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Mutex;

/// What the build overlay shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Problem {
    pub title: String,
    pub body: String,
}

pub(crate) struct Dev {
    /// `None` when the app was not started by `mara-dev`.
    pub link: Option<Link>,
    /// What the previous process left. Values are taken out as they are used.
    pub previous: RefCell<State>,
    /// Kept names alive now, with how often each is in use.
    names: RefCell<HashMap<String, u32>>,
    /// Values whose signal was just disposed. A rebuild takes them again; the
    /// rest are forgotten after the frame.
    parked: RefCell<HashMap<String, String>>,
    /// Owns the signals below, for the life of the thread.
    scope: Scope,
    /// Counts tweak changes. Reactive readers of a tweak subscribe to it.
    pub revision: Signal<u64>,
    /// Counts the changes that rebuild [`live`](crate::live) views.
    pub rebuild: Signal<u64>,
    pub problem: Signal<Option<Problem>>,
    pub live_views: Cell<u32>,
    /// Inside the builder of a `live` view.
    pub in_live: Cell<bool>,
    /// Building views, as opposed to handling an event.
    pub mounting: Cell<bool>,
    /// Tweak sites read outside a reactive closure and outside `live`.
    pub fixed: RefCell<HashSet<(std::path::PathBuf, u32, u32)>>,
    /// A tweak changed and the next frame shows it.
    pub tweaked: Cell<bool>,
}

thread_local! {
    static DEV: OnceCell<Rc<Dev>> = const { OnceCell::new() };
}

/// This thread's dev state, set up on first use.
pub(crate) fn dev() -> Rc<Dev> {
    DEV.with(|cell| cell.get_or_init(Dev::start).clone())
}

impl Dev {
    fn start() -> Rc<Dev> {
        let scope = Scope::new_root();
        // Only the process's first UI thread talks to the supervisor.
        static CONNECTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let connection = if CONNECTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            None
        } else {
            Link::from_env()
        };
        let (link, commands) = connection.unzip();
        let previous = State::from_env();
        let problem = previous.notice.as_ref().map(|notice| Problem {
            title: "The new build crashed; this is the last good one".to_string(),
            body: notice.clone(),
        });
        let dev = Rc::new(Dev {
            link,
            previous: RefCell::new(previous),
            names: RefCell::default(),
            parked: RefCell::default(),
            scope,
            revision: scope.signal(0),
            rebuild: scope.signal(0),
            problem: scope.signal(problem),
            live_views: Cell::new(0),
            in_live: Cell::new(false),
            mounting: Cell::new(false),
            fixed: RefCell::default(),
            tweaked: Cell::new(false),
        });
        if let Some(commands) = commands {
            dev.listen(commands);
            if let Some(link) = dev.link.clone() {
                report_panics(link);
            }
        } else {
            dev.watch_alone();
        }
        dev
    }

    /// Creates a `mara-reactive` channel whose messages run `receive` on the UI thread.
    fn message_channel(&self, receive: impl Fn(Vec<String>) + 'static) -> Sender<Vec<String>> {
        let (tx, mut rx) = channel::<Vec<String>>();
        self.scope.spawn(async move {
            while let Some(message) = rx.recv().await {
                mara_reactive::untrack(|| receive(message));
            }
        });
        tx
    }

    fn listen(&self, commands: Commands) {
        let tx = self.message_channel(reload::apply_command);
        std::thread::spawn(move || {
            for message in commands {
                let kind = message.first().map(String::as_str);
                if kind == Some(proto::HANDOFF) {
                    // Handled here so that it works while the UI thread cannot
                    // take a frame, such as when the window is minimized.
                    window::hand_over(&message[1..]);
                } else if kind.is_some() && tx.send(message).is_err() {
                    break;
                }
            }
        });
    }

    /// Without a supervisor, `tweak!` still follows its files.
    fn watch_alone(&self) {
        let tx = self.message_channel(reload::apply_command);
        std::thread::spawn(move || {
            reload::poll_sources(|| tx.send(vec![proto::RELOAD.to_string()]).is_ok());
        });
    }

    pub fn send(&self, fields: &[&str]) {
        if let Some(link) = &self.link {
            link.send(fields);
        }
    }

    /// Tells the supervisor about values that are gone for good.
    pub fn forget_parked(&self) {
        let parked: Vec<String> = self.parked.borrow_mut().drain().map(|(n, _)| n).collect();
        for name in parked {
            if !self.names.borrow().contains_key(&name) {
                self.send(&[proto::FORGET, &name]);
            }
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Nothing that can panic runs under these locks.
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Sends a panic to the supervisor, which shows it over the last good window.
fn report_panics(link: Link) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        link.send(&[proto::PANIC, &info.to_string()]);
        previous(info);
    }));
}

#[track_caller]
pub(crate) fn keep<T: Keep + 'static>(cx: Scope, name: &str, initial: T) -> Signal<T> {
    let dev = dev();
    let parked = dev.parked.borrow_mut().remove(name);
    let text = parked.or_else(|| dev.previous.borrow_mut().values.remove(name));
    let value = match text {
        Some(text) => decode(&text).unwrap_or_else(|| {
            eprintln!("mara-dev: kept value \"{name}\" changed its type, using the initial value");
            initial
        }),
        None => initial,
    };
    let users = {
        let mut names = dev.names.borrow_mut();
        let users = names.entry(name.to_string()).or_default();
        *users += 1;
        *users
    };
    if users > 1 {
        eprintln!(
            "mara-dev: two signals are kept as \"{name}\"; only one value survives a restart"
        );
    }
    let signal = cx.signal(value);
    let last = Rc::new(RefCell::new(String::new()));
    let (link, owned, latest) = (dev.link.clone(), name.to_string(), last.clone());
    cx.effect(move || {
        let text = signal.with(encode);
        if let Some(link) = &link {
            link.send(&[proto::KEEP, &owned, &text]);
        }
        *latest.borrow_mut() = text;
    });
    let owned = name.to_string();
    with_cleanup(cx, move || {
        let mut names = dev.names.borrow_mut();
        if let Some(users) = names.get_mut(&owned) {
            *users -= 1;
            if *users == 0 {
                names.remove(&owned);
            }
        }
        drop(names);
        dev.parked.borrow_mut().insert(owned, last.take());
    });
    signal
}

/// Says whether views are being built, which is when a `tweak!` read outside a
/// reactive closure leaves something stale behind.
pub(crate) fn mounting(on: bool) {
    dev().mounting.set(on);
}

fn with_cleanup(cx: Scope, run: impl FnOnce() + 'static) {
    mara_reactive::with_owner(cx, || on_cleanup(run));
}
