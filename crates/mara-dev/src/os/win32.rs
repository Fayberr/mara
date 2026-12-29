//! Win32.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
};
use windows::core::BOOL;

fn hwnd(window: u64) -> HWND {
    HWND(window as usize as *mut _)
}

fn no_transitions(window: u64) {
    let off = BOOL::from(true);
    // SAFETY: the pointer and size describe `off`, which outlives the call. A
    // handle that is not a window makes the call fail, nothing else.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd(window),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const off).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

pub fn appear_quietly(window: u64, _take_no_focus: bool) {
    // Focus is left alone by showing the window without activating it.
    no_transitions(window);
}

pub fn place_behind(window: u64, other: u64) {
    // SAFETY: invalid or foreign handles make the call return an error.
    let _ = unsafe {
        SetWindowPos(
            hwnd(window),
            Some(hwnd(other)),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

pub fn activate(window: u64) {
    // SAFETY: invalid handles make the call return false.
    let _ = unsafe { SetForegroundWindow(hwnd(window)) };
}

pub fn vanish_quietly(window: u64) {
    no_transitions(window);
}
