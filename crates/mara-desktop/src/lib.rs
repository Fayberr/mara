//! Desktop OS integration for Mara applications.
//!
//! Provides tray icons, native notifications, taskbar badge/progress/flash,
//! single-instance argument forwarding, per-user deep-link registration,
//! autostart, global shortcuts (including key-up for push-to-talk), idle time
//! detection, display-sleep prevention, and monitor-safe window placement.
//!
//! Events are delivered onto the UI thread through [`event_channel`] so they
//! integrate directly with `mara_reactive` signals and effects.

pub mod autostart;
mod capabilities;
pub mod crash;
pub mod deeplink;
mod error;
mod events;
mod icon;
mod idle;
pub mod install;
mod instance;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
mod notify;
mod shortcut;
mod sleep;
mod taskbar;
mod tray;
#[cfg(feature = "update")]
pub mod update;
pub mod window_state;

pub use capabilities::PlatformSupport;
pub use error::{DesktopError, Result};
pub use events::{EventRx, EventTx, event_channel};
pub use icon::RgbaIcon;
pub use idle::system_idle_time;
pub use instance::SingleInstance;
pub use notify::{CloseReason, Notification, NotificationEvent, Notifier, NotifyAction};
pub use shortcut::{GlobalShortcuts, Shortcut, ShortcutEvent, ShortcutKey};
pub use sleep::{SleepGuard, prevent_display_sleep};
pub use taskbar::{ProgressState, Taskbar};
pub use tray::{MenuItem, TrayConfig, TrayEvent, TrayIcon};
pub use window_state::{
    MonitorRect, WindowPlacement, clamp_to_monitors, format_placement, list_monitors,
    load_placement, parse_placement, save_placement,
};
