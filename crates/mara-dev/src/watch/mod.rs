//! A small recursive file watcher: inotify on Linux, `ReadDirectoryChangesW` on
//! Windows, and polling where neither works (network shares, watch limits).
//!
//! Build output, version control and editor temporary files are never reported,
//! and changes are debounced, so one save is one batch.
//!
//! ```no_run
//! use mara_dev::watch::Watcher;
//!
//! let mut watcher = Watcher::new(&["src".into()], &[])?;
//! loop {
//!     let changed = watcher.wait(None)?;
//!     println!("changed: {changed:?}");
//! }
//! # #[allow(unreachable_code)]
//! # Ok::<(), std::io::Error>(())
//! ```

#[cfg(target_os = "linux")]
mod inotify;
mod poll;
#[cfg(windows)]
mod windows;

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long nothing may change before a batch counts as complete.
const QUIET: Duration = Duration::from_millis(40);
/// A batch is delivered after this long even if changes keep coming.
const LONGEST: Duration = Duration::from_millis(400);

/// A source of raw change events.
trait Backend: Send {
    /// Appends changed paths, blocking until something arrives or `timeout`
    /// passes. `None` blocks without limit.
    fn read(&mut self, timeout: Option<Duration>, out: &mut Vec<PathBuf>) -> io::Result<()>;
}

/// Which paths are of no interest.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// Directories that are skipped with everything in them, such as a cargo
    /// target directory with an unusual name.
    pub skip: Vec<PathBuf>,
}

impl Filter {
    /// Whether the watcher should not look into this directory.
    pub fn skips_dir(&self, path: &Path) -> bool {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        matches!(name, ".git" | ".hg" | ".svn" | "node_modules")
            // A source module may be called `target`; a cargo one has a tag.
            || (name == "target"
                && (path.join("CACHEDIR.TAG").exists() || path.join(".rustc_info.json").exists()))
            || self.skip.iter().any(|s| path == s)
    }

    /// Whether a change to this file is noise.
    pub fn ignores(&self, path: &Path) -> bool {
        if path.ancestors().skip(1).any(|dir| self.skips_dir(dir)) {
            return true;
        }
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(temporary_name)
    }
}

/// Whether an editor or tool made this file only for the moment.
pub fn temporary_name(name: &str) -> bool {
    name.ends_with('~')
        || name.starts_with(".#")
        || (name.starts_with('#') && name.ends_with('#'))
        // Vim creates this to test whether a directory is writable.
        || name == "4913"
        || name == ".DS_Store"
        || name.ends_with("___jb_tmp___")
        || name.ends_with("___jb_old___")
        || [".swp", ".swo", ".swx", ".tmp", ".bak", ".part"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// Watches directory trees and hands out debounced batches of changed paths.
pub struct Watcher {
    backend: Box<dyn Backend>,
    filter: Filter,
    polling: bool,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher")
            .field("polling", &self.polling)
            .finish_non_exhaustive()
    }
}

impl Watcher {
    /// Watches `roots` and everything below them. Uses the OS facility and falls
    /// back to polling if that fails, or when `MARA_DEV_POLL=1` is set.
    pub fn new(roots: &[PathBuf], skip: &[PathBuf]) -> io::Result<Watcher> {
        let filter = Filter {
            skip: skip.to_vec(),
        };
        if std::env::var_os("MARA_DEV_POLL").is_none_or(|v| v != "1") {
            match native(roots, &filter) {
                Ok(backend) => {
                    return Ok(Watcher {
                        backend,
                        filter,
                        polling: false,
                    });
                }
                Err(err) => eprintln!("mara-dev: file events unavailable ({err}), polling instead"),
            }
        }
        Ok(Watcher::polling(roots, skip, Duration::from_millis(250)))
    }

    /// Watches by comparing modification times every `interval`.
    pub fn polling(roots: &[PathBuf], skip: &[PathBuf], interval: Duration) -> Watcher {
        let filter = Filter {
            skip: skip.to_vec(),
        };
        Watcher {
            backend: Box::new(poll::Polling::new(roots, filter.clone(), interval)),
            filter,
            polling: true,
        }
    }

    /// Whether the slow fallback is in use.
    pub fn is_polling(&self) -> bool {
        self.polling
    }

    /// Blocks until files change and the changes have settled, or `timeout`
    /// passes (then the batch is empty). Paths are sorted and unique.
    pub fn wait(&mut self, timeout: Option<Duration>) -> io::Result<Vec<PathBuf>> {
        let end = timeout.map(|t| Instant::now() + t);
        let mut batch = BTreeSet::new();
        let mut raw = Vec::new();
        while batch.is_empty() {
            let left = end.map(|e| e.saturating_duration_since(Instant::now()));
            self.backend.read(left, &mut raw)?;
            batch.extend(raw.drain(..).filter(|p| !self.filter.ignores(p)));
            if batch.is_empty() && end.is_some_and(|e| Instant::now() >= e) {
                return Ok(Vec::new());
            }
        }
        let first = Instant::now();
        loop {
            self.backend.read(Some(QUIET), &mut raw)?;
            let more = raw.iter().any(|p| !self.filter.ignores(p));
            batch.extend(raw.drain(..).filter(|p| !self.filter.ignores(p)));
            if !more || first.elapsed() >= LONGEST {
                return Ok(batch.into_iter().collect());
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn native(roots: &[PathBuf], filter: &Filter) -> io::Result<Box<dyn Backend>> {
    Ok(Box::new(inotify::Inotify::new(roots, filter.clone())?))
}

#[cfg(windows)]
fn native(roots: &[PathBuf], _filter: &Filter) -> io::Result<Box<dyn Backend>> {
    Ok(Box::new(windows::Changes::new(roots)?))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn native(_roots: &[PathBuf], _filter: &Filter) -> io::Result<Box<dyn Backend>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no file events on this system",
    ))
}

#[cfg(test)]
mod tests;
