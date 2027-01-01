//! Windows-specific window subclass: custom frame, native shadow, rounded corners,
//! resize borders, Snap Layouts (`HTMAXBUTTON`) forwarding, dark title bar,
//! maximized insets including auto-hide taskbars, and no white flash.

use crate::desk::{
    AppBarAction, Win32ZOrder, patch_win32_ex_style, resolve_win32_layer, update_desk_and_apply,
};
use crate::desk_win32::{
    WM_MARA_APPBAR, Win32DeskState, apply_appbar_action, apply_click_through, apply_ex_style,
    apply_layer, ensure_taskbar_created_msg, position_appbar, register_appbar, remove_appbar,
    show_no_activate, taskbar_created_msg,
};
use crate::titlebar::{TitlebarHit, hit_test_titlebar};
use mara_scene::host::TitlebarRegions;
use mara_types::{ClickThrough, EdgeReserve, FocusPolicy, Point, WindowLayer};
use std::cell::RefCell;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    ScreenToClient,
};
#[cfg(feature = "dev")]
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Controls::{HOVER_DEFAULT, MARGINS};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
#[cfg(feature = "native-view")]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_HOVER, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABN_FULLSCREENAPP,
    ABN_POSCHANGED, APPBARDATA, DefSubclassProc, RemoveWindowSubclass, SHAppBarMessage,
    SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongPtrW, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    HWND_BOTTOM, IsWindow, IsZoomed, MA_NOACTIVATE, NCCALCSIZE_PARAMS, PostMessageW, SM_CXFRAME,
    SM_CXPADDEDBORDER, SM_CYFRAME, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WINDOWPOS, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
    WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_SETTINGCHANGE,
    WM_STYLECHANGING, WM_WINDOWPOSCHANGING, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
    WS_THICKFRAME,
};
#[cfg(feature = "native-view")]
use windows::Win32::UI::WindowsAndMessaging::{
    IsChild, WM_LBUTTONDBLCLK, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
};
use windows::core::BOOL;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

const SUBCLASS_ID: usize = 0x4D41_5241; // "MARA"
const MK_LBUTTON: usize = 0x0001;

#[derive(Clone, Debug)]
struct SharedState {
    custom_frame: bool,
    resizable: bool,
    maximized: bool,
    fullscreen: bool,
    dark_mode: bool,
    titlebar: TitlebarRegions,
    tracking_nc_leave: bool,
    maximize_hover: bool,
    caption_pointer: Option<CaptionPointer>,
    desk: Option<Box<Win32DeskState>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CaptionPointer {
    Move(Point),
    Leave,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SnapMode {
    Track,
    SystemTrack,
    SystemButton,
}

#[cfg(feature = "dev")]
thread_local! {
    static SNAP_PROBE: std::cell::Cell<(SnapMode, Option<fn(&'static str)>)> =
        const { std::cell::Cell::new((SnapMode::Track, None)) };
}

/// Selects a caption-button probe for the desktop check on this thread.
#[cfg(feature = "dev")]
#[doc(hidden)]
pub fn configure_snap_probe(variant: &str, log: fn(&'static str)) -> &'static str {
    let (mode, name) = match variant {
        "B" => (SnapMode::SystemTrack, "B"),
        "C" => (SnapMode::SystemButton, "C"),
        _ => (SnapMode::Track, "A"),
    };
    SNAP_PROBE.set((mode, Some(log)));
    name
}

fn snap_mode() -> SnapMode {
    #[cfg(feature = "dev")]
    return SNAP_PROBE.get().0;
    #[cfg(not(feature = "dev"))]
    SnapMode::Track
}

/// Handle held by `ManagedWindow` to push state updates into the window subclass.
#[derive(Clone, Debug)]
pub struct Win32WindowState {
    hwnd: isize,
    shared: Rc<RefCell<SharedState>>,
}

impl Win32WindowState {
    pub(crate) fn take_caption_pointer(&self) -> Option<CaptionPointer> {
        self.shared.borrow_mut().caption_pointer.take()
    }

    pub(crate) fn caption_hovered(&self) -> bool {
        self.shared.borrow().maximize_hover
    }

    fn ensure_desk(shared: &mut SharedState) -> &mut Win32DeskState {
        shared.desk.get_or_insert_with(|| {
            // Ensure `"TaskbarCreated"` is registered once a desk window exists.
            let _ = ensure_taskbar_created_msg();
            Box::new(Win32DeskState::default())
        })
    }

    pub fn set_titlebar(&self, regions: TitlebarRegions) {
        self.shared.borrow_mut().titlebar = regions;
    }

    pub fn set_maximized(&self, maximized: bool) {
        let round = update_desk_and_apply(
            &self.shared,
            |s| {
                s.maximized = maximized;
                s.custom_frame && !s.maximized && !s.fullscreen
            },
            |r| r,
        );
        apply_corner_preference(HWND(self.hwnd as *mut _), round);
    }

    pub fn set_fullscreen(&self, fullscreen: bool) {
        let round = update_desk_and_apply(
            &self.shared,
            |s| {
                s.fullscreen = fullscreen;
                s.custom_frame && !s.maximized && !s.fullscreen
            },
            |r| r,
        );
        apply_corner_preference(HWND(self.hwnd as *mut _), round);
    }

    pub fn set_dark_mode(&self, dark: bool) {
        self.shared.borrow_mut().dark_mode = dark;
        apply_dark_mode(HWND(self.hwnd as *mut _), dark);
    }

    pub fn set_click_through(&self, mode: &ClickThrough, scale: f32) {
        let hwnd = HWND(self.hwnd as *mut _);
        let next_ownership = update_desk_and_apply(
            &self.shared,
            |s| {
                let d = Self::ensure_desk(s);
                d.flags.click_through_all = matches!(mode, ClickThrough::All);
                (d.flags, d.ownership)
            },
            |(flags, ownership)| apply_click_through(hwnd, flags, ownership, mode, scale),
        );
        if let Some(d) = self.shared.borrow_mut().desk.as_mut() {
            d.ownership = next_ownership;
        }
    }

    pub fn set_focus_policy(&self, policy: FocusPolicy) {
        let hwnd = HWND(self.hwnd as *mut _);
        let next_ownership = update_desk_and_apply(
            &self.shared,
            |s| {
                let d = Self::ensure_desk(s);
                d.flags.no_focus = policy == FocusPolicy::Never;
                (d.flags, d.ownership)
            },
            |(flags, ownership)| apply_ex_style(hwnd, flags, ownership),
        );
        if let Some(d) = self.shared.borrow_mut().desk.as_mut() {
            d.ownership = next_ownership;
        }
    }

    pub fn set_show_in_taskbar(&self, show: bool) {
        let hwnd = HWND(self.hwnd as *mut _);
        let next_ownership = update_desk_and_apply(
            &self.shared,
            |s| {
                let d = Self::ensure_desk(s);
                d.flags.show_in_taskbar = show;
                (d.flags, d.ownership)
            },
            |(flags, ownership)| apply_ex_style(hwnd, flags, ownership),
        );
        if let Some(d) = self.shared.borrow_mut().desk.as_mut() {
            d.ownership = next_ownership;
        }
    }

    pub fn set_layer(&self, layer: WindowLayer) {
        let hwnd = HWND(self.hwnd as *mut _);
        update_desk_and_apply(
            &self.shared,
            |s| {
                let d = Self::ensure_desk(s);
                d.layer = layer;
                (d.layer, d.fullscreen_app)
            },
            |(layer, fullscreen_app)| apply_layer(hwnd, layer, fullscreen_app),
        );
    }

    pub fn set_edge_reserve(&self, reserve: Option<EdgeReserve>, scale: f32) {
        let hwnd = HWND(self.hwnd as *mut _);
        let next_rect = update_desk_and_apply(
            &self.shared,
            |s| {
                let d = Self::ensure_desk(s);
                match reserve {
                    Some(res) => {
                        let was_registered = d.appbar.is_some();
                        d.appbar = Some(res);
                        let action = if was_registered {
                            AppBarAction::Position(res)
                        } else {
                            d.last_appbar_rect = None;
                            AppBarAction::RegisterAndPosition(res)
                        };
                        (action, d.last_appbar_rect)
                    }
                    None => {
                        let action = if d.appbar.take().is_some() {
                            d.last_appbar_rect = None;
                            AppBarAction::Remove
                        } else {
                            AppBarAction::None
                        };
                        (action, d.last_appbar_rect)
                    }
                }
            },
            |(action, last_rect)| apply_appbar_action(hwnd, action, last_rect, scale),
        );
        if let Some(d) = self.shared.borrow_mut().desk.as_mut() {
            d.last_appbar_rect = next_rect;
        }
    }

    pub fn refresh_appbar(&self, scale: f32) {
        let hwnd = HWND(self.hwnd as *mut _);
        let planned = self
            .shared
            .borrow()
            .desk
            .as_ref()
            .and_then(|d| d.appbar.map(|res| (res, d.last_appbar_rect)));
        if let Some((res, last_rect)) = planned {
            let next_rect = position_appbar(hwnd, res, last_rect, scale);
            if let Some(d) = self.shared.borrow_mut().desk.as_mut() {
                d.last_appbar_rect = next_rect;
            }
        }
    }

    pub fn is_no_focus(&self) -> bool {
        self.shared
            .borrow()
            .desk
            .as_ref()
            .is_some_and(|d| d.flags.no_focus)
    }

    pub fn show_no_activate(&self) {
        show_no_activate(HWND(self.hwnd as *mut _));
    }
}

/// Installs the Mara subclass and DWM attributes on a winit window.
pub fn attach(
    window: &Window,
    custom_frame: bool,
    resizable: bool,
    maximized: bool,
    dark_mode: bool,
) -> Option<Win32WindowState> {
    let Ok(handle) = window.window_handle() else {
        return None;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut _);

    let shared = Rc::new(RefCell::new(SharedState {
        custom_frame,
        resizable,
        maximized,
        fullscreen: false,
        dark_mode,
        titlebar: TitlebarRegions::default(),
        tracking_nc_leave: false,
        maximize_hover: false,
        caption_pointer: None,
        desk: None,
    }));

    apply_dark_mode(hwnd, dark_mode);
    if custom_frame {
        // Keep standard frame styles so Windows provides Aero Snap, native shadow, and animations.
        // SAFETY: `hwnd` is a live window owned by this thread.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let required = (WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0) as isize
                | if resizable {
                    (WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0) as isize
                } else {
                    0
                };
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | required);
        }
        apply_frame_shadow(hwnd);
        apply_corner_preference(hwnd, !maximized);
    }

    let boxed = Box::new(Rc::clone(&shared));
    let ptr = Box::into_raw(boxed) as usize;
    // SAFETY: `hwnd` is valid and `subclass_proc` frees `ptr` on `WM_NCDESTROY`.
    let installed = unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, ptr) };
    if !installed.as_bool() {
        // SAFETY: `ptr` was not accepted by the subclass, so reclaim it immediately.
        unsafe {
            drop(Box::from_raw(ptr as *mut Rc<RefCell<SharedState>>));
        }
        return None;
    }

    if custom_frame {
        // Force Windows to recompute the non-client area via WM_NCCALCSIZE.
        // SAFETY: `hwnd` is valid and the flags only trigger frame recalculation.
        unsafe {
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

    Some(Win32WindowState {
        hwnd: hwnd.0 as isize,
        shared,
    })
}

fn apply_dark_mode(hwnd: HWND, dark: bool) {
    // SAFETY: Guard against stale handles if called during teardown.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return;
    }
    let value = BOOL::from(dark);
    // SAFETY: `value` outlives the call and its size matches `BOOL`.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&value as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

fn apply_corner_preference(hwnd: HWND, rounded: bool) {
    // SAFETY: Guard against stale handles if called during teardown.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return;
    }
    let pref = if rounded {
        DWMWCP_ROUND
    } else {
        DWMWCP_DONOTROUND
    };
    // SAFETY: `pref` outlives the call and matches `DWM_WINDOW_CORNER_PREFERENCE`.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

fn apply_frame_shadow(hwnd: HWND) {
    // Extending a 1 px margin on all sides activates the native DWM shadow without washing out alpha.
    let margins = MARGINS {
        cxLeftWidth: 1,
        cxRightWidth: 1,
        cyTopHeight: 1,
        cyBottomHeight: 1,
    };
    // SAFETY: `hwnd` is valid and `margins` is initialized on the stack.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

fn get_dpi(hwnd: HWND) -> u32 {
    // SAFETY: `hwnd` is valid.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96 } else { dpi }
}

fn resize_border_px(hwnd: HWND) -> (i32, i32) {
    let dpi = get_dpi(hwnd);
    // SAFETY: `GetSystemMetricsForDpi` takes constant metric ids and a valid DPI.
    unsafe {
        let padded = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        let bx = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + padded;
        let by = GetSystemMetricsForDpi(SM_CYFRAME, dpi) + padded;
        (bx, by)
    }
}

fn adjust_for_autohide_taskbar(hwnd: HWND, rect: &mut RECT) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `hwnd` is live and `info` can receive the monitor bounds.
    if !unsafe {
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
    } {
        return;
    }
    // One pixel stays free at the edge where a taskbar hides itself. It is not a rounding error:
    // the taskbar comes up when the pointer reaches the edge of the screen, and it does not where a
    // window covers that edge. So the content of a maximized window is one pixel smaller there.
    // Query per monitor. The system taskbar rectangle describes a single taskbar.
    for (edge, coordinate, inset) in [
        (ABE_LEFT, &mut rect.left, 1),
        (ABE_TOP, &mut rect.top, 1),
        (ABE_RIGHT, &mut rect.right, -1),
        (ABE_BOTTOM, &mut rect.bottom, -1),
    ] {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            uEdge: edge,
            rc: info.rcMonitor,
            ..Default::default()
        };
        // SAFETY: the message takes a live APPBARDATA with size, monitor and edge set.
        if unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut abd) } != 0 {
            *coordinate += inset;
        }
    }
}

fn screen_to_client_point(hwnd: HWND, lparam: LPARAM) -> Option<POINT> {
    // Match Win32 GET_X_LPARAM / GET_Y_LPARAM: sign-extend 16-bit halves for negative monitors.
    let x = ((lparam.0 & 0xFFFF) as u16) as i16 as i32;
    let y = (((lparam.0 >> 16) & 0xFFFF) as u16) as i16 as i32;
    let mut pt = POINT { x, y };
    // SAFETY: `hwnd` is valid and `pt` is writable.
    if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
        Some(pt)
    } else {
        None
    }
}

fn pack_client_lparam(pt: POINT) -> LPARAM {
    // Clamp to signed 16-bit range so extreme coordinates cannot wrap across sign boundaries.
    let cx = pt.x.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16;
    let cy = pt.y.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16;
    LPARAM((((cy as u32) << 16) | cx as u32) as isize)
}

fn track_nonclient_hover(hwnd: HWND) -> bool {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_NONCLIENT | TME_HOVER | TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: HOVER_DEFAULT,
    };
    // SAFETY: `tme` is properly sized and initialized for `hwnd`.
    unsafe { TrackMouseEvent(&mut tme).is_ok() }
}

fn caption_pointer(hwnd: HWND, shared: &RefCell<SharedState>, position: Option<Point>) {
    {
        let mut state = shared.borrow_mut();
        let was_hovered = std::mem::replace(&mut state.maximize_hover, position.is_some());
        state.caption_pointer = match position {
            Some(point) => Some(CaptionPointer::Move(point)),
            None if was_hovered => Some(CaptionPointer::Leave),
            None => return,
        };
    }
    // SAFETY: invalidate the live window to wake the runner without generating client input.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn forward_nc_mouse(hwnd: HWND, msg: u32, wparam: usize, lparam: LPARAM) {
    if let Some(pt) = screen_to_client_point(hwnd, lparam) {
        // SAFETY: Posting client-space mouse messages back to our own window keeps hover/press alive.
        unsafe {
            let _ = PostMessageW(Some(hwnd), msg, WPARAM(wparam), pack_client_lparam(pt));
        }
    }
}

/// Set when Windows says a setting changed.
pub(crate) static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);

/// Set when Windows reports a monitor layout or DPI change.
pub(crate) static MONITORS_CHANGED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    ref_data: usize,
) -> LRESULT {
    let state_ptr = ref_data as *mut Rc<RefCell<SharedState>>;
    if state_ptr.is_null() {
        // SAFETY: Forward unhandled messages when no state pointer is present.
        return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Release any registered AppBar, remove subclass, and reclaim the boxed Rc.
        unsafe {
            let has_appbar = (*state_ptr)
                .borrow()
                .desk
                .as_ref()
                .is_some_and(|d| d.appbar.is_some());
            if has_appbar {
                remove_appbar(hwnd);
            }
            let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            drop(Box::from_raw(state_ptr));
            return res;
        }
    }

    // Clone the Rc onto the stack so a re-entrant WM_NCDESTROY (e.g. pumped by SHAppBarMessage
    // or DefSubclassProc) cannot drop SharedState while this frame is still running.
    // SAFETY: `state_ptr` stays alive until `WM_NCDESTROY` removes the subclass.
    let shared = unsafe { Rc::clone(&*state_ptr) };

    // Handle Explorer restart broadcast ("TaskbarCreated"): re-register any
    // AppBar and restore z-order layer.
    let tc_msg = taskbar_created_msg();
    if tc_msg != 0 && msg == tc_msg {
        let planned = {
            let mut s = shared.borrow_mut();
            s.desk.as_mut().map(|d| {
                d.last_appbar_rect = None;
                (d.appbar, d.layer, d.fullscreen_app)
            })
        };
        if let Some((appbar, layer, fullscreen_app)) = planned {
            if let Some(res) = appbar {
                let scale = get_dpi(hwnd) as f32 / 96.0;
                register_appbar(hwnd);
                let next_rect = position_appbar(hwnd, res, None, scale);
                if let Some(d) = shared.borrow_mut().desk.as_mut() {
                    d.last_appbar_rect = next_rect;
                }
            }
            apply_layer(hwnd, layer, fullscreen_app);
        }
        // SAFETY: Forward broadcast message unchanged.
        return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    }

    #[cfg(feature = "dev")]
    if let Some(log) = SNAP_PROBE.get().1 {
        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_NCMOUSEHOVER => log("WM_NCMOUSEHOVER"),
            WM_NCMOUSELEAVE => log("WM_NCMOUSELEAVE"),
            WM_MOUSELEAVE => log("WM_MOUSELEAVE"),
            _ => {}
        }
    }

    #[cfg(feature = "native-view")]
    if matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_MBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_NCLBUTTONDOWN
    ) && !shared
        .borrow()
        .desk
        .as_ref()
        .is_some_and(|desk| desk.flags.no_focus)
    {
        // SAFETY: this is a press on the main HWND. Only take focus from one of its
        // children in the active window. A press on a native child goes to that child.
        unsafe {
            if GetActiveWindow() == hwnd && IsChild(hwnd, GetFocus()).as_bool() {
                let _ = SetFocus(Some(hwnd));
            }
        }
    }

    match msg {
        WM_STYLECHANGING if wparam.0 == GWL_EXSTYLE.0 as usize && lparam.0 != 0 => {
            let desk_bits = shared
                .borrow()
                .desk
                .as_ref()
                .map(|d| (d.flags, d.ownership));
            if let Some((flags, ownership)) = desk_bits {
                // SAFETY: `lParam` points to a mutable `STYLESTRUCT` for `WM_STYLECHANGING`.
                let next_ownership = unsafe {
                    let ss = &mut *(lparam.0 as *mut STYLESTRUCT);
                    let patched = patch_win32_ex_style(ss.styleNew, flags, ownership);
                    ss.styleNew = patched.style;
                    patched.ownership
                };
                if let Some(d) = shared.borrow_mut().desk.as_mut() {
                    d.ownership = next_ownership;
                }
            }
            // SAFETY: Forwarding after keeping Mara-owned extended style bits intact.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        WM_MOUSEACTIVATE => {
            let no_focus = shared
                .borrow()
                .desk
                .as_ref()
                .is_some_and(|d| d.flags.no_focus);
            if no_focus {
                return LRESULT(MA_NOACTIVATE as isize);
            }
            // SAFETY: Forwarding unhandled activation message.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        WM_WINDOWPOSCHANGING => {
            let pin_bottom = shared.borrow().desk.as_ref().is_some_and(|d| {
                resolve_win32_layer(d.layer, d.fullscreen_app) == Win32ZOrder::Bottom
                    && (d.layer == WindowLayer::Desktop || d.fullscreen_app)
            });
            if pin_bottom && lparam.0 != 0 {
                // SAFETY: `lParam` points to a mutable `WINDOWPOS` for `WM_WINDOWPOSCHANGING`.
                unsafe {
                    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                    wp.hwndInsertAfter = HWND_BOTTOM;
                }
            }
            // SAFETY: Forwarding after optionally pinning desktop/fullscreen z-order.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        WM_MARA_APPBAR if wparam.0 as u32 == ABN_POSCHANGED => {
            let planned = shared
                .borrow()
                .desk
                .as_ref()
                .and_then(|d| d.appbar.map(|res| (res, d.last_appbar_rect)));
            if let Some((res, last_rect)) = planned {
                let scale = get_dpi(hwnd) as f32 / 96.0;
                let next_rect = position_appbar(hwnd, res, last_rect, scale);
                if let Some(d) = shared.borrow_mut().desk.as_mut() {
                    d.last_appbar_rect = next_rect;
                }
            }
            LRESULT(0)
        }

        WM_MARA_APPBAR if wparam.0 as u32 == ABN_FULLSCREENAPP => {
            let entering = lparam.0 != 0;
            let planned = {
                let mut s = shared.borrow_mut();
                s.desk.as_mut().map(|d| {
                    d.fullscreen_app = entering;
                    d.layer
                })
            };
            if let Some(layer) = planned {
                apply_layer(hwnd, layer, entering);
            }
            LRESULT(0)
        }

        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            MONITORS_CHANGED.store(true, Ordering::Release);
            let planned = shared
                .borrow()
                .desk
                .as_ref()
                .and_then(|d| d.appbar.map(|res| (res, d.last_appbar_rect)));
            if let Some((res, last_rect)) = planned {
                let scale = get_dpi(hwnd) as f32 / 96.0;
                let next_rect = position_appbar(hwnd, res, last_rect, scale);
                if let Some(d) = shared.borrow_mut().desk.as_mut() {
                    d.last_appbar_rect = next_rect;
                }
            }
            // SAFETY: Forwarding display/DPI change message to winit.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        // Sent to every top level window; the runner reads the settings again.
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            SETTINGS_CHANGED.store(true, Ordering::Release);
            // SAFETY: Forwarding the message unchanged.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        // Suppress GDI white background erase to avoid a white flash before the first frame.
        WM_ERASEBKGND => LRESULT(1),

        WM_NCCALCSIZE if wparam.0 != 0 => {
            let (custom_frame, fullscreen) = {
                let s = shared.borrow();
                (s.custom_frame, s.fullscreen)
            };
            if !custom_frame {
                // SAFETY: Default handling for native system frames.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            }
            // SAFETY: When `wParam != 0`, `lParam` points to a valid `NCCALCSIZE_PARAMS`.
            let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
            // SAFETY: `hwnd` is live.
            let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
            if zoomed && !fullscreen {
                let (bx, by) = resize_border_px(hwnd);
                params.rgrc[0].left += bx;
                params.rgrc[0].right -= bx;
                params.rgrc[0].top += by;
                params.rgrc[0].bottom -= by;
                adjust_for_autohide_taskbar(hwnd, &mut params.rgrc[0]);
            }
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            shared.borrow_mut().tracking_nc_leave = false;
            caption_pointer(hwnd, &shared, None);
            // SAFETY: let winit handle the real client move and arm its own leave tracking.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        WM_NCHITTEST => {
            let (custom_frame, resizable, fullscreen, titlebar) = {
                let s = shared.borrow();
                (
                    s.custom_frame,
                    s.resizable,
                    s.fullscreen,
                    s.titlebar.clone(),
                )
            };
            if !custom_frame || fullscreen {
                // SAFETY: Default hit testing for system frames and fullscreen windows.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            }

            let Some(pt) = screen_to_client_point(hwnd, lparam) else {
                // SAFETY: Fallback to default hit test.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            };
            let mut client = RECT::default();
            // SAFETY: `hwnd` is live and `client` is writable.
            if unsafe { GetClientRect(hwnd, &mut client) }.is_err() {
                // SAFETY: Fallback to default hit test.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            }

            // SAFETY: `hwnd` is live.
            let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
            if resizable && !zoomed {
                let (bx, by) = resize_border_px(hwnd);
                let left = pt.x < client.left + bx;
                let right = pt.x >= client.right - bx;
                let top = pt.y < client.top + by;
                let bottom = pt.y >= client.bottom - by;
                let edge = match (left, right, top, bottom) {
                    (true, _, true, _) => Some(HTTOPLEFT),
                    (_, true, true, _) => Some(HTTOPRIGHT),
                    (true, _, _, true) => Some(HTBOTTOMLEFT),
                    (_, true, _, true) => Some(HTBOTTOMRIGHT),
                    (_, _, true, _) => Some(HTTOP),
                    (_, _, _, true) => Some(HTBOTTOM),
                    (true, _, _, _) => Some(HTLEFT),
                    (_, true, _, _) => Some(HTRIGHT),
                    _ => None,
                };
                if let Some(hit) = edge {
                    if snap_mode() == SnapMode::SystemButton {
                        caption_pointer(hwnd, &shared, None);
                    }
                    return LRESULT(hit as isize);
                }
            }

            let scale = get_dpi(hwnd) as f32 / 96.0;
            let logical = Point::new(pt.x as f32 / scale, pt.y as f32 / scale);
            let hit = hit_test_titlebar(logical, &titlebar);
            if snap_mode() == SnapMode::SystemButton {
                caption_pointer(
                    hwnd,
                    &shared,
                    (hit == TitlebarHit::MaximizeButton).then_some(logical),
                );
            }
            match hit {
                TitlebarHit::MaximizeButton => LRESULT(HTMAXBUTTON as isize),
                TitlebarHit::Drag => LRESULT(HTCAPTION as isize),
                TitlebarHit::Client => LRESULT(HTCLIENT as isize),
            }
        }

        WM_NCMOUSEMOVE if wparam.0 == HTMAXBUTTON as usize && shared.borrow().custom_frame => {
            let mode = snap_mode();
            if mode != SnapMode::SystemButton {
                if let Some(pt) = screen_to_client_point(hwnd, lparam) {
                    let scale = get_dpi(hwnd) as f32 / 96.0;
                    caption_pointer(
                        hwnd,
                        &shared,
                        Some(Point::new(pt.x as f32 / scale, pt.y as f32 / scale)),
                    );
                }
                if mode == SnapMode::Track && !shared.borrow().tracking_nc_leave {
                    let tracked = track_nonclient_hover(hwnd);
                    shared.borrow_mut().tracking_nc_leave = tracked;
                }
            }
            // SAFETY: the default window procedure receives the original native message.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_NCMOUSELEAVE | WM_NCMOUSEMOVE => {
            if msg == WM_NCMOUSELEAVE {
                shared.borrow_mut().tracking_nc_leave = false;
            }
            caption_pointer(hwnd, &shared, None);
            // SAFETY: pass the native transition through unchanged.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP
            if wparam.0 == HTMAXBUTTON as usize
                && shared.borrow().custom_frame
                && snap_mode() != SnapMode::SystemButton =>
        {
            if let Some(pt) = screen_to_client_point(hwnd, lparam) {
                let scale = get_dpi(hwnd) as f32 / 96.0;
                caption_pointer(
                    hwnd,
                    &shared,
                    Some(Point::new(pt.x as f32 / scale, pt.y as f32 / scale)),
                );
            }
            if msg == WM_NCLBUTTONUP {
                forward_nc_mouse(hwnd, WM_LBUTTONUP, 0, lparam);
            } else {
                forward_nc_mouse(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, lparam);
            }
            LRESULT(0)
        }

        // SAFETY: All other messages use the standard subclass chain.
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}
