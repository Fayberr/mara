//! Facade bridge between `mara::App` / `WindowHost` and `mara-headless`.

use crate::app::{SceneEntry, WindowEntry};
use crate::context::WindowHost;
use mara_headless::{
    HeadlessConfig, HeadlessSession, HeadlessTarget, MountOptions, SceneSpec, WindowBridge,
    WindowSpec,
};
use mara_platform::WindowId;
use mara_ui::Ui;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static NEXT_HEADLESS_ID: AtomicU64 = AtomicU64::new(10_000);

thread_local! {
    static HEADLESS_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static PENDING_OPENS: RefCell<Vec<(WindowId, WindowEntry)>> = const { RefCell::new(Vec::new()) };
    static PENDING_CLOSES: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

impl HeadlessTarget for WindowHost {
    fn ui(&self) -> &Ui {
        WindowHost::ui(self)
    }

    fn ui_mut(&mut self) -> &mut Ui {
        WindowHost::ui_mut(self)
    }

    fn title(&self) -> &str {
        WindowHost::title(self)
    }

    fn set_title_cache(&mut self, title: &str) {
        WindowHost::set_title_cache(self, title);
    }

    fn dev_poll(&mut self) -> bool {
        WindowHost::dev_poll(self)
    }
}

pub(crate) fn try_open_window(entry: WindowEntry) -> Option<WindowId> {
    if !HEADLESS_ACTIVE.with(Cell::get) {
        return None;
    }
    let id = WindowId(NEXT_HEADLESS_ID.fetch_add(1, Ordering::Relaxed));
    PENDING_OPENS.with(|q| q.borrow_mut().push((id, entry)));
    Some(id)
}

pub(crate) fn try_close_window(id: WindowId) -> bool {
    if !HEADLESS_ACTIVE.with(Cell::get) {
        return false;
    }
    PENDING_CLOSES.with(|q| q.borrow_mut().push(id.0));
    true
}

struct ActiveGuard;
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        HEADLESS_ACTIVE.with(|active| active.set(false));
        PENDING_OPENS.with(|q| q.borrow_mut().clear());
        PENDING_CLOSES.with(|q| q.borrow_mut().clear());
    }
}

fn make_bridge() -> WindowBridge {
    HEADLESS_ACTIVE.with(|active| active.set(true));
    let guard = ActiveGuard;
    WindowBridge {
        drain: Box::new(move |clock| {
            let _keep = &guard;
            let opens: Vec<(WindowId, WindowEntry)> =
                PENDING_OPENS.with(|q| q.borrow_mut().drain(..).collect());
            let closes: Vec<u64> = PENDING_CLOSES.with(|q| q.borrow_mut().drain(..).collect());
            let mounted = opens
                .into_iter()
                .map(|(id, entry)| {
                    let read = clock.clone();
                    let mut config = entry.config;
                    config.clock = Some(Rc::new(move || read.get()));
                    let host = (entry.mount)(id, config, entry.opening, None);
                    (id.0, Box::new(host) as Box<dyn HeadlessTarget>)
                })
                .collect();
            (mounted, closes)
        }),
    }
}

fn mount_entry(
    entry: WindowEntry,
    id: WindowId,
    clock: Rc<Cell<Instant>>,
    opts: &MountOptions,
) -> Box<dyn HeadlessTarget> {
    let mut config = entry.config;
    if let Some(size) = opts.size {
        config.size = size;
    }
    if let Some(scale) = opts.scale {
        config.scale = scale;
    }
    if opts.reduced_motion {
        config.reduced_motion = true;
        config.motion_override = Some(true);
    }
    if opts.test_fonts {
        config.system_fonts = false;
        config.fonts = mara_headless::fonts::default_fonts();
    }
    config.clock = Some(Rc::new(move || clock.get()));
    let host = (entry.mount)(id, config, entry.opening, opts.color_scheme);
    Box::new(host)
}

pub(crate) fn build_session(
    windows: Vec<WindowEntry>,
    _scenes: Vec<SceneEntry>,
) -> HeadlessSession {
    let mut session = HeadlessSession::with_default_clock(HeadlessConfig::default());
    session.set_window_bridge(make_bridge());
    let opts = MountOptions::default();
    let clock = session.clock();
    for (idx, entry) in windows.into_iter().enumerate() {
        let id = WindowId((idx + 1) as u64);
        let target = mount_entry(entry, id, clock.clone(), &opts);
        session
            .add_window(Some(id.0), target)
            .expect("mount headless window");
    }
    session
}

pub(crate) fn run_cli(windows: Vec<WindowEntry>, scenes: Vec<SceneEntry>) -> i32 {
    let mut next_id = 1u64;
    let win_specs: Vec<WindowSpec> = windows
        .into_iter()
        .map(|entry| {
            let id = WindowId(next_id);
            next_id += 1;
            let title = entry.options.title.to_string();
            WindowSpec {
                title,
                mount: Box::new(move |clock, opts| mount_entry(entry, id, clock, opts)),
            }
        })
        .collect();
    let scene_specs: Vec<SceneSpec> = scenes
        .into_iter()
        .map(|s| {
            let id = WindowId(next_id);
            next_id += 1;
            SceneSpec {
                name: s.name.to_string(),
                mount: Box::new(move |clock, opts| mount_entry(s.window, id, clock, opts)),
            }
        })
        .collect();
    mara_headless::run_cli(win_specs, scene_specs, Some(make_bridge()))
}
