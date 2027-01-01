//! Child HWND host for DXGI flip-model swapchains on Windows.
//!
//! A flip-model swapchain (`DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL`) permanently
//! prevents later GDI (`softbuffer`) presentation to the same HWND. Hosting the
//! swapchain on a transparent, disabled child HWND leaves the main HWND free
//! for custom framing, Snap Layouts, hit testing, IME, drag and drop,
//! accessibility, popups, and lossless fallback to GDI when the GPU is lost.
//!
//! It is the lowest of the children. Mara draws the whole window into it, and DWM puts the children
//! over each other in their order, so whatever lies below it cannot be seen, although it still gets
//! the clicks: this child lets them through. Windows puts a new child *below* the ones there are,
//! contrary to the words of `CreateWindowEx`. So two rules hold the order, each at the moment a
//! window is made, whichever comes first:
//! - This one goes to the bottom, also one made for a window that moves to the graphics card late,
//!   or after the device was lost.
//! - A native view goes to the top (`Viewport::new` in `mara-webview`), also over other views.
//!
//! Nothing else changes the order: later calls pass `SWP_NOZORDER`.

use std::num::NonZeroIsize;
use std::sync::{Arc, Once};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, HTTRANSPARENT, HWND_BOTTOM,
    IsWindow, RegisterClassExW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    WM_ERASEBKGND, WM_NCDESTROY, WM_NCHITTEST, WM_SIZE, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS,
    WS_DISABLED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TRANSPARENT, WS_VISIBLE,
};
use windows::core::w;
use winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use winit::window::Window;

const SUBCLASS_ID: usize = 0x4D41_5243; // "MARC"
const CLASS_NAME: windows::core::PCWSTR = w!("MaraGpuSurface");

static REGISTER: Once = Once::new();

fn ensure_class(hinstance: HINSTANCE) {
    REGISTER.call_once(|| {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(child_proc),
            hInstance: hinstance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        // SAFETY: `wc` is fully initialized with a static class name and valid proc.
        unsafe {
            let _ = RegisterClassExW(&wc);
        }
    });
}

unsafe extern "system" fn child_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        // SAFETY: forwards all other messages to the default window procedure.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn parent_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    ref_data: usize,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let child = HWND(ref_data as *mut _);
            let mut rect = RECT::default();
            // SAFETY: `hwnd` and `child` are valid live window handles during subclassing.
            unsafe {
                if IsWindow(Some(child)).as_bool() && GetClientRect(hwnd, &mut rect).is_ok() {
                    let w = (rect.right - rect.left).max(1);
                    let h = (rect.bottom - rect.top).max(1);
                    let _ = SetWindowPos(
                        child,
                        None,
                        0,
                        0,
                        w,
                        h,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
        WM_NCDESTROY => {
            // SAFETY: uninstalls this subclass before the parent finishes destroying.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(parent_subclass), id);
            }
        }
        _ => {}
    }
    // SAFETY: forwards every message through the subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Wrapper implementing `mara_gpu::WindowTarget` for the child HWND. It owns
/// that window: a swapchain keeps its target, so the window it presents to
/// cannot be destroyed under it. Dropping the last one removes the parent
/// subclass and the child.
pub(crate) struct ChildTarget {
    parent: Arc<Window>,
    parent_hwnd: isize,
    hwnd: isize,
    hinstance: Option<NonZeroIsize>,
}

impl HasWindowHandle for ChildTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = NonZeroIsize::new(self.hwnd).ok_or(HandleError::Unavailable)?;
        let mut handle = Win32WindowHandle::new(raw);
        handle.hinstance = self.hinstance;
        // SAFETY: the child is destroyed only when this value is dropped, and
        // the handle returned borrows it.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for ChildTarget {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.parent.display_handle()
    }
}

/// Keeps the child HWND of one window and sizes it to the parent.
pub(crate) struct SwapchainHost {
    target: Arc<ChildTarget>,
}

impl SwapchainHost {
    /// Creates a child HWND matching `parent`'s client area.
    pub(crate) fn new(parent: &Arc<Window>) -> Result<Self, String> {
        let raw = parent
            .window_handle()
            .map_err(|e| format!("parent window handle unavailable: {e}"))?;
        let RawWindowHandle::Win32(win32) = raw.as_raw() else {
            return Err("expected Win32 parent window".into());
        };
        let parent_hwnd = HWND(win32.hwnd.get() as *mut _);
        let hinstance = win32
            .hinstance
            .map(|h| HINSTANCE(h.get() as *mut _))
            .unwrap_or_default();
        ensure_class(hinstance);

        let mut rect = RECT::default();
        // SAFETY: reads the live parent's client dimensions.
        unsafe { GetClientRect(parent_hwnd, &mut rect) }
            .map_err(|e| format!("GetClientRect failed: {e}"))?;
        let w = (rect.right - rect.left).max(1);
        let h = (rect.bottom - rect.top).max(1);

        // SAFETY: `CLASS_NAME` is registered and `parent_hwnd` is valid.
        let child_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT,
                CLASS_NAME,
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_DISABLED | WS_CLIPSIBLINGS,
                0,
                0,
                w,
                h,
                Some(parent_hwnd),
                None,
                Some(hinstance),
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        // Below the native views that are there already, see the top of this file.
        // SAFETY: `child_hwnd` is a valid newly created child window.
        unsafe {
            let _ = SetWindowPos(
                child_hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }

        // SAFETY: installs subclass to keep the child HWND sized to the parent client rect.
        let ok = unsafe {
            SetWindowSubclass(
                parent_hwnd,
                Some(parent_subclass),
                SUBCLASS_ID,
                child_hwnd.0 as usize,
            )
        };
        if !ok.as_bool() {
            // SAFETY: clean up child HWND if subclassing fails.
            unsafe {
                let _ = DestroyWindow(child_hwnd);
            }
            return Err("SetWindowSubclass failed".into());
        }

        let target = Arc::new(ChildTarget {
            parent: Arc::clone(parent),
            parent_hwnd: parent_hwnd.0 as isize,
            hwnd: child_hwnd.0 as isize,
            hinstance: win32.hinstance,
        });
        Ok(Self { target })
    }

    pub(crate) fn target(&self) -> Arc<ChildTarget> {
        Arc::clone(&self.target)
    }

    /// Synchronizes the child HWND dimensions with the parent's current client rect.
    pub(crate) fn sync_size(&self) {
        let parent = HWND(self.target.parent_hwnd as *mut _);
        let child = HWND(self.target.hwnd as *mut _);
        let mut rect = RECT::default();
        // SAFETY: resizes the live child HWND to match the parent client rect.
        unsafe {
            if IsWindow(Some(child)).as_bool() && GetClientRect(parent, &mut rect).is_ok() {
                let w = (rect.right - rect.left).max(1);
                let h = (rect.bottom - rect.top).max(1);
                let _ = SetWindowPos(
                    child,
                    None,
                    0,
                    0,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

impl Drop for ChildTarget {
    fn drop(&mut self) {
        let parent = HWND(self.parent_hwnd as *mut _);
        let child = HWND(self.hwnd as *mut _);
        // SAFETY: removes the subclass and destroys the child HWND so the main
        // HWND remains untouched and free for GDI (`softbuffer`) presentation.
        unsafe {
            if IsWindow(Some(parent)).as_bool() {
                let _ = RemoveWindowSubclass(parent, Some(parent_subclass), SUBCLASS_ID);
            }
            if IsWindow(Some(child)).as_bool() {
                let _ = DestroyWindow(child);
            }
            if IsWindow(Some(parent)).as_bool() {
                let _ = InvalidateRect(Some(parent), None, false);
            }
        }
    }
}
