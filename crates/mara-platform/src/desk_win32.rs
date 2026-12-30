//! Windows implementation of non-normal window building blocks.
//!
//! Uses extended window styles (`WS_EX_TRANSPARENT`, `WS_EX_LAYERED`,
//! `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`), `SetWindowRgn` for cross-process
//! click-through regions, `HWND_BOTTOM`/`HWND_TOPMOST` stacking, and
//! `SHAppBarMessage` for screen edge reservations.

use crate::desk::{
    compute_win32_appbar_rect, compute_win32_ex_style, scale_rects_to_px, scale_thickness_px,
    win32_clamp_appbar_rect, win32_monitor_id,
};
use mara_types::{
    ClickThrough, EdgeReserve, FocusPolicy, IntRect, MonitorInfo, ScreenEdge, SharedStr,
    WindowLayer,
};
use std::mem::size_of;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, GetMonitorInfoW, HMONITOR, HRGN,
    MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_APP,
};
use winit::platform::windows::MonitorHandleExtWindows;
use winit::window::Window;

/// Win32 `MONITORINFOF_PRIMARY` flag value.
const MONITORINFOF_PRIMARY: u32 = 1;

/// Custom window message sent by Windows Explorer when AppBar layout changes.
pub(crate) const WM_MARA_APPBAR: u32 = WM_APP + 0x4D41;

/// Non-normal window state attached lazily to `win32::SharedState`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Win32DeskState {
    pub(crate) click_through_all: bool,
    pub(crate) no_focus: bool,
    pub(crate) show_in_taskbar: bool,
    pub(crate) layer: WindowLayer,
    pub(crate) appbar: Option<EdgeReserve>,
    pub(crate) base_ex_style: u32,
}

impl Win32DeskState {
    pub(crate) fn new(base_ex_style: u32) -> Self {
        Self {
            show_in_taskbar: true,
            base_ex_style,
            ..Self::default()
        }
    }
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
    let hmon = unsafe {
        // SAFETY: `hwnd` is a live window handle.
        MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
    };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` is initialized with `cbSize` set and writable.
    if !unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let r = info.monitorInfo.rcMonitor;
    Some(IntRect::from_ltrb(r.left, r.top, r.right, r.bottom))
}

/// Applies `WS_EX_TRANSPARENT`, `WS_EX_LAYERED`, `WS_EX_NOACTIVATE`, and
/// `WS_EX_TOOLWINDOW`/`WS_EX_APPWINDOW` bits.
pub(crate) fn apply_ex_style(hwnd: HWND, state: &Win32DeskState) {
    let next = compute_win32_ex_style(
        state.base_ex_style,
        state.click_through_all,
        state.no_focus,
        state.show_in_taskbar,
    );
    // SAFETY: `hwnd` is a live window owned by this thread.
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if current != next {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            if state.click_through_all {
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
}

/// Applies a `ClickThrough` mode (ex-style for `All`, `SetWindowRgn` for `Regions`).
pub(crate) fn apply_click_through(
    hwnd: HWND,
    state: &mut Win32DeskState,
    mode: &ClickThrough,
    scale: f32,
) {
    state.click_through_all = matches!(mode, ClickThrough::All);
    apply_ex_style(hwnd, state);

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
                    return;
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
}

/// Updates focusability extended style bit.
pub(crate) fn apply_focus_policy(hwnd: HWND, state: &mut Win32DeskState, policy: FocusPolicy) {
    state.no_focus = policy == FocusPolicy::Never;
    apply_ex_style(hwnd, state);
}

/// Updates taskbar / Alt+Tab visibility.
pub(crate) fn apply_show_in_taskbar(hwnd: HWND, state: &mut Win32DeskState, show: bool) {
    state.show_in_taskbar = show;
    apply_ex_style(hwnd, state);
}

/// Updates window z-order layer (`Desktop`, `Normal`, or `AlwaysOnTop`).
pub(crate) fn apply_layer(hwnd: HWND, state: &mut Win32DeskState, layer: WindowLayer) {
    state.layer = layer;
    let insert_after = match layer {
        WindowLayer::Desktop => HWND_BOTTOM,
        WindowLayer::Normal => HWND_NOTOPMOST,
        WindowLayer::AlwaysOnTop => HWND_TOPMOST,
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

/// Registers, updates, or removes an AppBar edge reservation.
pub(crate) fn apply_edge_reserve(
    hwnd: HWND,
    state: &mut Win32DeskState,
    reserve: Option<EdgeReserve>,
    scale: f32,
) {
    match reserve {
        Some(res) => {
            let was_registered = state.appbar.is_some();
            state.appbar = Some(res);
            if !was_registered {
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
            position_appbar(hwnd, res, scale);
        }
        None => {
            if state.appbar.take().is_some() {
                remove_appbar(hwnd);
            }
        }
    }
}

/// Re-queries and applies the AppBar reservation rectangle after monitor or DPI changes.
pub(crate) fn position_appbar(hwnd: HWND, reserve: EdgeReserve, scale: f32) {
    let Some(monitor) = monitor_bounds_for_hwnd(hwnd) else {
        return;
    };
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

/// Enumerates connected monitors using `MONITORINFOEXW` for stable ids and work areas.
pub(crate) fn list_monitors(window: &Window) -> Vec<MonitorInfo> {
    window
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
                let device = String::from_utf16_lossy(&info.szDevice[..len]);
                let id = win32_monitor_id(&device, hmon.0 as isize);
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
                        .or_else(|| (!device.is_empty()).then(|| SharedStr::from(device))),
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
        .collect()
}

/// Drops unused import warnings when compiling helper constants.
#[allow(dead_code)]
fn _unused_hrgn(_: HRGN) {}
