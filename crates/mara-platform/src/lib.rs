//! Native windowing, input translation, frame scheduling, and presentation for Mara.

#[cfg(any(windows, feature = "access"))]
mod access;
#[cfg(all(feature = "access", target_os = "linux"))]
mod access_status;
#[cfg(windows)]
mod access_win;
mod after_present;
mod cursor;
mod damage;
#[cfg(target_os = "linux")]
mod dbus;
mod desk;
#[cfg(windows)]
mod desk_win32;
#[cfg(all(unix, not(target_os = "macos")))]
mod desk_x11;
#[cfg(feature = "dev")]
pub mod dev;
mod dialogs;
mod drag;
mod events;
mod front;
#[cfg(feature = "gpu")]
mod gpu;
#[cfg(all(windows, feature = "gpu"))]
mod gpu_win32;
#[cfg(all(test, windows, feature = "gpu"))]
mod gpu_win32_tests;
mod managed_window;
#[cfg(all(windows, feature = "native-view"))]
mod native_view;
mod options;
#[cfg(windows)]
mod pen;
mod popup;
mod prefs;
mod presenter;
mod runner;
mod scheduler;
mod screen_color;
#[cfg(windows)]
mod screen_keyboard;
mod system;
mod titlebar;
#[cfg(windows)]
mod win32;

#[doc(hidden)]
pub use after_present::AfterPresentCallback;
pub use after_present::{FramePresented, PresentBackend};
pub use damage::{DamageRing, PresentPlan};
pub use dialogs::{DialogFuture, FileDialog, FileFilter};
pub use mara_scene::{Damage, Move, Update};
pub use options::{Decorations, PlatformError, RenderMode, WindowIcon, WindowId, WindowOptions};
#[doc(hidden)]
pub use runner::run_many_with_after_present;
pub use runner::{PlatformHandle, RunnerHandle, WindowSpec, run, run_many};
pub use scheduler::{DEFAULT_REFRESH_INTERVAL, LoopWait, WindowAction, WindowScheduler};
pub use screen_color::pick_screen_color;
pub use system::{prefers_high_contrast, prefers_reduced_motion, system_color_scheme};
pub use titlebar::{CSD_RESIZE_BORDER, DoubleClickTracker, TitlebarHit};

#[cfg(all(windows, feature = "dev"))]
pub use win32::configure_snap_probe;
