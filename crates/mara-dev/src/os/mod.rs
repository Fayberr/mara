//! The window manager calls a hand over needs, on native window handles: an X11
//! window id or a Win32 `HWND` as a number. `0` means unknown (Wayland), and
//! every function then does nothing.

#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod imp;
#[cfg(windows)]
#[path = "win32.rs"]
mod imp;

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn appear_quietly(_window: u64, _take_no_focus: bool) {}
    pub fn place_behind(_window: u64, _other: u64) {}
    pub fn activate(_window: u64) {}
    pub fn vanish_quietly(_window: u64) {}
}

/// Called before a new window is first shown: no opening animation, and with
/// `take_no_focus` the window manager is asked not to give it the keyboard.
pub fn appear_quietly(window: u64, take_no_focus: bool) {
    if window != 0 {
        imp::appear_quietly(window, take_no_focus);
    }
}

/// Puts a freshly shown window directly under `other`, so that it takes over
/// unseen when `other` closes.
pub fn place_behind(window: u64, other: u64) {
    if window != 0 && other != 0 {
        imp::place_behind(window, other);
    }
}

/// Gives a window the keyboard. The system allows this to the process that
/// currently has it.
pub fn activate(window: u64) {
    if window != 0 {
        imp::activate(window);
    }
}

/// Called before a window is closed for good: no closing animation.
pub fn vanish_quietly(window: u64) {
    if window != 0 {
        imp::vanish_quietly(window);
    }
}
