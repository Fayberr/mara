//! Per window: where it is, what to restore into it and what to report from it.

use super::ui_state::{Restore, capture};
use super::{Dev, dev, lock};
use mara_dev::client::WindowPlace;
use mara_dev::os;
use mara_dev::proto;
use mara_platform::WindowId;
use mara_platform::dev::{DevHooks, Geometry, Placement};
use mara_scene::host::WindowContent;
use mara_types::WindowEvent;
use mara_ui::Ui;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Instant;

/// Native handles and focus, readable from the thread that hands over.
struct Native {
    /// Own window handles by index.
    handles: Vec<u64>,
    focused: Option<usize>,
}

static NATIVE: Mutex<Native> = Mutex::new(Native {
    handles: Vec::new(),
    focused: None,
});

/// Gives the keyboard to the new process's window if one of ours has it, then
/// exits, which closes the windows.
pub(super) fn hand_over(new: &[String]) {
    let native = lock(&NATIVE);
    let successor = native.focused.and_then(|i| new.get(i)?.parse::<u64>().ok());
    if let Some(window) = successor {
        os::activate(window);
    }
    for &window in &native.handles {
        os::vanish_quietly(window);
    }
    drop(native);
    std::process::exit(0);
}

/// Windows are numbered as the app declares them; the platform counts from 1.
fn index(id: WindowId) -> usize {
    usize::try_from(id.0.saturating_sub(1)).unwrap_or(usize::MAX)
}

#[derive(Default)]
struct Hooks {
    places: RefCell<HashMap<usize, WindowPlace>>,
    expected: usize,
    shown: Cell<usize>,
}

impl Hooks {
    fn previous(&self, window: usize) -> Option<WindowPlace> {
        let previous = dev().previous.borrow().windows.clone();
        previous.get(&u32::try_from(window).ok()?).copied()
    }

    fn record(&self, window: usize, handle: u64, g: Geometry) {
        let mut places = self.places.borrow_mut();
        let place = places
            .entry(window)
            .or_insert_with(|| self.previous(window).unwrap_or_default());
        // While maximized or minimized, remember where it goes back to.
        if !g.maximized && !g.minimized && g.width > 0 && g.height > 0 {
            (place.x, place.y) = (g.x, g.y);
            (place.width, place.height) = (g.width, g.height);
        }
        place.maximized = g.maximized;
        place.minimized = g.minimized;
        place.handle = handle;
        send(&dev(), window, place);
    }
}

fn send(dev: &Dev, window: usize, place: &WindowPlace) {
    if let (Some(link), Ok(window)) = (&dev.link, u32::try_from(window)) {
        let mut place = *place;
        place.focused = lock(&NATIVE).focused == Some(window as usize);
        link.send_window(window, &place);
    }
}

impl DevHooks for Hooks {
    fn placement(&self, window: WindowId) -> Option<Placement> {
        let place = self.previous(index(window))?;
        Some(Placement {
            geometry: Geometry {
                x: place.x,
                y: place.y,
                width: place.width,
                height: place.height,
                maximized: place.maximized,
                minimized: place.minimized,
            },
            // The old process passes the keyboard on if it still has it.
            active: false,
        })
    }

    fn created(&self, window: WindowId, handle: u64) {
        os::appear_quietly(handle, self.previous(index(window)).is_some());
        let mut native = lock(&NATIVE);
        let i = index(window);
        if i < 1024 {
            if native.handles.len() <= i {
                native.handles.resize(i + 1, 0);
            }
            native.handles[i] = handle;
        }
    }

    fn shown(&self, window: WindowId, handle: u64, geometry: Geometry) {
        let i = index(window);
        if let Some(previous) = self.previous(i) {
            os::place_behind(handle, previous.handle);
        }
        self.record(i, handle, geometry);
        if i < self.expected {
            self.shown.set(self.shown.get() + 1);
            if self.shown.get() == self.expected {
                dev().send(&[proto::READY]);
            }
        }
    }

    fn moved(&self, window: WindowId, handle: u64, geometry: Geometry) {
        self.record(index(window), handle, geometry);
    }
}

thread_local! {
    static HOOKS: RefCell<Option<Rc<Hooks>>> = const { RefCell::new(None) };
}

/// Called by `App::run` with the number of windows it is about to open.
pub(crate) fn install(windows: usize) {
    dev();
    let hooks = Rc::new(Hooks {
        expected: windows,
        ..Hooks::default()
    });
    HOOKS.with(|slot| *slot.borrow_mut() = Some(hooks.clone()));
    mara_platform::dev::set_hooks(hooks);
}

/// The dev state of one window host.
pub(crate) struct WindowDev {
    index: usize,
    restore: Option<Restore>,
    sent: Vec<String>,
    /// Paint passes and focus at the last capture.
    seen: (u64, Option<mara_ui::NodeId>),
    rebuild: u64,
}

impl WindowDev {
    pub(crate) fn new(id: WindowId) -> Self {
        let dev = dev();
        let index = index(id);
        let key = u32::try_from(index).unwrap_or(u32::MAX);
        let previous = dev.previous.borrow_mut().ui.remove(&key);
        WindowDev {
            index,
            restore: previous.as_deref().and_then(Restore::new),
            sent: Vec::new(),
            seen: (0, None),
            rebuild: dev.rebuild.get_untracked(),
        }
    }

    pub(crate) fn event(&mut self, event: &WindowEvent) {
        if let &WindowEvent::Focused(focused) = event {
            let mut native = lock(&NATIVE);
            if focused {
                native.focused = Some(self.index);
            } else if native.focused == Some(self.index) {
                native.focused = None;
            }
            drop(native);
            let hooks = HOOKS.with(|slot| slot.borrow().clone());
            if let Some(hooks) = hooks
                && let Some(place) = hooks.places.borrow().get(&self.index)
            {
                send(&dev(), self.index, place);
            }
        }
    }

    /// Runs before the host takes its frame: brings the window up to date, puts
    /// saved state back and reports what changed.
    pub(crate) fn frame(&mut self, ui: &mut Ui, now: Instant) {
        let dev = dev();
        dev.mounting.set(true);
        let _ = ui.frame(now);
        // A live view was rebuilt: what it lost is what was last reported.
        let rebuild = dev.rebuild.get_untracked();
        if rebuild != self.rebuild {
            self.rebuild = rebuild;
            self.restore = Restore::new(&self.sent.join("\n"));
        }
        if let Some(restore) = &mut self.restore {
            restore.apply(ui);
            let _ = ui.frame(now);
            if restore.done() {
                self.restore = None;
            }
        }
        dev.mounting.set(false);
        dev.forget_parked();
        if dev.tweaked.replace(false) {
            dev.send(&[proto::TWEAKED]);
        }
        let seen = (ui.stats().paint_passes, ui.focused());
        if seen != self.seen {
            self.seen = seen;
            let mut entries = capture(ui);
            if let Some(restore) = &self.restore {
                entries.extend_from_slice(restore.pending());
            }
            if entries != self.sent {
                let window = self.index.to_string();
                dev.send(&[proto::UI, &window, &entries.join("\n")]);
                self.sent = entries;
            }
        }
    }
}
