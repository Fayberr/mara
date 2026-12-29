//! System idle time detection.

use crate::{DesktopError, Result};
use std::time::Duration;

/// Returns how long since the last keyboard or mouse input from the user.
///
/// - Windows: `GetLastInputInfo` + wrapping `GetTickCount()`.
/// - Linux: tries `org.freedesktop.ScreenSaver.GetSessionIdleTime`, then
///   `org.gnome.Mutter.IdleMonitor.GetIdletime`, then X11 `MIT-SCREEN-SAVER`.
pub fn system_idle_time() -> Result<Duration> {
    platform_idle_time()
}

#[cfg(windows)]
fn platform_idle_time() -> Result<Duration> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info.cbSize` is initialized as required by `GetLastInputInfo`.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if !ok.as_bool() {
        return Err(DesktopError::Os("GetLastInputInfo failed".into()));
    }
    // SAFETY: `GetTickCount` takes no arguments and matches `LASTINPUTINFO.dwTime` wraparound.
    let now = unsafe { GetTickCount() };
    let elapsed_ms = now.wrapping_sub(info.dwTime);
    Ok(Duration::from_millis(u64::from(elapsed_ms)))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_idle_time() -> Result<Duration> {
    use crate::linux::dbus::conn::DbusClient;
    use crate::linux::dbus::wire::Value;

    if let Ok(bus) = DbusClient::connect_session() {
        if let Ok(reply) = bus.call_timeout(
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
            "org.freedesktop.ScreenSaver",
            "GetSessionIdleTime",
            Vec::new(),
            Duration::from_millis(400),
        ) && let Some(ms) = reply.first().and_then(Value::as_u32)
        {
            bus.close();
            return Ok(Duration::from_millis(u64::from(ms)));
        }
        if let Ok(reply) = bus.call_timeout(
            "org.gnome.Mutter.IdleMonitor",
            "/org/gnome/Mutter/IdleMonitor/Core",
            "org.gnome.Mutter.IdleMonitor",
            "GetIdletime",
            Vec::new(),
            Duration::from_millis(400),
        ) && let Some(Value::Uint64(ms)) = reply.first()
        {
            bus.close();
            return Ok(Duration::from_millis(*ms));
        }
        bus.close();
    }

    x11_idle_time()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn x11_idle_time() -> Result<Duration> {
    use x11rb::connection::Connection;
    use x11rb::protocol::screensaver::ConnectionExt as _;

    let (conn, screen_num) = x11rb::connect(None)
        .map_err(|_| DesktopError::Unsupported("no D-Bus idle service and X11 connect failed"))?;
    let screen = conn
        .setup()
        .roots
        .get(screen_num)
        .ok_or_else(|| DesktopError::Os("missing X11 root screen".into()))?;
    let reply = conn
        .screensaver_query_info(screen.root)
        .map_err(|e| DesktopError::Os(format!("MIT-SCREEN-SAVER query failed: {e}")))?
        .reply()
        .map_err(|_| DesktopError::Unsupported("MIT-SCREEN-SAVER unavailable"))?;
    Ok(Duration::from_millis(u64::from(reply.ms_since_user_input)))
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_idle_time() -> Result<Duration> {
    Err(DesktopError::Unsupported(
        "idle detection not implemented on this OS",
    ))
}
