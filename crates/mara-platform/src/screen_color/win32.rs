//! The picker on Windows: a window over all monitors shows a picture of the screen, taken before
//! it opened, so the pixel under the pointer is never one of our own. It has its own thread and
//! message loop, and the program behind it goes on.

use super::loupe::{Act, Loupe, Pixels, act};
use mara_types::{Color, IntRect};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, ExcludeClipRect, GdiFlush, GetDC,
    GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectClipRgn, SelectObject,
    SetDIBitsToDevice,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, IDC_CROSS, LoadCursorW, MSG, PostQuitMessage, RegisterClassW,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW,
    SetCursorPos, SetForegroundWindow, ShowWindow, WM_ACTIVATE, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

/// One at a time: a second one would take a picture of the first.
static OPEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static PICKING: RefCell<Option<Picking>> = const { RefCell::new(None) };
    static TAKEN: Cell<Option<Color>> = const { Cell::new(None) };
    static ENDED: Cell<bool> = const { Cell::new(false) };
}

/// Frees `OPEN` however the picker ends.
struct Turn;

impl Drop for Turn {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::Release);
    }
}

pub(super) fn pick() -> Option<Color> {
    if OPEN.swap(true, Ordering::AcqRel) {
        return None;
    }
    let _turn = Turn;
    // SAFETY: changes only this thread, which is ours and has no window yet. Every size and
    // position below is then in real pixels, on each monitor.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let shot = Shot::take()?;
    let area = shot.area;
    PICKING.set(Some(Picking {
        shot,
        at: (0, 0),
        pressed: false,
        loupe: Loupe::new(1.0),
        place: IntRect::default(),
        drawn: Vec::new(),
    }));
    // SAFETY: the class name and procedure are static, and strings end with a zero. Registering
    // the class a second time fails without harm. The handle is used on this thread only.
    let window = unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: w!("MaraScreenColor"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("MaraScreenColor"),
            w!(""),
            WS_POPUP,
            area.x,
            area.y,
            area.width,
            area.height,
            None,
            None,
            None,
            None,
        )
    };
    if let Ok(window) = window {
        let mut pointer = POINT::default();
        // SAFETY: `pointer` and `message` are writable, `window` is ours and lives until the
        // loop ends with it.
        unsafe {
            let _ = GetCursorPos(&mut pointer);
            move_to(window, (pointer.x - area.x, pointer.y - area.y));
            let _ = ShowWindow(window, SW_SHOW);
            let _ = SetForegroundWindow(window);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    }
    PICKING.set(None);
    TAKEN.take()
}

/// A picture of all monitors.
struct Shot {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *const u32,
    /// On the screen.
    area: IntRect,
}

impl Shot {
    fn take() -> Option<Self> {
        // SAFETY: takes constants.
        let metric = |index| unsafe { GetSystemMetrics(index) };
        let area = IntRect::new(
            metric(SM_XVIRTUALSCREEN),
            metric(SM_YVIRTUALSCREEN),
            metric(SM_CXVIRTUALSCREEN),
            metric(SM_CYVIRTUALSCREEN),
        );
        if area.is_empty() {
            return None;
        }
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: the device contexts are checked and given back; the bitmap is as large as the
        // area copied into it. `Shot` owns `dc` and `bitmap` from here on.
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return None;
            }
            let dc = CreateCompatibleDC(Some(screen));
            let info = header(area.width, area.height);
            let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let shot = match bitmap {
                Ok(bitmap) if !dc.is_invalid() && !bits.is_null() => Some(Self {
                    dc,
                    bitmap,
                    previous: SelectObject(dc, bitmap.into()),
                    bits: bits.cast(),
                    area,
                }),
                Ok(bitmap) => {
                    let _ = DeleteObject(bitmap.into());
                    let _ = DeleteDC(dc);
                    None
                }
                Err(_) => {
                    let _ = DeleteDC(dc);
                    None
                }
            };
            let copied = shot.filter(|shot| {
                let (w, h) = (area.width, area.height);
                BitBlt(shot.dc, 0, 0, w, h, Some(screen), area.x, area.y, SRCCOPY).is_ok()
            });
            ReleaseDC(None, screen);
            let _ = GdiFlush();
            copied
        }
    }

    fn pixels(&self) -> Pixels<'_> {
        let (width, height) = (self.area.width, self.area.height);
        // SAFETY: the bitmap has 32 bits for each pixel and no gaps between rows, lives as long
        // as `self`, and nothing draws into it after `take`.
        let bits =
            unsafe { std::slice::from_raw_parts(self.bits, width as usize * height as usize) };
        Pixels {
            bits,
            width,
            height,
        }
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        // SAFETY: both are ours; the bitmap is taken out of the context before it is deleted.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// 32 bits for each pixel, rows from the top.
fn header(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

struct Picking {
    shot: Shot,
    /// The pointer, in the picture.
    at: (i32, i32),
    /// The button went down in this window.
    pressed: bool,
    loupe: Loupe,
    /// The magnifier, in the picture.
    place: IntRect,
    drawn: Vec<u32>,
}

/// Runs `f` unless the picker is over or already at work further up the stack.
fn with<R>(f: impl FnOnce(&mut Picking) -> R) -> Option<R> {
    PICKING.with(|picking| picking.try_borrow_mut().ok()?.as_mut().map(f))
}

fn rect(r: IntRect) -> RECT {
    RECT {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

/// The monitor under a point of the screen, and its scale.
fn monitor_at(x: i32, y: i32) -> Option<(IntRect, f32)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: the values written to are ours, and the size of `info` is set.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    let r = info.rcMonitor;
    let area = IntRect::from_ltrb(r.left, r.top, r.right, r.bottom);
    Some((area, dpi as f32 / 96.0))
}

fn move_to(window: HWND, at: (i32, i32)) {
    let stale = with(|p| {
        let origin = p.shot.area;
        let (monitor, scale) =
            monitor_at(at.0 + origin.x, at.1 + origin.y).unwrap_or((origin, 1.0));
        let monitor = IntRect::new(
            monitor.x - origin.x,
            monitor.y - origin.y,
            monitor.width,
            monitor.height,
        );
        p.at = at;
        p.loupe = Loupe::new(scale);
        let before = std::mem::replace(&mut p.place, p.loupe.place(at, monitor));
        p.loupe.draw(p.shot.pixels(), at, &mut p.drawn);
        [before, p.place]
    });
    for area in stale.into_iter().flatten() {
        // SAFETY: the window is ours and the rectangle lives for the call.
        let _ = unsafe { InvalidateRect(Some(window), Some(&rect(area)), false) };
    }
}

/// Closes the picker. Only the first call counts: closing takes the focus, which cancels too.
fn end(window: HWND, take: bool) {
    if ENDED.replace(true) {
        return;
    }
    if take {
        TAKEN.set(with(|p| p.shot.pixels().color_at(p.at.0, p.at.1)).flatten());
    }
    // SAFETY: the window is ours, on this thread, and nothing is borrowed here.
    let _ = unsafe { DestroyWindow(window) };
}

fn paint(window: HWND) {
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: called for `WM_PAINT` of our window; `EndPaint` follows on every path. `drawn`
    // holds as many pixels as the header given with it says.
    unsafe {
        let dc = BeginPaint(window, &mut paint);
        with(|p| {
            let (at, dirty) = (p.place, paint.rcPaint);
            // Each pixel is painted once, so nothing flickers.
            ExcludeClipRect(dc, at.x, at.y, at.right(), at.bottom());
            let _ = BitBlt(
                dc,
                dirty.left,
                dirty.top,
                dirty.right - dirty.left,
                dirty.bottom - dirty.top,
                Some(p.shot.dc),
                dirty.left,
                dirty.top,
                SRCCOPY,
            );
            SelectClipRgn(dc, None);
            if p.drawn.len() == at.width as usize * at.height as usize {
                SetDIBitsToDevice(
                    dc,
                    at.x,
                    at.y,
                    at.width as u32,
                    at.height as u32,
                    0,
                    0,
                    0,
                    at.height as u32,
                    p.drawn.as_ptr().cast(),
                    &header(at.width, at.height),
                    DIB_RGB_COLORS,
                );
            }
        });
        let _ = EndPaint(window, &paint);
    }
}

/// The pointer in a mouse message. Signed: with monitors side by side it can be negative.
fn pointer(l: LPARAM) -> (i32, i32) {
    (
        i32::from(l.0 as u16 as i16),
        i32::from((l.0 >> 16) as u16 as i16),
    )
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => move_to(window, pointer(l)),
        WM_LBUTTONDOWN => {
            with(|p| p.pressed = true);
        }
        // On release, which would otherwise reach the program below.
        WM_LBUTTONUP if with(|p| p.pressed) == Some(true) => {
            move_to(window, pointer(l));
            end(window, true);
        }
        WM_RBUTTONUP | WM_CLOSE | WM_DISPLAYCHANGE => end(window, false),
        // Another window took the keyboard, so Escape would not arrive any more.
        WM_ACTIVATE if w.0 & 0xffff == 0 => end(window, false),
        WM_KEYDOWN => match act(w.0, l.0 & (1 << 30) != 0) {
            Some(Act::Take) => end(window, true),
            Some(Act::Cancel) => end(window, false),
            Some(Act::Move(dx, dy)) => {
                let to = with(|p| (p.at.0 + p.shot.area.x + dx, p.at.1 + p.shot.area.y + dy));
                if let Some((x, y)) = to {
                    // SAFETY: takes numbers. The move comes back as a message.
                    let _ = unsafe { SetCursorPos(x, y) };
                }
            }
            None => {}
        },
        // SAFETY: ends the loop of this thread, which is ours.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: passes on what Windows handed in.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}
