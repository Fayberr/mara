//! Runtime summary of desktop feature support on the current platform/session.

/// Reports which desktop integration features are supported on this host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformSupport {
    pub backend: &'static str,
    pub tray: &'static str,
    pub notifications: &'static str,
    pub notification_reply: &'static str,
    pub taskbar: &'static str,
    pub single_instance: &'static str,
    pub deep_links: &'static str,
    pub autostart: &'static str,
    pub global_shortcuts: &'static str,
    pub shortcut_key_up: &'static str,
    pub idle_time: &'static str,
    pub prevent_sleep: &'static str,
    pub window_placement: &'static str,
}

impl PlatformSupport {
    /// Detects support for the running OS and display server.
    pub fn current() -> Self {
        #[cfg(windows)]
        {
            Self {
                backend: "Windows (Win32 + WinRT)",
                tray: "Shell_NotifyIconW + PopupMenu",
                notifications: "WinRT Toast (AppUserModelID)",
                notification_reply: "supported (ToastGeneric input)",
                taskbar: "ITaskbarList3 + FlashWindowEx",
                single_instance: "named mutex + named pipe",
                deep_links: "HKCU\\Software\\Classes\\<scheme>",
                autostart: "HKCU\\...\\CurrentVersion\\Run",
                global_shortcuts: "RegisterHotKey",
                shortcut_key_up: "supported (temporary WH_KEYBOARD_LL while held)",
                idle_time: "GetLastInputInfo",
                prevent_sleep: "SetThreadExecutionState",
                window_placement: "EnumDisplayMonitors + clamp",
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
            Self {
                backend: if wayland {
                    "Linux (Wayland + D-Bus)"
                } else {
                    "Linux (X11 + D-Bus)"
                },
                tray: "StatusNotifierItem + dbusmenu over D-Bus",
                notifications: "org.freedesktop.Notifications over D-Bus",
                notification_reply: "supported when daemon advertises inline-reply",
                taskbar: "com.canonical.Unity.LauncherEntry signal",
                single_instance: "Unix domain socket",
                deep_links: "XDG .desktop + xdg-mime",
                autostart: "XDG ~/.config/autostart/*.desktop",
                global_shortcuts: if wayland {
                    "GlobalShortcuts portal (fallback X11)"
                } else {
                    "X11 grab_key"
                },
                shortcut_key_up: if wayland {
                    "portal Deactivated signal (compositor dependent)"
                } else {
                    "X11 KeyRelease (auto-repeat filtered)"
                },
                idle_time: "ScreenSaver / Mutter IdleMonitor / X11",
                prevent_sleep: "org.freedesktop.ScreenSaver.Inhibit",
                window_placement: "X11 RandR monitors + clamp",
            }
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            Self {
                backend: "unsupported",
                tray: "unsupported",
                notifications: "unsupported",
                notification_reply: "unsupported",
                taskbar: "unsupported",
                single_instance: "unsupported",
                deep_links: "unsupported",
                autostart: "unsupported",
                global_shortcuts: "unsupported",
                shortcut_key_up: "unsupported",
                idle_time: "unsupported",
                prevent_sleep: "unsupported",
                window_placement: "clamping only",
            }
        }
    }
}
