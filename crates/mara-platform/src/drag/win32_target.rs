//! Windows OLE `IDropTarget` wrapper that keeps `winit`'s `CF_HDROP` file drop
//! intact while adding `CF_UNICODETEXT`, `PNG`, and `CF_DIB` drops (for both
//! Mara-to-Mara and external drags).

use super::super::options::WindowId;
use super::super::runner::LoopMessage;
use super::decode::{decode_dib, decode_png};
use mara_types::{DataDropEvent, DragData, Point, SharedStr};
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_DIB, CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
    IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetPropW;
use windows::core::{Interface, PCWSTR, Ref, Result as WinResult, implement, w};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

thread_local! {
    static FILE_POINT: Cell<Option<Point>> = const { Cell::new(None) };
}

/// Where the pointer was when files last entered or dropped, in logical
/// pixels of the window whose target took them.
pub(crate) fn file_point() -> Option<Point> {
    FILE_POINT.get()
}

/// Owns the window's OLE `IDropTarget` registration.
pub(crate) struct DropTargetGuard {
    hwnd: isize,
    _target: IDropTarget,
}

impl Drop for DropTargetGuard {
    fn drop(&mut self) {
        let hwnd = HWND(self.hwnd as *mut c_void);
        // SAFETY: Balances `RegisterDragDrop` when the window is torn down on the UI thread.
        let _ = unsafe { RevokeDragDrop(hwnd) };
    }
}

/// Replaces `winit`'s `IDropTarget` on `window` with a wrapper that delegates
/// `CF_HDROP` back to `winit` and forwards text/image drops to `proxy`, as
/// drops on the window `id`. Positions are given relative to `coords`, which
/// is that window: a popup's own target passes the window it belongs to.
pub(crate) fn attach(
    window: &Window,
    coords: &Window,
    id: WindowId,
    proxy: EventLoopProxy<LoopMessage>,
) -> Option<DropTargetGuard> {
    let hwnd = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut c_void),
        _ => return None,
    };
    let coords = match coords.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => return None,
    };
    // SAFETY: `OleDropTargetInterface` is the standard OLE property set by `RegisterDragDrop`.
    let prev_ptr = unsafe { GetPropW(hwnd, w!("OleDropTargetInterface")) }.0;
    let prev = (!prev_ptr.is_null()).then(|| {
        // SAFETY: the property is the live `IDropTarget` that is registered now,
        // and this is the UI thread, which registered it. The clone takes a
        // reference of our own; the borrowed one stays the registration's. It
        // never asks for `QueryInterface`, which winit's handler has not
        // implemented.
        let borrowed = std::mem::ManuallyDrop::new(unsafe { IDropTarget::from_raw(prev_ptr) });
        IDropTarget::clone(&borrowed)
    });
    if prev.is_some() {
        // SAFETY: `hwnd` is a live window of this thread. `prev` keeps the
        // revoked target alive.
        let _ = unsafe { RevokeDragDrop(hwnd) };
    }

    let png_cf = register_png_format();
    let on_event: DropCallback = Box::new(move |event| {
        let _ = proxy.send_event(LoopMessage::DataDrop { id, event });
    });
    let target = wrap(coords, png_cf, prev.clone(), on_event);

    // SAFETY: `hwnd` is a live window on the STA UI thread and `target` is a valid `IDropTarget`.
    if unsafe { RegisterDragDrop(hwnd, &target) }.is_err() {
        // Restore `winit`'s drop target if registration failed.
        if let Some(prev) = &prev {
            // SAFETY: `hwnd` is live and `prev` is the target it had before.
            let _ = unsafe { RegisterDragDrop(hwnd, prev) };
        }
        return None;
    }

    Some(DropTargetGuard {
        hwnd: hwnd.0 as isize,
        _target: target,
    })
}

/// The wrapper owns the target it delegates to: whoever holds a reference to
/// the wrapper, as OLE may during a drag, can still call it.
fn wrap(
    coords: isize,
    png_cf: u16,
    prev: Option<IDropTarget>,
    callback: DropCallback,
) -> IDropTarget {
    MaraDropTarget {
        coords,
        png_cf,
        prev: prev.map(Previous),
        state: Mutex::new(DropState {
            delegating: false,
            accepting: false,
            callback,
        }),
    }
    .into()
}

type DropCallback = Box<dyn FnMut(DataDropEvent) + Send>;

struct DropState {
    delegating: bool,
    accepting: bool,
    callback: DropCallback,
}

/// winit's own target, which takes the files.
struct Previous(IDropTarget);

// SAFETY: COM objects made by `implement` must be `Send` and `Sync`. This one
// is declared not agile, so a call from another apartment is handed over to the
// UI thread that registered it, and no code of ours moves it across threads.
unsafe impl Send for Previous {}
// SAFETY: as for `Send`.
unsafe impl Sync for Previous {}

#[implement(IDropTarget, Agile = false)]
struct MaraDropTarget {
    /// The window positions are relative to.
    coords: isize,
    png_cf: u16,
    prev: Option<Previous>,
    state: Mutex<DropState>,
}

fn scale_from_dpi(dpi: u32) -> f64 {
    if dpi > 0 { f64::from(dpi) / 96.0 } else { 1.0 }
}

fn client_to_logical(client: POINT, dpi: u32) -> Point {
    let scale = scale_from_dpi(dpi);
    Point::new(
        (f64::from(client.x) / scale) as f32,
        (f64::from(client.y) / scale) as f32,
    )
}

impl MaraDropTarget {
    fn logical_point(&self, pt: &POINTL) -> Point {
        let hwnd = HWND(self.coords as *mut c_void);
        let mut client = POINT { x: pt.x, y: pt.y };
        // SAFETY: `hwnd` is live and `client` is writable.
        let dpi = unsafe {
            let _ = ScreenToClient(hwnd, &mut client);
            GetDpiForWindow(hwnd)
        };
        client_to_logical(client, dpi)
    }
}

impl IDropTarget_Impl for MaraDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let Some(data) = pdataobj.as_ref() else {
            if !pdweffect.is_null() {
                // SAFETY: Caller-provided non-null output pointer checked above.
                unsafe { *pdweffect = DROPEFFECT_NONE };
            }
            return Ok(());
        };
        if has_format(data, CF_HDROP.0)
            && let Some(Previous(prev)) = &self.prev
        {
            // winit's handler says which files, not where: note it first.
            FILE_POINT.set(Some(self.logical_point(pt)));
            if let Ok(mut st) = self.state.lock() {
                st.delegating = true;
                st.accepting = false;
            }
            let mut eff = if pdweffect.is_null() {
                DROPEFFECT_COPY
            } else {
                // SAFETY: Checked non-null pointer.
                unsafe { *pdweffect }
            };
            // SAFETY: Forwards `CF_HDROP` directly to `winit`'s `FileDropHandler::DragEnter`.
            let res = unsafe { prev.DragEnter(data, grfkeystate, *pt, &mut eff) };
            if !pdweffect.is_null() {
                // SAFETY: Checked non-null pointer.
                unsafe { *pdweffect = eff };
            }
            return res;
        }
        let position = self.logical_point(pt);
        let payload = extract_drag_data(data, self.png_cf);
        let accepting = payload.is_some();
        if let Ok(mut st) = self.state.lock() {
            st.delegating = false;
            st.accepting = accepting;
            if let Some(payload) = payload {
                (st.callback)(DataDropEvent::Enter {
                    position,
                    data: payload,
                });
            }
        }
        if !pdweffect.is_null() {
            // SAFETY: Checked non-null pointer.
            unsafe {
                *pdweffect = if accepting {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let (delegating, accepting) = self
            .state
            .lock()
            .map(|st| (st.delegating, st.accepting))
            .unwrap_or((false, false));
        if delegating && let Some(Previous(prev)) = &self.prev {
            let mut eff = if pdweffect.is_null() {
                DROPEFFECT_COPY
            } else {
                // SAFETY: Checked non-null pointer.
                unsafe { *pdweffect }
            };
            // SAFETY: Forwards to `winit`'s `FileDropHandler::DragOver`.
            let res = unsafe { prev.DragOver(grfkeystate, *pt, &mut eff) };
            if !pdweffect.is_null() {
                // SAFETY: Checked non-null pointer.
                unsafe { *pdweffect = eff };
            }
            return res;
        }
        if accepting {
            let position = self.logical_point(pt);
            if let Ok(mut st) = self.state.lock() {
                (st.callback)(DataDropEvent::Over { position });
            }
        }
        if !pdweffect.is_null() {
            // SAFETY: Checked non-null pointer.
            unsafe {
                *pdweffect = if accepting {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        let (delegating, accepting) = self
            .state
            .lock()
            .map(|mut st| {
                let d = st.delegating;
                let a = st.accepting;
                st.delegating = false;
                st.accepting = false;
                (d, a)
            })
            .unwrap_or((false, false));
        if delegating && let Some(Previous(prev)) = &self.prev {
            // SAFETY: Forwards to `winit`'s `FileDropHandler::DragLeave`.
            return unsafe { prev.DragLeave() };
        }
        if accepting && let Ok(mut st) = self.state.lock() {
            (st.callback)(DataDropEvent::Leave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let delegating = self
            .state
            .lock()
            .map(|mut st| {
                let d = st.delegating;
                st.delegating = false;
                st.accepting = false;
                d
            })
            .unwrap_or(false);
        let Some(data) = pdataobj.as_ref() else {
            return Ok(());
        };
        if (delegating || has_format(data, CF_HDROP.0))
            && let Some(Previous(prev)) = &self.prev
        {
            FILE_POINT.set(Some(self.logical_point(pt)));
            let mut eff = if pdweffect.is_null() {
                DROPEFFECT_COPY
            } else {
                // SAFETY: Checked non-null pointer.
                unsafe { *pdweffect }
            };
            // SAFETY: Forwards `CF_HDROP` directly to `winit`'s `FileDropHandler::Drop`.
            let res = unsafe { prev.Drop(data, grfkeystate, *pt, &mut eff) };
            if !pdweffect.is_null() {
                // SAFETY: Checked non-null pointer.
                unsafe { *pdweffect = eff };
            }
            return res;
        }
        let position = self.logical_point(pt);
        let payload = extract_drag_data(data, self.png_cf);
        let accepted = payload.is_some();
        if let Some(payload) = payload
            && let Ok(mut st) = self.state.lock()
        {
            (st.callback)(DataDropEvent::Drop {
                position,
                data: payload,
            });
        }
        if !pdweffect.is_null() {
            // SAFETY: Checked non-null pointer.
            unsafe {
                *pdweffect = if accepted {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }
}

pub(super) fn register_png_format() -> u16 {
    let name: Vec<u16> = "PNG\0".encode_utf16().collect();
    // SAFETY: `name` is NUL-terminated UTF-16.
    unsafe { RegisterClipboardFormatW(PCWSTR(name.as_ptr())) as u16 }
}

fn format_etc(cf: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

pub(super) fn has_format(data: &IDataObject, cf: u16) -> bool {
    let fmt = format_etc(cf);
    // SAFETY: `fmt` is initialized and valid for `QueryGetData`.
    unsafe { data.QueryGetData(&fmt) == S_OK }
}

pub(super) fn read_hglobal(data: &IDataObject, cf: u16) -> Option<Vec<u8>> {
    let fmt = format_etc(cf);
    // SAFETY: `fmt` is valid; `ReleaseStgMedium` releases the returned medium.
    let mut medium = unsafe { data.GetData(&fmt).ok()? };
    let out = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
        // SAFETY: `tymed` says the union holds a memory handle, which the medium
        // owns until it is released below. `GlobalSize` bytes stay readable while
        // it is locked, and they are copied before the unlock.
        unsafe {
            let hmem = medium.u.hGlobal;
            let len = GlobalSize(hmem);
            let ptr = GlobalLock(hmem);
            let bytes = if ptr.is_null() || len == 0 {
                None
            } else {
                Some(std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec())
            };
            if !ptr.is_null() {
                let _ = GlobalUnlock(hmem);
            }
            bytes
        }
    } else {
        None
    };
    // SAFETY: Balances `GetData`.
    unsafe { ReleaseStgMedium(&mut medium) };
    out
}

pub(super) fn extract_drag_data(data: &IDataObject, png_cf: u16) -> Option<DragData> {
    if png_cf != 0
        && let Some(bytes) = read_hglobal(data, png_cf)
        && let Some(img) = decode_png(&bytes)
    {
        return Some(DragData::Image(img));
    }
    if let Some(bytes) = read_hglobal(data, CF_DIB.0)
        && let Some(img) = decode_dib(&bytes)
    {
        return Some(DragData::Image(img));
    }
    if let Some(bytes) = read_hglobal(data, CF_UNICODETEXT.0) {
        let mut units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        if let Some(nul) = units.iter().position(|&c| c == 0) {
            units.truncate(nul);
        }
        return Some(DragData::Text(SharedStr::from(String::from_utf16_lossy(
            &units,
        ))));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::ClipboardImage;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{DV_E_FORMATETC, E_NOTIMPL};
    use windows::Win32::System::Com::{
        DATADIR_GET, IAdviseSink, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM,
        STGMEDIUM_0,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc};
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    use windows::Win32::UI::Shell::{DROPFILES, SHCreateStdEnumFmtEtc};
    use windows::core::BOOL;

    #[implement(IDataObject)]
    struct TestObj(Vec<(u16, Vec<u8>)>);

    impl IDataObject_Impl for TestObj_Impl {
        fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
            if pformatetcin.is_null() {
                return Err(windows::core::Error::from(DV_E_FORMATETC));
            }
            // SAFETY: checked for null or passed by OLE as a valid pointer.
            let req = unsafe { &*pformatetcin };
            let Some((_, bytes)) = self.0.iter().find(|(cf, _)| *cf == req.cfFormat) else {
                return Err(windows::core::Error::from(DV_E_FORMATETC));
            };
            // SAFETY: the block is new, `bytes.len()` long and locked while written.
            unsafe {
                let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len())?;
                let ptr = GlobalLock(hmem);
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
                let _ = GlobalUnlock(hmem);
                Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: hmem },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                })
            }
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> WinResult<()> {
            Err(windows::core::Error::from(E_NOTIMPL))
        }
        fn QueryGetData(&self, pformatetc: *const FORMATETC) -> windows::core::HRESULT {
            if pformatetc.is_null() {
                return DV_E_FORMATETC;
            }
            // SAFETY: checked for null or passed by OLE as a valid pointer.
            let req = unsafe { &*pformatetc };
            if self.0.iter().any(|(cf, _)| *cf == req.cfFormat) {
                S_OK
            } else {
                DV_E_FORMATETC
            }
        }
        fn GetCanonicalFormatEtc(
            &self,
            _: *const FORMATETC,
            pout: *mut FORMATETC,
        ) -> windows::core::HRESULT {
            if !pout.is_null() {
                // SAFETY: checked for null above.
                unsafe { (*pout).ptd = std::ptr::null_mut() };
            }
            windows::core::HRESULT(0x0004_0130u32 as i32)
        }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> WinResult<()> {
            Err(windows::core::Error::from(E_NOTIMPL))
        }
        fn EnumFormatEtc(&self, dir: u32) -> WinResult<IEnumFORMATETC> {
            if dir != DATADIR_GET.0 as u32 {
                return Err(windows::core::Error::from(E_NOTIMPL));
            }
            let fmts: Vec<FORMATETC> = self.0.iter().map(|(cf, _)| format_etc(*cf)).collect();
            // SAFETY: `fmts` lives across the call, which copies it.
            unsafe { SHCreateStdEnumFmtEtc(&fmts) }
        }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> WinResult<u32> {
            Err(windows::core::Error::from(E_NOTIMPL))
        }
        fn DUnadvise(&self, _: u32) -> WinResult<()> {
            Err(windows::core::Error::from(E_NOTIMPL))
        }
        fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
            Err(windows::core::Error::from(E_NOTIMPL))
        }
    }

    #[implement(IDropTarget)]
    struct MockPrevTarget(Arc<AtomicBool>);

    impl IDropTarget_Impl for MockPrevTarget_Impl {
        fn DragEnter(
            &self,
            _: Ref<IDataObject>,
            _: MODIFIERKEYS_FLAGS,
            _: &POINTL,
            eff: *mut DROPEFFECT,
        ) -> WinResult<()> {
            self.0.store(true, Ordering::SeqCst);
            if !eff.is_null() {
                // SAFETY: checked for null above.
                unsafe { *eff = DROPEFFECT_COPY };
            }
            Ok(())
        }
        fn DragOver(
            &self,
            _: MODIFIERKEYS_FLAGS,
            _: &POINTL,
            eff: *mut DROPEFFECT,
        ) -> WinResult<()> {
            if !eff.is_null() {
                // SAFETY: checked for null above.
                unsafe { *eff = DROPEFFECT_COPY };
            }
            Ok(())
        }
        fn DragLeave(&self) -> WinResult<()> {
            Ok(())
        }
        fn Drop(
            &self,
            _: Ref<IDataObject>,
            _: MODIFIERKEYS_FLAGS,
            _: &POINTL,
            eff: *mut DROPEFFECT,
        ) -> WinResult<()> {
            self.0.store(true, Ordering::SeqCst);
            if !eff.is_null() {
                // SAFETY: checked for null above.
                unsafe { *eff = DROPEFFECT_COPY };
            }
            Ok(())
        }
    }

    #[test]
    fn drop_target_handles_text_image_and_delegates_hdrop() {
        // SAFETY: no preconditions on this test thread; balanced at the end.
        let _ole = unsafe { OleInitialize(None) };
        let got = Arc::new(Mutex::new(Vec::<DataDropEvent>::new()));
        let got_cb = got.clone();
        let prev_called = Arc::new(AtomicBool::new(false));
        let prev: IDropTarget = MockPrevTarget(prev_called.clone()).into();
        let png_cf = register_png_format();
        let wrapper = wrap(
            0,
            png_cf,
            Some(prev),
            Box::new(move |ev| got_cb.lock().unwrap().push(ev)),
        );

        // 1. CF_HDROP must delegate straight to the previous target (winit's file drop).
        let hdrop_bytes = vec![0u8; std::mem::size_of::<DROPFILES>() + 4];
        let files_obj: IDataObject = TestObj(vec![(CF_HDROP.0, hdrop_bytes)]).into();
        let mut eff = DROPEFFECT(0);
        // SAFETY: interfaces and `eff` live across the calls.
        unsafe {
            wrapper
                .DragEnter(
                    &files_obj,
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 0, y: 0 },
                    &mut eff,
                )
                .unwrap();
            wrapper
                .Drop(
                    &files_obj,
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 0, y: 0 },
                    &mut eff,
                )
                .unwrap();
        }
        assert!(prev_called.load(Ordering::SeqCst));
        assert!(got.lock().unwrap().is_empty());

        // 2. CF_UNICODETEXT must deliver `DataDropEvent::Drop` with decoded text.
        let wide: Vec<u8> = "Hello OLE\0"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let text_obj: IDataObject = TestObj(vec![(CF_UNICODETEXT.0, wide)]).into();
        // SAFETY: interfaces and `eff` live across the calls.
        unsafe {
            wrapper
                .Drop(
                    &text_obj,
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 10, y: 20 },
                    &mut eff,
                )
                .unwrap();
        }
        assert_eq!(eff, DROPEFFECT_COPY);

        // 3. PNG + CF_DIB image must decode back to RGBA pixels.
        let img = ClipboardImage {
            width: 2,
            height: 2,
            rgba: Arc::from(vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 10, 20, 30, 255,
            ]),
        };
        let png_bytes = crate::drag::encode_png(&img).unwrap();
        let img_obj: IDataObject = TestObj(vec![(png_cf, png_bytes)]).into();
        // SAFETY: interfaces and `eff` live across the calls.
        unsafe {
            wrapper
                .Drop(
                    &img_obj,
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 5, y: 5 },
                    &mut eff,
                )
                .unwrap();
        }
        assert_eq!(eff, DROPEFFECT_COPY);

        let events = got.lock().unwrap();
        assert!(matches!(
            &events[0],
            DataDropEvent::Drop {
                data: DragData::Text(t),
                ..
            } if t.as_str() == "Hello OLE"
        ));
        assert!(matches!(
            &events[1],
            DataDropEvent::Drop {
                data: DragData::Image(decoded),
                ..
            } if decoded.width == 2 && decoded.height == 2 && &*decoded.rgba == &*img.rgba
        ));

        // SAFETY: balances `OleInitialize`.
        unsafe { OleUninitialize() };
    }

    #[test]
    fn the_wrapper_keeps_the_target_it_delegates_to_alive() {
        let called = Arc::new(AtomicBool::new(false));
        let prev: IDropTarget = MockPrevTarget(called.clone()).into();
        let wrapper = wrap(0, 0, Some(prev.clone()), Box::new(|_| {}));
        let held_by_ole = wrapper.clone();
        // The window goes: the guard drops its reference, winit its own.
        drop(wrapper);
        drop(prev);
        assert_eq!(
            Arc::strong_count(&called),
            2,
            "winit's target is still there"
        );
        drop(held_by_ole);
        assert_eq!(Arc::strong_count(&called), 1, "and goes with the last user");
    }

    #[test]
    fn drop_point_uses_live_dpi_scale() {
        let pt = POINT { x: 150, y: 300 };
        let at_100 = client_to_logical(pt, 96);
        let at_125 = client_to_logical(pt, 120);
        let at_150 = client_to_logical(pt, 144);
        let at_200 = client_to_logical(pt, 192);
        let fallback = client_to_logical(pt, 0);
        assert_eq!(at_100, Point::new(150.0, 300.0));
        assert_eq!(at_125, Point::new(120.0, 240.0));
        assert_eq!(at_150, Point::new(100.0, 200.0));
        assert_eq!(at_200, Point::new(75.0, 150.0));
        assert_eq!(fallback, Point::new(150.0, 300.0));
    }
}
