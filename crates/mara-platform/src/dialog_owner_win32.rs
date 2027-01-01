//! The window a dialog of the system belongs to, and the dialog in the middle of it.
//!
//! The dialog runs on a thread of its own. Windows allows an owner on another one, and disables it
//! while the dialog is open. The shell can apply a remembered size during first show. Center
//! pending positions with that size until the dialog paints or the user starts moving it.

use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CWPSTRUCT, CallNextHookEx, GA_ROOTOWNER, GW_OWNER, GetAncestor, GetClassNameW, GetWindow,
    GetWindowRect, IsIconic, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetWindowPos, SetWindowsHookExW, UnhookWindowsHookEx, WH_CALLWNDPROC,
    WINDOWPOS, WM_ENTERSIZEMOVE, WM_INITDIALOG, WM_NCDESTROY, WM_PAINT, WM_SHOWWINDOW,
    WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING,
};

const CENTER_SUBCLASS: usize = 0x4D41_444C;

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
    static MOVING_TO_CENTER: Cell<bool> = const { Cell::new(false) };
}

/// Runs `show`, which opens a dialog for the window it is given and returns once it is closed.
pub(super) fn centered<T>(owner: Option<Owner>, show: impl FnOnce(Option<HWND>) -> T) -> T {
    let Some(owner) = owner else {
        return show(None);
    };
    WAITING.set(Some(owner));
    // SAFETY: a hook for this thread alone, with a function of this program. Without one the
    // dialog opens where Windows puts it.
    let hook = unsafe {
        SetWindowsHookExW(
            WH_CALLWNDPROC,
            Some(before_dialog_message),
            None,
            GetCurrentThreadId(),
        )
    };
    let result = show(Some(owner.window()));
    if let Ok(hook) = hook {
        // SAFETY: set above and not taken away since.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
    WAITING.set(None);
    result
}

unsafe extern "system" fn before_dialog_message(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == 0
        && let Some(owner) = WAITING.get()
    {
        // SAFETY: for HC_ACTION, lParam points to the message being dispatched on this thread.
        let call = unsafe { &*(lparam.0 as *const CWPSTRUCT) };
        let opening = match call.message {
            WM_INITDIALOG => true,
            WM_SHOWWINDOW => call.wParam.0 != 0,
            WM_WINDOWPOSCHANGING => {
                // SAFETY: this message carries a valid WINDOWPOS for the dispatch.
                unsafe {
                    (*(call.lParam.0 as *const WINDOWPOS))
                        .flags
                        .contains(SWP_SHOWWINDOW)
                }
            }
            _ => false,
        };
        // SAFETY: the message's target is on our thread; the class buffer is writable.
        if opening && unsafe { GetWindow(call.hwnd, GW_OWNER) }.is_ok_and(|w| w == owner.window()) {
            let mut class = [0; 8];
            // SAFETY: the message target is live and the buffer is writable.
            let length = unsafe { GetClassNameW(call.hwnd, &mut class) };
            if length == 6 && class[..6] == [b'#', b'3', b'2', b'7', b'7', b'0'].map(u16::from) {
                // SAFETY: the subclass belongs to the dialog's thread and stores a handle value.
                if unsafe {
                    SetWindowSubclass(
                        call.hwnd,
                        Some(center_during_show),
                        CENTER_SUBCLASS,
                        owner.0 as usize,
                    )
                }
                .as_bool()
                {
                    WAITING.set(None);
                }
            }
        }
    }
    // SAFETY: passes on what was given.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn center_during_show(
    dialog: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    owner: usize,
) -> LRESULT {
    match msg {
        WM_PAINT | WM_ENTERSIZEMOVE | WM_NCDESTROY => {
            // SAFETY: the callback is installed on this dialog with this ID.
            unsafe {
                let _ = RemoveWindowSubclass(dialog, Some(center_during_show), id);
            }
        }
        WM_WINDOWPOSCHANGING => {
            // SAFETY: default handling may constrain the size. lParam is writable until return.
            let result = unsafe { DefSubclassProc(dialog, msg, wparam, lparam) };
            // SAFETY: default handling returned, and the message still owns this buffer.
            let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            let mut current = RECT::default();
            // SAFETY: the dialog is on this thread and the output buffer is writable.
            if unsafe { GetWindowRect(dialog, &mut current) }.is_ok() {
                let size = if pos.flags.contains(SWP_NOSIZE) {
                    (current.right - current.left, current.bottom - current.top)
                } else {
                    (pos.cx, pos.cy)
                };
                if let Some((x, y)) = middle(owner, size) {
                    (pos.x, pos.y) = (x, y);
                    pos.flags &= !SWP_NOMOVE;
                }
            }
            return result;
        }
        // A position update can skip WM_WINDOWPOSCHANGING. Correct it before default handling
        // sends size and move notifications, and stop once the dialog starts painting.
        WM_WINDOWPOSCHANGED => center_current(dialog, owner),
        WM_SHOWWINDOW if wparam.0 != 0 => center_current(dialog, owner),
        _ => {}
    }
    // SAFETY: pass the message on to the dialog's own procedure.
    unsafe { DefSubclassProc(dialog, msg, wparam, lparam) }
}

fn center_current(dialog: HWND, owner: usize) {
    let mut rect = RECT::default();
    // SAFETY: the dialog is on this thread and the output buffer is writable.
    if unsafe { GetWindowRect(dialog, &mut rect) }.is_err() {
        return;
    }
    let size = (rect.right - rect.left, rect.bottom - rect.top);
    if let Some((x, y)) = middle(owner, size)
        && (x, y) != (rect.left, rect.top)
        && !MOVING_TO_CENTER.replace(true)
    {
        // SAFETY: only changes placement. The thread-local guard prevents a nested move.
        unsafe {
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
        MOVING_TO_CENTER.set(false);
    }
}

fn middle(owner: usize, size: (i32, i32)) -> Option<(i32, i32)> {
    if size.0 <= 0 || size.1 <= 0 {
        return None;
    }
    let owner = HWND(owner as *mut _);
    let mut rect = RECT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the output buffers are writable. A missing owner or monitor makes the calls fail.
    unsafe {
        let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(owner, &mut rect).is_err()
            || !GetMonitorInfoW(monitor, &mut info).as_bool()
        {
            return None;
        }
    }
    let edges = |r: RECT| (r.left, r.top, r.right, r.bottom);
    Some(super::middle(size, edges(rect), edges(info.rcWork)))
}
