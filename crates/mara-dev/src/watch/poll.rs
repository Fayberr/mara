//! The fallback: compare modification times and sizes now and then.

use super::{Backend, Filter};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

type Stamp = (SystemTime, u64);

pub(super) struct Polling {
    roots: Vec<PathBuf>,
    filter: Filter,
    interval: Duration,
    seen: HashMap<PathBuf, Stamp>,
    next: Instant,
}

impl Polling {
    pub(super) fn new(roots: &[PathBuf], filter: Filter, interval: Duration) -> Self {
        let mut polling = Polling {
            roots: roots.to_vec(),
            filter,
            interval,
            seen: HashMap::new(),
            next: Instant::now() + interval,
        };
        polling.seen = polling.scan();
        polling
    }

    fn scan(&self) -> HashMap<PathBuf, Stamp> {
        let mut found = HashMap::new();
        for root in &self.roots {
            self.scan_dir(root, &mut found);
        }
        found
    }

    fn scan_dir(&self, dir: &Path, found: &mut HashMap<PathBuf, Stamp>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if !self.filter.skips_dir(&path) {
                    self.scan_dir(&path, found);
                }
            } else if let Ok(modified) = meta.modified() {
                found.insert(path, (modified, meta.len()));
            }
        }
    }
}

impl Backend for Polling {
    fn read(&mut self, timeout: Option<Duration>, out: &mut Vec<PathBuf>) -> io::Result<()> {
        let end = timeout.map(|t| Instant::now() + t);
        loop {
            let now = Instant::now();
            if now >= self.next {
                let found = self.scan();
                out.extend(
                    found
                        .iter()
                        .filter(|(path, stamp)| self.seen.get(*path) != Some(stamp))
                        .map(|(path, _)| path.clone()),
                );
                out.extend(
                    self.seen
                        .keys()
                        .filter(|p| !found.contains_key(*p))
                        .cloned(),
                );
                self.seen = found;
                self.next = Instant::now() + self.interval;
                if !out.is_empty() {
                    return Ok(());
                }
            }
            if end.is_some_and(|e| Instant::now() >= e) {
                return Ok(());
            }
            let until = end.map_or(self.next, |e| e.min(self.next));
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
        }
    }
}
