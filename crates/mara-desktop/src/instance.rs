//! Single-instance lock with command-line argument forwarding.

use crate::events::EventTx;
use crate::{DesktopError, Result};
use std::io::Read;
#[cfg(all(unix, not(target_os = "macos")))]
use std::io::Write;

/// Most a second launch may forward, all arguments together.
const MAX_FORWARD_BYTES: usize = 2 * 1024 * 1024;
/// How long a second launch has to hand over its arguments. The listener takes
/// one at a time, so a client that stalls must not keep it.
const FORWARD_TIME: std::time::Duration = std::time::Duration::from_secs(2);

fn sanitize_id(app_id: &str) -> String {
    app_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn encode_args(args: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(args.len() as u32).to_le_bytes());
    for arg in args {
        let bytes = arg.as_bytes();
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

fn decode_args(reader: &mut impl Read) -> Result<Vec<String>> {
    let mut count_buf = [0u8; 4];
    reader.read_exact(&mut count_buf)?;
    let count = u32::from_le_bytes(count_buf) as usize;
    if count > 4096 {
        return Err(DesktopError::Protocol("too many forwarded args".into()));
    }
    let mut args = Vec::with_capacity(count);
    let mut room = MAX_FORWARD_BYTES;
    for _ in 0..count {
        let mut len_buf = [0u8; 4];
        reader.read_exact(&mut len_buf)?;
        let len = u32::from_le_bytes(len_buf) as usize;
        room = room
            .checked_sub(len)
            .ok_or_else(|| DesktopError::Protocol("forwarded args too large".into()))?;
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        let s = String::from_utf8(buf)
            .map_err(|e| DesktopError::Protocol(format!("invalid UTF-8 arg: {e}")))?;
        args.push(s);
    }
    Ok(args)
}

/// Guard held by the primary application instance. Dropping it releases the
/// lock and stops listening for secondary instances.
#[derive(Debug)]
pub struct SingleInstance {
    #[cfg(all(unix, not(target_os = "macos")))]
    _inner: unix::UnixInstance,
    #[cfg(windows)]
    _inner: win::WinInstance,
}

impl SingleInstance {
    /// Tries to become the primary instance for `app_id`.
    ///
    /// - Returns `Ok(Some(guard))` when this process is primary. Every later
    ///   launch arrives on `on_args` with its arguments, also one without any,
    ///   so that the app can bring its window to the front.
    /// - Returns `Ok(None)` when another instance is already running, after
    ///   forwarding `args` to it.
    pub fn acquire(
        app_id: &str,
        args: &[String],
        on_args: EventTx<Vec<String>>,
    ) -> Result<Option<Self>> {
        if app_id.trim().is_empty() {
            return Err(DesktopError::InvalidInput(
                "app_id must not be empty".into(),
            ));
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Ok(unix::acquire(app_id, args, on_args)?.map(|_inner| Self { _inner }))
        }
        #[cfg(windows)]
        {
            Ok(win::acquire(app_id, args, on_args)?.map(|_inner| Self { _inner }))
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = (args, on_args);
            Err(DesktopError::Unsupported(
                "single instance not implemented on this OS",
            ))
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod unix {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Instant;

    pub(super) struct UnixInstance {
        socket_path: PathBuf,
        stop: Arc<AtomicBool>,
    }

    impl std::fmt::Debug for UnixInstance {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("UnixInstance")
                .field("socket_path", &self.socket_path)
                .finish()
        }
    }

    impl UnixInstance {
        #[cfg(test)]
        pub(super) fn path(&self) -> &std::path::Path {
            &self.socket_path
        }
    }

    impl Drop for UnixInstance {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            let _ = UnixStream::connect(&self.socket_path);
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    fn socket_path(app_id: &str) -> Result<PathBuf> {
        let name = format!("mara-{}.sock", sanitize_id(app_id));
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            return Ok(PathBuf::from(dir).join(name));
        }
        // The owner of `/proc/self` is the user this process acts as.
        let uid = fs::metadata("/proc/self")?.uid();
        let dir = std::env::temp_dir().join(format!("mara-{uid}"));
        private_dir(&dir, uid)?;
        Ok(dir.join(name))
    }

    /// Makes sure `dir` is a directory only `uid` can use. Anyone can create
    /// entries in `/tmp`, and a socket someone else put there would be handed
    /// this launch's arguments, deep links and their tokens included.
    pub(super) fn private_dir(dir: &Path, uid: u32) -> Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.uid() != uid {
            return Err(DesktopError::Os(format!(
                "{} belongs to someone else",
                dir.display()
            )));
        }
        if meta.mode() & 0o077 != 0 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// Reads from a connection until a point in time, however slowly it sends.
    struct UntilDeadline {
        stream: UnixStream,
        end: Instant,
    }

    impl Read for UntilDeadline {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let left = self.end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
            self.stream.read(buf)
        }
    }

    pub(super) fn acquire(
        app_id: &str,
        args: &[String],
        on_args: EventTx<Vec<String>>,
    ) -> Result<Option<UnixInstance>> {
        let path = socket_path(app_id)?;
        if let Ok(mut client) = UnixStream::connect(&path) {
            client.set_write_timeout(Some(FORWARD_TIME))?;
            let payload = encode_args(args);
            client.write_all(&payload)?;
            client.flush()?;
            return Ok(None);
        }
        // Stale socket left after a crash.
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let listener = UnixListener::bind(&path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        thread::Builder::new()
            .name("mara-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                    if let Ok(stream) = stream
                        && let Ok(received) = decode_args(&mut UntilDeadline {
                            stream,
                            end: Instant::now() + FORWARD_TIME,
                        })
                    {
                        on_args.send(received);
                    }
                }
            })
            .map_err(|e| DesktopError::Os(format!("spawn instance listener failed: {e}")))?;
        Ok(Some(UnixInstance {
            socket_path: path,
            stop,
        }))
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
        ReadFile, WriteFile,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
        PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, PeekNamedPipe,
    };
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    use windows::core::PCWSTR;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub(super) struct WinInstance {
        mutex: isize,
        pipe_name: String,
        stop: Arc<AtomicBool>,
    }

    impl std::fmt::Debug for WinInstance {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("WinInstance")
                .field("pipe_name", &self.pipe_name)
                .finish()
        }
    }

    impl Drop for WinInstance {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            let wpipe = wide(&self.pipe_name);
            // SAFETY: opening the pipe briefly unblocks ConnectNamedPipe in the listener thread.
            if let Ok(h) = unsafe {
                CreateFileW(
                    PCWSTR(wpipe.as_ptr()),
                    FILE_GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    Default::default(),
                    None,
                )
            } {
                // SAFETY: `h` is a valid handle returned by `CreateFileW`.
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
            // SAFETY: `self.mutex` is owned exclusively by this guard.
            unsafe {
                let _ = CloseHandle(HANDLE(self.mutex as *mut _));
            }
        }
    }

    /// What a client sends before it closes its end, as far as it does so in
    /// time and within the limit. Never waits inside `ReadFile`: a client that
    /// connects and says nothing would hold the listener for good.
    fn read_until_closed(pipe: HANDLE) -> Vec<u8> {
        let end = Instant::now() + FORWARD_TIME;
        let mut data = Vec::new();
        let mut chunk = [0u8; 4096];
        while data.len() <= MAX_FORWARD_BYTES && Instant::now() < end {
            let mut waiting = 0u32;
            // SAFETY: `pipe` is the connected server end and `waiting` a live
            // out parameter.
            let peek = unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&mut waiting), None) };
            if peek.is_err() {
                break; // the client has closed and all of it was read
            }
            if waiting == 0 {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            let mut read = 0u32;
            // SAFETY: `chunk` is valid for writes up to its length.
            let ok = unsafe { ReadFile(pipe, Some(&mut chunk), Some(&mut read), None) };
            if ok.is_err() || read == 0 {
                break;
            }
            data.extend_from_slice(&chunk[..read as usize]);
        }
        data
    }

    /// This process was just started by the user and so may put a window in
    /// front. It passes that on to the running instance, which is about to.
    fn allow_foreground(pipe: HANDLE) {
        let mut server = 0u32;
        // SAFETY: `pipe` is an open handle of a pipe client and `server` is writable.
        if unsafe { GetNamedPipeServerProcessId(pipe, &mut server) }.is_ok() {
            // SAFETY: takes a process id only.
            unsafe {
                let _ = AllowSetForegroundWindow(server);
            }
        }
    }

    fn send_args_over_pipe(pipe_name: &str, args: &[String]) -> Result<()> {
        let wpipe = wide(pipe_name);
        // The listener serves one client at a time: the pipe is busy while it
        // does, and gone for a moment between two.
        let end = Instant::now() + FORWARD_TIME + Duration::from_secs(1);
        let handle = loop {
            // SAFETY: `wpipe` is null-terminated and valid for the duration of the call.
            let opened = unsafe {
                CreateFileW(
                    PCWSTR(wpipe.as_ptr()),
                    FILE_GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    Default::default(),
                    None,
                )
            };
            match opened {
                Ok(handle) => break handle,
                Err(_) if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(DesktopError::Os(format!("open instance pipe failed: {e}"))),
            }
        };
        allow_foreground(handle);
        let payload = encode_args(args);
        let mut written = 0u32;
        // SAFETY: `handle` is open for write and `payload` is valid for `payload.len()` bytes.
        let res = unsafe { WriteFile(handle, Some(&payload), Some(&mut written), None) };
        // SAFETY: always close the pipe handle before returning.
        unsafe {
            let _ = CloseHandle(handle);
        }
        res.map_err(|e| DesktopError::Os(format!("write instance pipe failed: {e}")))
    }

    pub(super) fn acquire(
        app_id: &str,
        args: &[String],
        on_args: EventTx<Vec<String>>,
    ) -> Result<Option<WinInstance>> {
        let safe = sanitize_id(app_id);
        let mutex_name = format!("Local\\mara-instance-{safe}");
        let pipe_name = format!(r"\\.\pipe\mara-instance-{safe}");
        let wmutex = wide(&mutex_name);
        // SAFETY: `wmutex` is null-terminated; creating a named mutex has no alias hazards.
        let handle = unsafe { CreateMutexW(None, true, PCWSTR(wmutex.as_ptr())) }
            .map_err(|e| DesktopError::Os(format!("CreateMutexW failed: {e}")))?;
        // SAFETY: `GetLastError` reads thread-local error immediately after `CreateMutexW`.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: close duplicate mutex handle before forwarding args.
            unsafe {
                let _ = CloseHandle(handle);
            }
            let _ = send_args_over_pipe(&pipe_name, args);
            return Ok(None);
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let pipe_bg = pipe_name.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
        thread::Builder::new()
            .name("mara-instance".into())
            .spawn(move || {
                let wpipe = wide(&pipe_bg);
                let mut first = true;
                while !stop_bg.load(Ordering::Acquire) {
                    // SAFETY: `wpipe` is null-terminated and valid for the call.
                    let pipe = unsafe {
                        CreateNamedPipeW(
                            PCWSTR(wpipe.as_ptr()),
                            PIPE_ACCESS_INBOUND,
                            PIPE_TYPE_BYTE
                                | PIPE_READMODE_BYTE
                                | PIPE_WAIT
                                | PIPE_REJECT_REMOTE_CLIENTS,
                            4,
                            4096,
                            4096,
                            0,
                            None,
                        )
                    };
                    if pipe.is_invalid() {
                        if first {
                            let _ = ready_tx
                                .send(Err(DesktopError::Os("CreateNamedPipeW failed".into())));
                        }
                        break;
                    }
                    if first {
                        first = false;
                        // Pipe now exists so immediate secondary launches connect reliably.
                        let _ = ready_tx.send(Ok(()));
                    }
                    // SAFETY: `pipe` is a valid server handle created above.
                    let _ = unsafe { ConnectNamedPipe(pipe, None) };
                    if !stop_bg.load(Ordering::Acquire) {
                        let data = read_until_closed(pipe);
                        if !data.is_empty()
                            && let Ok(received) = decode_args(&mut data.as_slice())
                        {
                            on_args.send(received);
                        }
                    }
                    // SAFETY: disconnect and close the client instance cleanly.
                    unsafe {
                        let _ = DisconnectNamedPipe(pipe);
                        let _ = CloseHandle(pipe);
                    }
                }
            })
            .map_err(|e| DesktopError::Os(format!("spawn instance pipe thread failed: {e}")))?;

        let _ = ready_rx.recv();
        Ok(Some(WinInstance {
            mutex: handle.0 as isize,
            pipe_name,
            stop,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_reactive::{Runtime, Scope};

    #[test]
    fn encodes_and_decodes_args() {
        let args = vec!["mara://open/room/42".to_string(), "--flag".to_string()];
        let bytes = encode_args(&args);
        assert_eq!(decode_args(&mut bytes.as_slice()).expect("decode"), args);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_launch_without_arguments_is_reported_too() {
        let cx = Scope::new_root();
        let (tx, rx) = crate::event_channel(cx);
        let id = format!("test-empty-{}", std::process::id());
        let first = SingleInstance::acquire(&id, &[], tx.clone())
            .expect("primary acquire")
            .expect("should be primary");
        let second = SingleInstance::acquire(&id, &[], tx).expect("secondary acquire");
        assert!(second.is_none());

        for _ in 0..50 {
            Runtime::flush();
            if let Some(args) = rx.try_recv() {
                assert!(args.is_empty());
                drop(first);
                cx.dispose();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("primary instance did not hear of the second launch");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn second_instance_forwards_args_to_first() {
        let cx = Scope::new_root();
        let (tx, rx) = crate::event_channel(cx);
        let id = format!("test-{}", std::process::id());
        let first = SingleInstance::acquire(&id, &[], tx.clone())
            .expect("primary acquire")
            .expect("should be primary");
        let second = SingleInstance::acquire(&id, &["mara://chat/general".into()], tx)
            .expect("secondary acquire");
        assert!(second.is_none());

        for _ in 0..50 {
            Runtime::flush();
            if let Some(args) = rx.try_recv() {
                assert_eq!(args, vec!["mara://chat/general".to_string()]);
                drop(first);
                cx.dispose();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("primary instance did not receive forwarded args");
    }

    #[test]
    fn forwarded_args_have_a_limit_in_all() {
        let args = vec!["x".repeat(1024 * 1024); 4];
        assert!(decode_args(&mut encode_args(&args).as_slice()).is_err());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_socket_directory_in_tmp_has_to_be_ours_alone() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let base = std::env::temp_dir().join(format!("mara-dirtest-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let me = std::fs::metadata(&base).expect("base").uid();

        let fresh = base.join("fresh");
        unix::private_dir(&fresh, me).expect("made");
        let open = base.join("open");
        std::fs::create_dir(&open).expect("open");
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).expect("mode");
        unix::private_dir(&open, me).expect("closed to others");
        for dir in [&fresh, &open] {
            let mode = std::fs::metadata(dir).expect("dir").mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", dir.display());
        }

        assert!(unix::private_dir(&fresh, me + 1).is_err(), "another's");
        let link = base.join("link");
        std::os::unix::fs::symlink(&fresh, &link).expect("link");
        assert!(unix::private_dir(&link, me).is_err(), "a link");
        std::fs::remove_dir_all(&base).expect("cleanup");
    }

    #[test]
    fn a_client_that_sends_nothing_does_not_stop_the_listener() {
        let cx = Scope::new_root();
        let (tx, rx) = crate::event_channel(cx);
        let id = format!("test-silent-{}", std::process::id());
        let first = SingleInstance::acquire(&id, &[], tx.clone())
            .expect("primary acquire")
            .expect("should be primary");
        #[cfg(all(unix, not(target_os = "macos")))]
        let _silent =
            std::os::unix::net::UnixStream::connect(first._inner.path()).expect("connect");
        #[cfg(windows)]
        let _silent = std::fs::OpenOptions::new()
            .write(true)
            .open(format!(r"\\.\pipe\mara-instance-{id}"))
            .expect("connect");
        let second =
            SingleInstance::acquire(&id, &["mara://after".into()], tx).expect("secondary acquire");
        assert!(second.is_none());

        for _ in 0..600 {
            Runtime::flush();
            if let Some(args) = rx.try_recv() {
                assert_eq!(args, vec!["mara://after".to_string()]);
                drop(first);
                cx.dispose();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the silent client kept the listener to itself");
    }
}
