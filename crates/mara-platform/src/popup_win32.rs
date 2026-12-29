//! Popup windows on Windows: owned, layered `WS_POPUP` windows that never take
//! focus and have no taskbar entry. `UpdateLayeredWindow` puts position, size
//! and premultiplied pixels on screen in one step, so nothing flickers and the
//! shadow is translucent.

use super::Frame;
use mara_scene::Damage;
use mara_scene::host::PopupKind;
use mara_types::IntRect;
use std::cell::Cell;
use std::rc::Rc;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW,
    HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, ScreenToClient, SelectObject,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, HTCLIENT, HTTRANSPARENT, HWND_TOP, MA_NOACTIVATE, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_MOUSEACTIVATE,
    WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCRBUTTONDOWN, WS_CLIPSIBLINGS, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use winit::platform::windows::{MonitorHandleExtWindows, WindowAttributesExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};

const POPUP_SUBCLASS: usize = 0x4D50_4F50; // "MPOP"
const OWNER_SUBCLASS: usize = 0x4D4F_574E; // "MOWN"

thread_local! {
    /// The user pressed on a title bar or border, which winit reports to no one.
    static FRAME_PRESS: Cell<bool> = const { Cell::new(false) };
}

fn hwnd_of(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Window handles fit in 32 bits. Only the X11 drag source looks at it.
pub(super) fn native_id(window: &Window) -> Option<u32> {
    hwnd_of(window).map(|hwnd| hwnd.0 as usize as u32)
}

pub(super) struct Backend;

impl Backend {
    pub fn new(window: &Window) -> Option<Self> {
        hwnd_of(window).map(|_| Self)
    }

    /// The part of each monitor that the taskbar leaves free.
    pub fn work_areas(&mut self, window: &Window) -> Vec<IntRect> {
        window
            .available_monitors()
            .filter_map(|monitor| {
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let handle = HMONITOR(monitor.hmonitor() as *mut _);
                // SAFETY: `info` is writable and its size is set.
                let found = unsafe { GetMonitorInfoW(handle, &mut info) };
                let r = info.rcWork;
                found
                    .as_bool()
                    .then(|| IntRect::from_ltrb(r.left, r.top, r.right, r.bottom))
            })
            .collect()
    }

    /// Layered windows always blend.
    pub fn translucent(&mut self) -> bool {
        true
    }

    pub fn take_frame_press(&mut self) -> bool {
        FRAME_PRESS.replace(false)
    }

    /// Drop targets note where a file drag is, see `drag::win32_target`.
    pub fn pointer(&mut self, _window: &Window) -> Option<(i32, i32)> {
        None
    }
}

pub(super) fn attributes(
    attrs: WindowAttributes,
    owner: &Window,
    kind: PopupKind,
) -> Option<WindowAttributes> {
    Some(
        attrs
            .with_owner_window(hwnd_of(owner)?.0 as isize)
            .with_skip_taskbar(true)
            // The pointer passes through a tooltip, drags included.
            .with_drag_and_drop(kind == PopupKind::Menu),
    )
}

pub(super) struct Surface {
    hwnd: HWND,
    dc: HDC,
    bitmap: Option<Bitmap>,
    /// Shared with the window procedure: where the pointer is taken.
    input: Rc<Cell<IntRect>>,
    shown: bool,
}

/// A top-down 32-bit DIB selected into the surface's device context.
struct Bitmap {
    handle: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    width: u32,
    height: u32,
}

impl Surface {
    pub fn new(
        _backend: &mut Backend,
        window: &Window,
        owner: &Window,
        kind: PopupKind,
    ) -> Option<Self> {
        let hwnd = hwnd_of(window)?;
        let through = match kind {
            PopupKind::Tooltip => WS_EX_TRANSPARENT.0,
            PopupKind::Menu => 0,
        };
        let style = (WS_POPUP.0 | WS_CLIPSIBLINGS.0) as isize;
        let extended =
            (WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | through) as isize;
        let input = Rc::new(Cell::new(IntRect::default()));
        let data = Rc::into_raw(Rc::clone(&input)) as usize;
        // SAFETY: `hwnd` is a live window of this thread; winit has no call
        // for these styles and changes none while the window stays hidden to
        // it. `popup_proc` releases `data` on `WM_NCDESTROY`.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, extended);
            let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(hwnd, None, 0, 0, 0, 0, flags).ok()?;
            if !SetWindowSubclass(hwnd, Some(popup_proc), POPUP_SUBCLASS, data).as_bool() {
                drop(Rc::from_raw(data as *const Cell<IntRect>));
                return None;
            }
            if let Some(owner) = hwnd_of(owner) {
                // Installing it again only replaces it.
                let _ = SetWindowSubclass(owner, Some(owner_proc), OWNER_SUBCLASS, 0);
            }
        }
        // SAFETY: a memory device context compatible with the screen.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        Some(Self {
            hwnd,
            dc,
            bitmap: None,
            input,
            shown: false,
        })
    }

    pub fn present(&mut self, _backend: &mut Backend, _window: &Window, frame: Frame<'_>) -> bool {
        self.input.set(frame.input);
        let resized = !self
            .bitmap
            .as_ref()
            .is_some_and(|b| (b.width, b.height) == (frame.width, frame.height));
        if resized && self.resize(frame.width, frame.height).is_none() {
            return false;
        }
        let Some(bitmap) = &self.bitmap else {
            return false;
        };
        let len = bitmap.width as usize * bitmap.height as usize;
        if frame.pixels.len() != len {
            return false;
        }
        // SAFETY: the DIB holds `len` pixels of four bytes and nothing else
        // draws into it while this borrow lives.
        let bits = unsafe { std::slice::from_raw_parts_mut(bitmap.bits, len) };
        match frame.damage {
            Damage::Rects(rects) if !resized => {
                let whole = IntRect::new(0, 0, bitmap.width as i32, bitmap.height as i32);
                for area in rects.iter().filter_map(|r| r.intersect(whole)) {
                    for y in area.y..area.bottom() {
                        let start = y as usize * bitmap.width as usize + area.x as usize;
                        let row = start..start + area.width as usize;
                        bits[row.clone()].copy_from_slice(&frame.pixels[row]);
                    }
                }
            }
            _ => bits.copy_from_slice(frame.pixels),
        }
        let at = POINT {
            x: frame.at.0,
            y: frame.at.1,
        };
        let size = SIZE {
            cx: frame.width as i32,
            cy: frame.height as i32,
        };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: every pointer is to a local that outlives the call, and the
        // source context holds a bitmap of `size`.
        let updated = unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(self.dc),
                Some(&origin),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
        if updated.is_err() {
            return false;
        }
        if !self.shown {
            // SAFETY: a live window of this thread.
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            self.shown = true;
        }
        true
    }

    fn resize(&mut self, width: u32, height: u32) -> Option<()> {
        self.release_bitmap();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: i32::try_from(width).ok()?,
                // Negative: rows from the top.
                biHeight: -i32::try_from(height).ok()?,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` describes the bitmap and `bits` receives its pixels.
        let handle =
            unsafe { CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) }
                .ok()?;
        // SAFETY: both handles are live and owned here.
        let previous = unsafe { SelectObject(self.dc, HGDIOBJ(handle.0)) };
        self.bitmap = Some(Bitmap {
            handle,
            previous,
            bits: bits.cast(),
            width,
            height,
        });
        Some(())
    }

    fn release_bitmap(&mut self) {
        if let Some(bitmap) = self.bitmap.take() {
            // SAFETY: restores what the context held, then frees the bitmap,
            // which is no longer selected anywhere.
            unsafe {
                SelectObject(self.dc, bitmap.previous);
                let _ = DeleteObject(HGDIOBJ(bitmap.handle.0));
            }
        }
    }

    pub fn raise(&mut self, _backend: &mut Backend) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: a live window of this thread.
        let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_TOP), 0, 0, 0, 0, flags) };
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the window is still alive: its `Arc` is dropped after this.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.release_bitmap();
        // SAFETY: created in `new` and not used afterwards.
        let _ = unsafe { DeleteDC(self.dc) };
    }
}

/// Keeps a popup from being activated and lets the pointer through outside its
/// content.
unsafe extern "system" fn popup_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let mut at = POINT {
                x: i32::from(lparam.0 as u16 as i16),
                y: i32::from((lparam.0 >> 16) as u16 as i16),
            };
            // SAFETY: `at` is writable, `hwnd` is the window being asked.
            let _ = unsafe { ScreenToClient(hwnd, &mut at) };
            // SAFETY: `data` is the `Rc` leaked in `Surface::new`, alive until
            // `WM_NCDESTROY`.
            let input = unsafe { &*(data as *const Cell<IntRect>) }.get();
            let inside =
                at.x >= input.x && at.y >= input.y && at.x < input.right() && at.y < input.bottom();
            // A window below on this thread, the owner, gets what passes.
            let hit = if inside {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            };
            return LRESULT(hit);
        }
        WM_NCDESTROY => {
            // SAFETY: removes this subclass and reclaims its `Rc` exactly once.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(popup_proc), POPUP_SUBCLASS);
                drop(Rc::from_raw(data as *const Cell<IntRect>));
            }
        }
        _ => {}
    }
    // SAFETY: forwarding the arguments this procedure was called with.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Notes presses on the owner's frame: a menu closes on them.
unsafe extern "system" fn owner_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => FRAME_PRESS.set(true),
        WM_NCDESTROY => {
            // SAFETY: removes this subclass from the window being destroyed.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(owner_proc), OWNER_SUBCLASS) };
        }
        _ => {}
    }
    // SAFETY: forwarding the arguments this procedure was called with.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
