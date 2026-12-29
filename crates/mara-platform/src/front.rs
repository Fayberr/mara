//! Bringing a window in front, asking for attention, and remembering where it is.

use mara_types::{Attention, Size, WindowBounds};
use winit::dpi::PhysicalPosition;
use winit::window::{UserAttentionType, Window};

/// Shows the window in front and gives it the keyboard, without forcing it:
/// whether that happens is the system's decision.
pub(crate) fn bring_to_front(window: &Window) {
    if window.is_minimized() == Some(true) {
        window.set_minimized(false);
    }
    // Not `Window::focus_window`, which fakes an Alt key press to get around
    // the rule. A refused window is marked in the taskbar by Windows itself.
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        // SAFETY: `hwnd` belongs to `window`, which is alive for this call.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
        }
    }
    #[cfg(not(windows))]
    {
        // X11 sends the request to the window manager. Wayland has no such
        // request, only the one for attention below.
        window.focus_window();
        if is_wayland(window) && !window.has_focus() {
            window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }
}

/// Marks the window in the taskbar. Does nothing while it has the keyboard.
pub(crate) fn request_attention(window: &Window, attention: Attention) {
    window.request_user_attention(Some(match attention {
        Attention::Normal => UserAttentionType::Informational,
        Attention::Urgent => UserAttentionType::Critical,
    }));
}

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

#[cfg(not(windows))]
fn is_wayland(window: &Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    matches!(
        window.window_handle().map(|h| h.as_raw()),
        Ok(RawWindowHandle::Wayland(_))
    )
}

/// Where the window is now, or `None` while it is maximized or minimized and
/// so says nothing about where it belongs.
pub(crate) fn normal_bounds(window: &Window) -> Option<WindowBounds> {
    // The window messages of a maximize arrive before winit has noted it, so
    // Windows is asked directly.
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed};
        // SAFETY: `hwnd` belongs to `window`, which is alive for this call.
        if unsafe { IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() } {
            return None;
        }
    }
    #[cfg(not(windows))]
    if window.is_maximized() || window.is_minimized() == Some(true) {
        return None;
    }
    let size = window.inner_size();
    if size.width == 0 || size.height == 0 {
        return None;
    }
    let size = size.to_logical::<f32>(window.scale_factor());
    Some(WindowBounds {
        position: window.outer_position().ok().map(|p| (p.x, p.y)),
        size: Size::new(size.width, size.height),
    })
}

/// A monitor's place in the desktop, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// A saved position is used only if enough of the title bar would be on a
/// screen to take hold of it. The screen may have been unplugged since.
pub(crate) fn reachable(
    position: (i32, i32),
    width: f32,
    screens: impl IntoIterator<Item = Screen>,
) -> Option<PhysicalPosition<i32>> {
    let (x, y) = (i64::from(position.0), i64::from(position.1));
    screens
        .into_iter()
        .any(|s| {
            let bar_width = (f64::from(width) * s.scale) as i64;
            let bar_height = (32.0 * s.scale) as i64;
            let across =
                (x + bar_width).min(i64::from(s.x) + i64::from(s.width)) - x.max(i64::from(s.x));
            let down =
                (y + bar_height).min(i64::from(s.y) + i64::from(s.height)) - y.max(i64::from(s.y));
            across >= (64.0 * s.scale) as i64 && down >= (16.0 * s.scale) as i64
        })
        .then_some(PhysicalPosition::new(position.0, position.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [Screen; 2] = [
        Screen {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        },
        Screen {
            x: -1600,
            y: 0,
            width: 1600,
            height: 900,
            scale: 1.25,
        },
    ];

    fn at(x: i32, y: i32) -> bool {
        reachable((x, y), 800.0, SCREENS).is_some()
    }

    #[test]
    fn a_saved_position_is_used_only_where_a_screen_still_shows_the_title_bar() {
        assert!(at(100, 100));
        assert!(at(-1500, 20), "a screen left of the main one counts");
        assert!(at(1800, 500), "a corner to take hold of is enough");
        assert!(!at(1900, 500), "too little to take hold of");
        assert!(!at(4000, 100), "the screen it was on is gone");
        assert!(!at(100, 1100), "below every screen");
        assert!(!at(100, -200), "the title bar is above the screen");
    }
}
