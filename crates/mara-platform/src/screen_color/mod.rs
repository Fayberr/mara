//! Taking a color from anywhere on the screen.
//!
//! - Linux: the desktop portal asks the user, with the picker of the desktop.
//! - Windows: a picture of the screen in a window over everything, with a magnifier.

#[cfg(any(windows, test))]
mod loupe;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(windows)]
mod win32;

use crate::dialogs::DialogFuture;
use mara_types::Color;

/// Lets the user click a color anywhere on the screen, also in other programs. `None` if they
/// cancel it with Escape, or where the system has no way to do it.
///
/// On Linux the desktop portal does it (`org.freedesktop.portal.Screenshot`), which not every
/// desktop has. On Windows the screen stands still meanwhile; the arrow keys move the pointer by
/// one pixel and Enter takes the color. The program goes on running, and nothing of this is
/// loaded before the first call.
///
/// ```no_run
/// # fn example(cx: mara_reactive::Scope, brush: mara_reactive::Signal<mara_types::Color>) {
/// cx.spawn(async move {
///     if let Some(color) = mara_platform::pick_screen_color().await {
///         brush.set(color);
///     }
/// });
/// # }
/// ```
pub fn pick_screen_color() -> DialogFuture<Option<Color>> {
    DialogFuture::run("mara-screen-color", pick)
}

#[cfg(windows)]
fn pick() -> Option<Color> {
    win32::pick()
}

#[cfg(target_os = "linux")]
fn pick() -> Option<Color> {
    portal::pick()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn pick() -> Option<Color> {
    None
}
