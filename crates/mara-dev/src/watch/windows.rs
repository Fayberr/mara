//! Windows: one thread per root in `ReadDirectoryChangesW`.

use super::Backend;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_CREATION,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    ReadDirectoryChangesW,
};
use windows::core::PCWSTR;

pub(super) struct Changes {
    events: Receiver<PathBuf>,
}

impl Changes {
    pub(super) fn new(roots: &[PathBuf]) -> io::Result<Self> {
        let (sender, events) = channel();
        for root in roots {
            let handle = open_directory(root)?;
            let (root, sender) = (root.clone(), sender.clone());
            // Handles are process wide; the thread is its only user.
            let raw = handle.0 as isize;
            std::thread::Builder::new()
                .name("mara-dev-watch".into())
                .spawn(move || watch(HANDLE(raw as *mut _), &root, &sender))?;
        }
        Ok(Changes { events })
    }
}

fn open_directory(path: &Path) -> io::Result<HANDLE> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL terminated and outlives the call.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    handle.map_err(io::Error::other)
}

fn watch(handle: HANDLE, root: &Path, sender: &Sender<PathBuf>) {
    // FILE_NOTIFY_INFORMATION records are DWORD aligned.
    let mut buf = vec![0u32; 16 * 1024];
    loop {
        let mut written = 0u32;
        // SAFETY: the buffer and `written` live across this synchronous call,
        // and the length given is the buffer's size in bytes.
        let result = unsafe {
            ReadDirectoryChangesW(
                handle,
                buf.as_mut_ptr().cast(),
                (buf.len() * 4) as u32,
                true,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_CREATION,
                Some(&mut written),
                None,
                None,
            )
        };
        if result.is_err() {
            break;
        }
        if written == 0 {
            // Too many changes for the buffer: report the root.
            if sender.send(root.to_path_buf()).is_err() {
                break;
            }
            continue;
        }
        let bytes: Vec<u8> = buf
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .take(written as usize)
            .collect();
        for path in parse(root, &bytes) {
            // A directory's own time stamp changes with its files.
            if !path.is_dir() && sender.send(path).is_err() {
                // SAFETY: the handle came from `CreateFileW` and is not used again.
                let _ = unsafe { CloseHandle(handle) };
                return;
            }
        }
    }
    // SAFETY: the handle came from `CreateFileW` and is not used again.
    let _ = unsafe { CloseHandle(handle) };
}

/// Reads `FILE_NOTIFY_INFORMATION` records: next offset, action, name length in
/// bytes, UTF-16 name.
fn parse(root: &Path, bytes: &[u8]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut at = 0;
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    loop {
        let (Some(next), Some(len)) = (word(at), word(at + 8)) else {
            break;
        };
        let Some(name) = bytes.get(at + 12..at + 12 + len) else {
            break;
        };
        let name: Vec<u16> = name
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        out.push(root.join(std::ffi::OsString::from_wide(&name)));
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

impl Backend for Changes {
    fn read(&mut self, timeout: Option<Duration>, out: &mut Vec<PathBuf>) -> io::Result<()> {
        let first = match timeout {
            Some(t) => match self.events.recv_timeout(t) {
                Ok(path) => Some(path),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("directory watching stopped"));
                }
            },
            None => Some(
                self.events
                    .recv()
                    .map_err(|_| io::Error::other("directory watching stopped"))?,
            ),
        };
        out.extend(first);
        out.extend(self.events.try_iter());
        Ok(())
    }
}
