//! What a UI and its native window tell each other about the window itself.

use crate::Size;

/// Where a window is while it is neither maximized, fullscreen nor minimized.
/// Keep it to open the window the same way next time.
///
/// ```
/// use mara_types::{Size, WindowBounds};
/// let saved = WindowBounds {
///     position: Some((120, 80)),
///     size: Size::new(960.0, 640.0),
/// };
/// assert_eq!(saved.position, Some((120, 80)));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowBounds {
    /// Top-left corner of the window's frame in physical desktop pixels.
    /// `None` where the system does not say, which is the case on Wayland.
    pub position: Option<(i32, i32)>,
    /// Content size in logical pixels.
    pub size: Size,
}

/// How strongly a window asks to be looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Attention {
    /// Something new is waiting: the taskbar entry is marked.
    #[default]
    Normal,
    /// Something cannot wait, such as an incoming call.
    Urgent,
}
