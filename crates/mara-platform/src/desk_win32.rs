//! Windows implementation of non-normal window building blocks.
//!
//! Uses live read-modify-write extended window styles (`WS_EX_TRANSPARENT`,
//! `WS_EX_LAYERED`, `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`/`WS_EX_APPWINDOW`),
//! `SetWindowRgn` for cross-process click-through regions, `HWND_BOTTOM` /
//! `HWND_TOPMOST` stacking (demoting behind fullscreen apps), and
//! `SHAppBarMessage` for screen edge reservations.
//!
//! Every OS-calling function takes copied values only so callers cannot hold a
//! `RefCell` borrow across synchronous Windows callbacks.

use crate::desk::{
    AppBarAction, DeskExStyleFlags, ExStyleOwnership, Win32ZOrder, compute_win32_appbar_rect,
    deduplicate_monitor_ids, patch_win32_ex_style, resolve_win32_layer, scale_rects_to_px,
    scale_thickness_px, should_update_appbar_rect, win32_clamp_appbar_rect, win32_monitor_id,
};
use mara_types::{
    ClickThrough, EdgeReserve, IntRect, MonitorInfo, ScreenEdge, SharedStr, WindowLayer,
};
use std::mem::size_of;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DISPLAY_DEVICEW, DeleteObject, EnumDisplayDevicesW, GetMonitorInfoW,
    HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA,
    RegisterWindowMessageW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WM_APP,
};
use windows::core::{PCWSTR, w};
use winit::platform::windows::MonitorHandleExtWindows;
use winit::window::Window;

/// Win32 `MONITORINFOF_PRIMARY` flag value.
const MONITORINFOF_PRIMARY: u32 = 1;
/// Win32 `EDD_GET_DEVICE_INTERFACE_NAME` flag for `EnumDisplayDevicesW`.
const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;

/// Custom window message sent by Windows Explorer when AppBar layout changes.
pub(crate) const WM_MARA_APPBAR: u32 = WM_APP + 0x4D41;

/// Non-normal window state stored inside `win32::SharedState`.
#[derive(Clone, Debug)]
pub(crate) struct Win32DeskState {
    pub(crate) flags: DeskExStyleFlags,
    pub(crate) ownership: ExStyleOwnership,
    pub(crate) layer: WindowLayer,
    pub(crate) fullscreen_app: bool,
    pub(crate) appbar: Option<EdgeReserve>,
    pub(crate) last_appbar_rect: Option<IntRect>,
}

impl Default for Win32DeskState {
    fn default() -> Self {
        Self {
            flags: DeskExStyleFlags {
                click_through_all: false,
                no_focus: false,
                show_in_taskbar: true,
            },
            ownership: ExStyleOwnership::default(),
            layer: WindowLayer::Normal,
            fullscreen_app: false,
            appbar: None,
            last_appbar_rect: None,
        }
    }
}

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

/// Registers the `"TaskbarCreated"` broadcast message lazily when a desk window is configured.
pub(crate) fn ensure_taskbar_created_msg() -> u32 {
    let existing = TASKBAR_CREATED_MSG.load(Ordering::Acquire);
    if existing != 0 {
        return existing;
    }
    // SAFETY: static null-terminated UTF-16 string literal.
    let id = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    TASKBAR_CREATED_MSG.store(id, Ordering::Release);
    id
}

/// Returns the cached `"TaskbarCreated"` message id (`0` if no desk window asked for it).
pub(crate) fn taskbar_created_msg() -> u32 {
    TASKBAR_CREATED_MSG.load(Ordering::Relaxed)
}

fn edge_to_abe(edge: ScreenEdge) -> u32 {
    match edge {
        ScreenEdge::Left => ABE_LEFT,
        ScreenEdge::Top => ABE_TOP,
        ScreenEdge::Right => ABE_RIGHT,
        ScreenEdge::Bottom => ABE_BOTTOM,
    }
}

fn monitor_bounds_for_hwnd(hwnd: HWND) -> Option<IntRect> {
    // SAFETY: `hwnd` is a live window handle.
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` is initialized with `cbSize` set and writable.
    if !unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let r = info.monitorInfo.rcMonitor;
    Some(IntRect::from_ltrb(r.left, r.top, r.right, r.bottom))
}

/// Reads live `GWL_EXSTYLE`, patches only Mara-owned bits, and writes back when
/// changed. Returns the updated ownership flags.
pub(crate) fn apply_ex_style(
    hwnd: HWND,
    flags: DeskExStyleFlags,
    ownership: ExStyleOwnership,
) -> ExStyleOwnership {
    // SAFETY: `hwnd` is a live window owned by this thread.
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
    let patch = patch_win32_ex_style(current, flags, ownership);
    if patch.style != current {
        // SAFETY: `hwnd` is a live window owned by this thread; no state borrow is held.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, patch.style as isize);
            if flags.click_through_all {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    patch.ownership
}

/// Applies a `ClickThrough` mode (ex-style for `All`, `SetWindowRgn` for `Regions`).
pub(crate) fn apply_click_through(
    hwnd: HWND,
    flags: DeskExStyleFlags,
    ownership: ExStyleOwnership,
    mode: &ClickThrough,
    scale: f32,
) -> ExStyleOwnership {
    let next_ownership = apply_ex_style(hwnd, flags, ownership);

    match mode {
        ClickThrough::Normal | ClickThrough::All => {
            // SAFETY: Passing `None` resets the window region to the full window.
            unsafe {
                let _ = SetWindowRgn(hwnd, None, true);
            }
        }
        ClickThrough::Regions(rects) => {
            let px_rects = scale_rects_to_px(rects, scale);
            // SAFETY: `CreateRectRgn` allocates an empty region owned here until
            // `SetWindowRgn` succeeds or `DeleteObject` frees it on failure.
            unsafe {
                let total = CreateRectRgn(0, 0, 0, 0);
                if total.is_invalid() {
                    return next_ownership;
                }
                for r in px_rects {
                    let part = CreateRectRgn(r.x, r.y, r.right(), r.bottom());
                    if !part.is_invalid() {
                        let _ = CombineRgn(Some(total), Some(total), Some(part), RGN_OR);
                        let _ = DeleteObject(part.into());
                    }
                }
                // `SetWindowRgn` takes ownership of `total` when it returns non-zero.
                if SetWindowRgn(hwnd, Some(total), true) == 0 {
                    let _ = DeleteObject(total.into());
                }
            }
        }
    }
    next_ownership
}

/// Updates window z-order layer (`Desktop`, `Normal`, or `AlwaysOnTop`),
/// honoring `ABN_FULLSCREENAPP` demotion.
pub(crate) fn apply_layer(hwnd: HWND, layer: WindowLayer, fullscreen_app: bool) {
    let insert_after = match resolve_win32_layer(layer, fullscreen_app) {
        Win32ZOrder::Bottom => HWND_BOTTOM,
        Win32ZOrder::NotTopmost => HWND_NOTOPMOST,
        Win32ZOrder::Topmost => HWND_TOPMOST,
    };
    // SAFETY: `hwnd` is live and flags keep position, size, and activation intact.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Registers this window as a shell AppBar.
pub(crate) fn register_appbar(hwnd: HWND) {
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: WM_MARA_APPBAR,
        ..Default::default()
    };
    // SAFETY: `abd` is initialized with `cbSize`, `hWnd`, and callback id.
    unsafe {
        let _ = SHAppBarMessage(ABM_NEW, &mut abd);
    }
}

/// Executes a planned AppBar action without holding any state borrow.
/// Returns the updated `last_appbar_rect` to store back in a short borrow.
pub(crate) fn apply_appbar_action(
    hwnd: HWND,
    action: AppBarAction,
    last_rect: Option<IntRect>,
    scale: f32,
) -> Option<IntRect> {
    match action {
        AppBarAction::None => last_rect,
        AppBarAction::RegisterAndPosition(res) => {
            register_appbar(hwnd);
            position_appbar(hwnd, res, None, scale)
        }
        AppBarAction::Position(res) => position_appbar(hwnd, res, last_rect, scale),
        AppBarAction::Remove => {
            remove_appbar(hwnd);
            None
        }
    }
}

/// Re-queries and applies the AppBar reservation rectangle, skipping
/// `ABM_SETPOS` and `SetWindowPos` when the rectangle did not change so two
/// bars cannot loop on `ABN_POSCHANGED`.
pub(crate) fn position_appbar(
    hwnd: HWND,
    reserve: EdgeReserve,
    last_rect: Option<IntRect>,
    scale: f32,
) -> Option<IntRect> {
    let monitor = monitor_bounds_for_hwnd(hwnd)?;
    let thickness_px = scale_thickness_px(reserve.thickness_logical, scale);
    let initial = compute_win32_appbar_rect(monitor, reserve.edge, thickness_px);
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uEdge: edge_to_abe(reserve.edge),
        rc: RECT {
            left: initial.x,
            top: initial.y,
            right: initial.right(),
            bottom: initial.bottom(),
        },
        ..Default::default()
    };
    // SAFETY: `abd` is properly sized and references this live window.
    unsafe {
        let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
    }
    let queried = IntRect::from_ltrb(abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom);
    let final_rect = win32_clamp_appbar_rect(queried, reserve.edge, thickness_px);
    if !should_update_appbar_rect(last_rect, final_rect) {
        return last_rect;
    }
    abd.rc = RECT {
        left: final_rect.x,
        top: final_rect.y,
        right: final_rect.right(),
        bottom: final_rect.bottom(),
    };
    // SAFETY: `ABM_SETPOS` claims the adjusted rect and `SetWindowPos` aligns the HWND.
    unsafe {
        let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
        let _ = SetWindowPos(
            hwnd,
            None,
            final_rect.x,
            final_rect.y,
            final_rect.width.max(1),
            final_rect.height.max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    Some(final_rect)
}

/// Releases an AppBar registration from the shell.
pub(crate) fn remove_appbar(hwnd: HWND) {
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    };
    // SAFETY: `abd` is initialized with `cbSize` and the window handle.
    unsafe {
        let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
    }
}

/// Shows a window without taking focus when `FocusPolicy::Never` is set.
pub(crate) fn show_no_activate(hwnd: HWND) {
    // SAFETY: `hwnd` is a live window owned by this thread.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Queries the monitor device interface path (`EDD_GET_DEVICE_INTERFACE_NAME`)
/// for a GDI display slot name such as `\\.\DISPLAY1`.
fn query_monitor_device_id(slot_utf16: &[u16]) -> Option<String> {
    if slot_utf16.is_empty() {
        return None;
    }
    let mut name_buf: Vec<u16> = slot_utf16.to_vec();
    if name_buf.last() != Some(&0) {
        name_buf.push(0);
    }
    let mut dd = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `name_buf` is null-terminated and lives for the call; `dd.cb` is set.
    let ok = unsafe {
        EnumDisplayDevicesW(
            PCWSTR(name_buf.as_ptr()),
            0,
            &mut dd,
            EDD_GET_DEVICE_INTERFACE_NAME,
        )
    }
    .as_bool();
    if !ok {
        return None;
    }
    let len = dd
        .DeviceID
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(dd.DeviceID.len());
    (len > 0).then(|| String::from_utf16_lossy(&dd.DeviceID[..len]))
}

/// Enumerates connected monitors using `EnumDisplayDevicesW` device interface
/// paths (falling back to slot name, then `HMONITOR` hex) and deduplicates any
/// identical ids.
pub(crate) fn list_monitors(window: &Window) -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = window
        .available_monitors()
        .map(|monitor| {
            let hmon = HMONITOR(monitor.hmonitor() as *mut _);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `info` is writable and `cbSize` matches `MONITORINFOEXW`.
            let ok = unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool();
            if ok {
                let len = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let slot = String::from_utf16_lossy(&info.szDevice[..len]);
                let raw_id = query_monitor_device_id(&info.szDevice[..len]).unwrap_or(slot.clone());
                let id = win32_monitor_id(&raw_id, hmon.0 as isize);
                let mr = info.monitorInfo.rcMonitor;
                let wr = info.monitorInfo.rcWork;
                let bounds_px = IntRect::from_ltrb(mr.left, mr.top, mr.right, mr.bottom);
                let work_area_px = IntRect::from_ltrb(wr.left, wr.top, wr.right, wr.bottom);
                let primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
                MonitorInfo {
                    id,
                    name: monitor
                        .name()
                        .map(SharedStr::from)
                        .or_else(|| (!slot.is_empty()).then(|| SharedStr::from(slot))),
                    bounds_px,
                    work_area_px,
                    scale: monitor.scale_factor() as f32,
                    primary,
                }
            } else {
                let pos = monitor.position();
                let size = monitor.size();
                let bounds_px = IntRect::new(pos.x, pos.y, size.width as i32, size.height as i32);
                let name = monitor.name();
                let id = win32_monitor_id(name.as_deref().unwrap_or(""), hmon.0 as isize);
                MonitorInfo {
                    id,
                    name: name.map(SharedStr::from),
                    bounds_px,
                    work_area_px: bounds_px,
                    scale: monitor.scale_factor() as f32,
                    primary: false,
                }
            }
        })
        .collect();
    deduplicate_monitor_ids(&mut monitors);
    monitors
}
