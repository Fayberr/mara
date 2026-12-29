//! `tweak!` values, `live` views and what the supervisor asks for.

use super::{Dev, Problem, dev, lock};
use mara_dev::proto;
use mara_dev::tweak::{Sources, parse_into, source_path};
use mara_reactive::{is_tracking, untrack};
use mara_ui::{Element, IntoElement, dynamic};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

/// The literals of every file a tweak was read from. Shared by all threads.
static SOURCES: LazyLock<Mutex<Sources>> = LazyLock::new(Mutex::default);

/// What `tweak!` expands to with the `dev` feature.
#[doc(hidden)]
pub fn tweak<T: Clone + 'static>(
    manifest_dir: &'static str,
    file: &'static str,
    line: u32,
    column: u32,
    compiled: T,
) -> T {
    let dev = dev();
    let path = source_path(manifest_dir, file);
    if is_tracking() {
        // The closure reading this runs again when a tweak changes.
        dev.revision.get();
    } else if dev.mounting.get() && !dev.in_live.get() {
        dev.fixed.borrow_mut().insert((path.clone(), line, column));
    }
    let mut value = compiled.clone();
    let mut sources = lock(&SOURCES);
    match sources.literal(&path, line, column) {
        Some(literal) if !parse_into(literal, &mut value) => {
            eprintln!(
                "mara-dev: {}:{line}: cannot read `{literal}` as this value, keeping the built one",
                path.display()
            );
            compiled
        }
        _ => value,
    }
}

/// The element behind [`live`](crate::live): built again when a tweak changes.
pub(crate) fn live<E: IntoElement + 'static>(
    view: impl Fn(mara_reactive::Scope) -> E + 'static,
) -> Element {
    let dev = dev();
    dev.live_views.set(dev.live_views.get() + 1);
    dynamic(move |scope| {
        dev.rebuild.get();
        let outer = dev.in_live.replace(true);
        // Only the rebuild counter may rebuild, not whatever the view reads.
        let element = untrack(|| view(scope).into_element());
        dev.in_live.set(outer);
        element
    })
}

pub(super) fn apply_command(message: Vec<String>) {
    let dev = dev();
    match message.as_slice() {
        [kind, title, body] if kind == proto::OVERLAY => {
            dev.problem.set(Some(Problem {
                title: title.clone(),
                body: body.clone(),
            }));
        }
        [kind] if kind == proto::CLEAR => {
            dev.problem.set(None);
        }
        [kind] if kind == proto::RELOAD => dev.reload_tweaks(),
        _ => {}
    }
}

impl Dev {
    pub(super) fn reload_tweaks(&self) {
        let changed = lock(&SOURCES).reload();
        if changed.is_empty() {
            // Nothing this process has read; it still answers for the timing.
            self.send(&[proto::TWEAKED]);
            return;
        }
        let stale = {
            let fixed = self.fixed.borrow();
            changed
                .iter()
                .any(|c| fixed.contains(&(c.path.clone(), c.place.0, c.place.1)))
        };
        if stale {
            if self.link.is_some() {
                // A new process of the same build reads it, in the same place.
                self.send(&[proto::RESTART]);
                return;
            }
            static HINT: std::sync::Once = std::sync::Once::new();
            HINT.call_once(|| {
                eprintln!(
                    "mara-dev: a tweak outside a reactive closure changed; wrap the view in mara::live(..) to update it in place"
                );
            });
        }
        self.tweaked.set(true);
        self.revision.update(|n| *n += 1);
        if self.live_views.get() > 0 {
            self.rebuild.update(|n| *n += 1);
        }
    }
}

/// Calls `changed` whenever a file with tweaks was saved, until it says stop.
pub(super) fn poll_sources(changed: impl Fn() -> bool) {
    let mut seen: HashSet<(PathBuf, SystemTime)> = HashSet::new();
    let mut known: HashSet<PathBuf> = HashSet::new();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let paths: Vec<PathBuf> = lock(&SOURCES).paths().map(PathBuf::from).collect();
        let mut dirty = false;
        for path in paths {
            let Ok(time) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
                continue;
            };
            // The first look at a file is not a change.
            let new_file = known.insert(path.clone());
            dirty |= seen.insert((path, time)) && !new_file;
        }
        if dirty && !changed() {
            return;
        }
    }
}
