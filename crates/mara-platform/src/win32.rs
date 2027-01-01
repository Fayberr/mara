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
use crate::titlebar::{
    FrameResizeEdge, TitlebarHit, hit_test_plain_frame_edge, hit_test_titlebar, map_titlebar_info,
};
use mara_scene::host::TitlebarRegions;
use mara_types::{ClickThrough, EdgeReserve, FocusPolicy, Point, WindowLayer};
use std::cell::RefCell;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMNCRENDERINGPOLICY, DWMNCRP_ENABLED, DWMWA_NCRENDERING_POLICY,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, ScreenToClient,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
#[cfg(feature = "native-view")]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABN_FULLSCREENAPP,
    ABN_POSCHANGED, APPBARDATA, DefSubclassProc, RemoveWindowSubclass, SHAppBarMessage,
    SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GCL_STYLE, GWL_EXSTYLE, GWL_STYLE, GetClassLongPtrW,
    GetClientRect, GetWindowLongPtrW, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT,
    HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_BOTTOM, IsWindow, IsZoomed,
    MA_NOACTIVATE, NCCALCSIZE_PARAMS, PostMessageW, SM_CXFRAME, SM_CXPADDEDBORDER, SM_CYFRAME,
    STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetClassLongPtrW, SetWindowLongPtrW, SetWindowPos, TITLEBARINFOEX, WINDOWPOS, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED, WM_ERASEBKGND, WM_GETTITLEBARINFOEX,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE,
    WM_NCMOUSEMOVE, WM_SETTINGCHANGE, WM_STYLECHANGING, WM_WINDOWPOSCHANGING, WS_CAPTION,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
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
    maximize_hover: bool,
    caption_pointer: Option<CaptionPointer>,
    desk: Option<Box<Win32DeskState>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CaptionPointer {
    Move(Point),
    Leave,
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
        apply_plain_frame(hwnd);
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

fn apply_plain_frame(hwnd: HWND) {
    // Do not extend DWM frame margins into the top client area. DWM only queries
    // WM_NCHITTEST for Snap Layouts when its own titlebar margin is empty, while
    // the shadow comes from the standard frame kept on the other three sides.
    let margins = MARGINS::default();
    let policy = DWMNCRP_ENABLED;
    // SAFETY: `hwnd` is a live window owned by this thread, and both values outlive their calls.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&raw const policy).cast(),
            size_of::<DWMNCRENDERINGPOLICY>() as u32,
        );
        let style = GetClassLongPtrW(hwnd, GCL_STYLE) as u32;
        let plain = style & !(CS_HREDRAW.0 | CS_VREDRAW.0) | CS_DBLCLKS.0;
        SetClassLongPtrW(hwnd, GCL_STYLE, plain as isize);
    }
}

/// Writes Mara's real caption-button screen rects over the default `WM_GETTITLEBARINFOEX` reply.
///
/// # Safety
/// `lparam` must be the `lParam` of a `WM_GETTITLEBARINFOEX` message handled on this thread.
unsafe fn answer_titlebar_info(hwnd: HWND, lparam: LPARAM, titlebar: &TitlebarRegions) {
    const UNAVAILABLE: u32 = 0x1;
    const INVISIBLE: u32 = 0x8000;
    let info = lparam.0 as *mut TITLEBARINFOEX;
    // SAFETY: the sender passes a valid `TITLEBARINFOEX` pointer (or null) with `cbSize` set.
    if info.is_null() || unsafe { (*info).cbSize } < size_of::<TITLEBARINFOEX>() as u32 {
        return;
    }
    let mut corner = POINT::default();
    // SAFETY: `corner` is writable and `hwnd` is the window handling this message.
    if !unsafe { ClientToScreen(hwnd, &mut corner) }.as_bool() {
        return;
    }
    let scale = get_dpi(hwnd) as f32 / 96.0;
    let mapped = map_titlebar_info(titlebar, corner.x, corner.y, scale);
    // SAFETY: checked above; nothing else aliases `info` during synchronous message handling.
    let info = unsafe { &mut *info };
    if let Some(bar) = mapped.titlebar {
        info.rcTitleBar = RECT {
            left: bar.left,
            top: bar.top,
            right: bar.right,
            bottom: bar.bottom,
        };
    }
    // Slots: 0 title bar, 1 reserved, 2 minimize, 3 maximize, 4 help, 5 close.
    let [minimize, maximize, close] = mapped.buttons;
    for (slot, rect) in [(2, minimize), (3, maximize), (4, None), (5, close)] {
        info.rgrect[slot] = match rect {
            Some(r) => RECT {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            None => RECT::default(),
        };
        info.rgstate[slot] = match rect {
            Some(_) => 0,
            None => INVISIBLE | UNAVAILABLE,
        };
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

        WM_GETTITLEBARINFOEX if shared.borrow().custom_frame => {
            // SAFETY: let Windows fill defaults first, then write Mara's real caption rects.
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            let titlebar = shared.borrow().titlebar.clone();
            // SAFETY: `lparam` belongs to this `WM_GETTITLEBARINFOEX` message.
            unsafe { answer_titlebar_info(hwnd, lparam, &titlebar) };
            result
        }

        WM_NCCALCSIZE if wparam.0 != 0 => {
            let (custom_frame, fullscreen) = {
                let s = shared.borrow();
                (s.custom_frame, s.fullscreen)
            };
            if !custom_frame {
                // SAFETY: Default handling for native system frames.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            }
            if !fullscreen {
                // Keep Windows's standard frame on left, right, and bottom, and remove only the top.
                let params = lparam.0 as *mut NCCALCSIZE_PARAMS;
                // SAFETY: When `wParam != 0`, `lParam` points to a valid `NCCALCSIZE_PARAMS`, and no
                // reference to it is held while `DefSubclassProc` updates it.
                return unsafe {
                    let top = (*params).rgrc[0].top;
                    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                    let rect = &mut (*params).rgrc[0];
                    rect.top = top;
                    if IsZoomed(hwnd).as_bool() {
                        rect.top += resize_border_px(hwnd).1;
                        adjust_for_autohide_taskbar(hwnd, rect);
                    }
                    result
                };
            }
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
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

            // SAFETY: let Windows see the plain-frame hit test first; Mara supplies the result.
            let _ = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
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
                if let Some(edge) = hit_test_plain_frame_edge(
                    pt.x,
                    pt.y,
                    client.left,
                    client.top,
                    client.right,
                    client.bottom,
                    bx,
                    by,
                ) {
                    let hit = match edge {
                        FrameResizeEdge::Left => HTLEFT,
                        FrameResizeEdge::Right => HTRIGHT,
                        FrameResizeEdge::Top => HTTOP,
                        FrameResizeEdge::TopLeft => HTTOPLEFT,
                        FrameResizeEdge::TopRight => HTTOPRIGHT,
                        FrameResizeEdge::Bottom => HTBOTTOM,
                        FrameResizeEdge::BottomLeft => HTBOTTOMLEFT,
                        FrameResizeEdge::BottomRight => HTBOTTOMRIGHT,
                    };
                    return LRESULT(hit as isize);
                }
            }

            let scale = get_dpi(hwnd) as f32 / 96.0;
            let logical = Point::new(pt.x as f32 / scale, pt.y as f32 / scale);
            match hit_test_titlebar(logical, &titlebar) {
                TitlebarHit::MaximizeButton => LRESULT(HTMAXBUTTON as isize),
                TitlebarHit::Drag => LRESULT(HTCAPTION as isize),
                TitlebarHit::Client => LRESULT(HTCLIENT as isize),
            }
        }

        WM_NCMOUSEMOVE if wparam.0 == HTMAXBUTTON as usize && shared.borrow().custom_frame => {
            if let Some(pt) = screen_to_client_point(hwnd, lparam) {
                let scale = get_dpi(hwnd) as f32 / 96.0;
                caption_pointer(
                    hwnd,
                    &shared,
                    Some(Point::new(pt.x as f32 / scale, pt.y as f32 / scale)),
                );
            }
            // SAFETY: forward unchanged so Windows keeps its own non-client hover tracking.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_NCMOUSELEAVE | WM_NCMOUSEMOVE => {
            caption_pointer(hwnd, &shared, None);
            // SAFETY: pass the native transition through unchanged.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP
            if wparam.0 == HTMAXBUTTON as usize && shared.borrow().custom_frame =>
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
