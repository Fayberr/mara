//! Preventing the display and system from sleeping (for example during calls).

use crate::{DesktopError, Result};

/// Guard that keeps the display awake until dropped.
pub struct SleepGuard {
    #[cfg(windows)]
    _inner: win::WinSleepGuard,
    #[cfg(all(unix, not(target_os = "macos")))]
    _inner: unix::UnixSleepGuard,
}

impl std::fmt::Debug for SleepGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SleepGuard").finish_non_exhaustive()
    }
}

/// Prevents the display (and system) from sleeping until the returned
/// [`SleepGuard`] is dropped.
///
/// - Windows: `SetThreadExecutionState` on a dedicated holder thread (because the
///   execution state is per-thread).
/// - Linux: `org.freedesktop.ScreenSaver.Inhibit` over D-Bus.
pub fn prevent_display_sleep(app_name: &str, reason: &str) -> Result<SleepGuard> {
    #[cfg(windows)]
    {
        let _ = (app_name, reason);
        Ok(SleepGuard {
            _inner: win::acquire()?,
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Ok(SleepGuard {
            _inner: unix::acquire(app_name, reason)?,
        })
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (app_name, reason);
        Err(DesktopError::Unsupported(
            "sleep prevention not implemented on this OS",
        ))
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};
    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };

    pub(super) struct WinSleepGuard {
        stop: Option<mpsc::Sender<()>>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for WinSleepGuard {
        fn drop(&mut self) {
            self.stop.take();
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    pub(super) fn acquire() -> Result<WinSleepGuard> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("mara-sleep-guard".into())
            .spawn(move || {
                // SAFETY: `SetThreadExecutionState` has no pointer hazards and applies only to this thread.
                let prev = unsafe {
                    SetThreadExecutionState(
                        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED,
                    )
                };
                if prev.0 == 0 {
                    let _ = ready_tx.send(Err(DesktopError::Os(
                        "SetThreadExecutionState failed".into(),
                    )));
                    return;
                }
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv();
                // SAFETY: restores normal sleep behavior for this thread before exit.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            })
            .map_err(|e| DesktopError::Os(format!("spawn sleep guard failed: {e}")))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(WinSleepGuard {
                stop: Some(stop_tx),
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(DesktopError::Os("sleep guard thread exited early".into()))
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod unix {
    use super::*;
    use crate::linux::dbus::conn::DbusClient;
    use crate::linux::dbus::wire::Value;

    pub(super) struct UnixSleepGuard {
        bus: DbusClient,
        cookie: u32,
    }

    impl Drop for UnixSleepGuard {
        fn drop(&mut self) {
            let _ = self.bus.call(
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver",
                "UnInhibit",
                vec![Value::Uint32(self.cookie)],
            );
            self.bus.close();
        }
    }

    pub(super) fn acquire(app_name: &str, reason: &str) -> Result<UnixSleepGuard> {
        let bus = DbusClient::connect_session()?;
        let reply = bus
            .call(
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver",
                "Inhibit",
                vec![
                    Value::String(app_name.to_owned()),
                    Value::String(reason.to_owned()),
                ],
            )
            .inspect_err(|_| {
                bus.close();
            })?;
        let cookie = reply.first().and_then(Value::as_u32).ok_or_else(|| {
            bus.close();
            DesktopError::Protocol("ScreenSaver.Inhibit returned no cookie".into())
        })?;
        Ok(UnixSleepGuard { bus, cookie })
    }
}
