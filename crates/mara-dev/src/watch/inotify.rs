//! Linux: one inotify watch per directory.

use super::{Backend, Filter};
use std::collections::HashMap;
use std::ffi::{CString, OsStr};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

const EVENTS: u32 = libc::IN_CLOSE_WRITE
    | libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_ONLYDIR;

pub(super) struct Inotify {
    fd: OwnedFd,
    dirs: HashMap<i32, PathBuf>,
    roots: Vec<PathBuf>,
    filter: Filter,
}

impl Inotify {
    pub(super) fn new(roots: &[PathBuf], filter: Filter) -> io::Result<Self> {
        // SAFETY: plain system call without pointer arguments.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded, so `fd` is a new descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut watcher = Inotify {
            fd,
            dirs: HashMap::new(),
            roots: roots.to_vec(),
            filter,
        };
        for root in roots {
            watcher.add_tree(root, &mut Vec::new())?;
        }
        Ok(watcher)
    }

    /// Watches `dir` and its subdirectories. Files found on the way are added to
    /// `found`: they may have appeared before the watch did.
    fn add_tree(&mut self, dir: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
        let mut pending = vec![dir.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(c_path) = CString::new(dir.as_os_str().as_bytes()) else {
                continue;
            };
            // SAFETY: `c_path` is a NUL terminated string that outlives the call.
            let wd =
                unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), c_path.as_ptr(), EVENTS) };
            if wd < 0 {
                let err = io::Error::last_os_error();
                // The watch limit: partial watching would miss saves silently.
                if err.raw_os_error() == Some(libc::ENOSPC) {
                    return Err(err);
                }
                continue;
            }
            self.dirs.insert(wd, dir.clone());
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                match entry.file_type() {
                    Ok(t) if t.is_dir() => {
                        if !self.filter.skips_dir(&path) {
                            pending.push(path);
                        }
                    }
                    _ => found.push(path),
                }
            }
        }
        Ok(())
    }

    /// Whether events are waiting, after blocking for up to `timeout`.
    fn ready(&self, timeout: Option<Duration>) -> io::Result<bool> {
        let millis = timeout.map_or(-1, |t| {
            // Rounded up, or a wait shorter than a millisecond would spin.
            i32::try_from(t.as_micros().div_ceil(1000)).unwrap_or(i32::MAX)
        });
        let mut fds = libc::pollfd {
            fd: self.fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `fds` is one initialized pollfd and the count is 1.
        let n = unsafe { libc::poll(&mut fds, 1, millis) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(false);
            }
            return Err(err);
        }
        Ok(n > 0)
    }
}

impl Backend for Inotify {
    fn read(&mut self, timeout: Option<Duration>, out: &mut Vec<PathBuf>) -> io::Result<()> {
        if !self.ready(timeout)? {
            return Ok(());
        }
        let mut buf = [0u8; 16 * 1024];
        loop {
            // SAFETY: the pointer and length describe `buf`, which is writable.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                return match err.kind() {
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(()),
                    _ => Err(err),
                };
            }
            if n == 0 {
                return Ok(());
            }
            let mut rest = &buf[..n as usize];
            // struct inotify_event { int wd; u32 mask, cookie, len; char name[len]; }
            while rest.len() >= 16 {
                let field = |at: usize| {
                    u32::from_ne_bytes([rest[at], rest[at + 1], rest[at + 2], rest[at + 3]])
                };
                let (wd, mask, len) = (field(0) as i32, field(4), field(12) as usize);
                let Some(name) = rest.get(16..16 + len) else {
                    break;
                };
                let name = name.split(|&b| b == 0).next().unwrap_or_default();
                rest = &rest[16 + len..];
                if mask & libc::IN_Q_OVERFLOW != 0 {
                    // Events were lost: report the roots so that all is checked.
                    out.extend(self.roots.iter().cloned());
                    continue;
                }
                if mask & libc::IN_IGNORED != 0 {
                    self.dirs.remove(&wd);
                    continue;
                }
                let Some(dir) = self.dirs.get(&wd) else {
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                let path = dir.join(OsStr::from_bytes(name));
                if mask & libc::IN_ISDIR != 0 {
                    if mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0
                        && !self.filter.skips_dir(&path)
                    {
                        self.add_tree(&path, out)?;
                    }
                } else if mask & libc::IN_CREATE == 0 {
                    // A new file is reported when it is closed, with its content.
                    out.push(path);
                }
            }
        }
    }
}
