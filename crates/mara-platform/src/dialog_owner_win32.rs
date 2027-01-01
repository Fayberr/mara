//! The window a dialog of the system belongs to, and the dialog in the middle of it.
//!
//! The dialog runs on a thread of its own. Windows allows an owner on another one, and disables it
//! while the dialog is open. Where the dialog opens is another matter: it remembers a place, and
//! without one takes the corner of the owner or of the screen. So it is moved once, at the moment
//! it is about to be activated for the first time, when it has its size and is not seen yet.

use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GA_ROOTOWNER, GW_OWNER, GetAncestor, GetWindow, GetWindowRect, HCBT_ACTIVATE,
    IsIconic, IsWindowVisible, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_CBT,
};

/// A window of this program, by its handle. It may be gone when it is used.
#[derive(Clone, Copy, Debug)]
pub(super) struct Owner(isize);

impl Owner {
    fn window(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

/// The window of the calling thread that is in use. `None` on a thread without windows, and while
/// another program is in use: then nobody asked for a dialog here.
pub(super) fn current() -> Option<Owner> {
    // SAFETY: both only ask; no window is a valid answer.
    let window = unsafe {
        let active = GetActiveWindow();
        if active.is_invalid() {
            return None;
        }
        // A menu is a window too, and is gone before the dialog is there.
        GetAncestor(active, GA_ROOTOWNER)
    };
    // SAFETY: as above.
    let shown = unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() };
    shown.then_some(Owner(window.0 as isize))
}

thread_local! {
    /// The owner whose dialog this thread is about to show.
    static WAITING: Cell<Option<Owner>> = const { Cell::new(None) };
}

/// Runs `show`, which opens a dialog for the window it is given and returns once it is closed.
pub(super) fn centered<T>(owner: Option<Owner>, show: impl FnOnce(Option<HWND>) -> T) -> T {
    let Some(owner) = owner else {
        return show(None);
    };
    WAITING.set(Some(owner));
    // SAFETY: a hook for this thread alone, with a function of this program. Without one the
    // dialog opens where Windows puts it.
    let hook =
        unsafe { SetWindowsHookExW(WH_CBT, Some(before_activation), None, GetCurrentThreadId()) };
    let result = show(Some(owner.window()));
    if let Ok(hook) = hook {
        // SAFETY: set above and not taken away since.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
    WAITING.set(None);
    result
}

unsafe extern "system" fn before_activation(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HCBT_ACTIVATE as i32
        && let Some(owner) = WAITING.get()
    {
        let dialog = HWND(wparam.0 as *mut _);
        // SAFETY: asks about a live window; for one without an owner the answer is an error.
        if unsafe { GetWindow(dialog, GW_OWNER) }.is_ok_and(|w| w == owner.window()) {
            WAITING.set(None);
            center(dialog, owner.window());
        }
    }
    // SAFETY: passes on what was given.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn center(dialog: HWND, owner: HWND) {
    let (mut own, mut over) = (RECT::default(), RECT::default());
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: everything written to is ours and `info` says its size. A window that is gone makes
    // the calls fail.
    unsafe {
        let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(dialog, &mut own).is_err()
            || GetWindowRect(owner, &mut over).is_err()
            || !GetMonitorInfoW(monitor, &mut info).as_bool()
        {
            return;
        }
        let edges = |r: RECT| (r.left, r.top, r.right, r.bottom);
        let size = (own.right - own.left, own.bottom - own.top);
        let (x, y) = super::middle(size, edges(over), edges(info.rcWork));
        let _ = SetWindowPos(
            dialog,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
