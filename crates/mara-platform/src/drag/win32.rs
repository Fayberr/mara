//! Windows OLE `DoDragDrop` outgoing drag-and-drop source.

use super::{DragOutcome, encode_png, rgba_to_dib};
use mara_types::{ClipboardImage, DragData, DragRequest, DragResult};
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, E_NOTIMPL,
    E_UNEXPECTED, GlobalFree, HGLOBAL, POINT, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
    HGDIOBJ,
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, DATADIR_GET,
    DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC,
    IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows::Win32::System::Ole::{
    CF_DIB, CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DoDragDrop, IDropSource,
    IDropSource_Impl, OleInitialize, OleUninitialize,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, DROPFILES, IDragSourceHelper, SHCreateStdEnumFmtEtc, SHDRAGIMAGE,
};
use windows::core::{BOOL, Error, HRESULT, PCWSTR, Ref, Result as WinResult, implement};
use winit::window::Window;

pub(crate) fn start_drag(_window: &Window, request: &DragRequest) -> DragOutcome {
    // SAFETY: Balanced OLE initialization on the calling UI thread.
    let ole_inited = unsafe { OleInitialize(None).is_ok() };
    let com_inited = if !ole_inited {
        // SAFETY: no preconditions; balanced below when it succeeds.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() }
    } else {
        false
    };

    let mut payloads: Vec<(u16, Vec<u8>)> = Vec::new();
    match &request.data {
        DragData::Files(paths) => {
            if let Some(bytes) = build_hdrop(paths) {
                payloads.push((CF_HDROP.0, bytes));
            }
        }
        DragData::Text(text) => {
            let mut wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
            let bytes = wide_to_bytes(&mut wide);
            payloads.push((CF_UNICODETEXT.0, bytes));
        }
        DragData::Image(image) => {
            if let Some(png) = encode_png(image) {
                let name: Vec<u16> = "PNG\0".encode_utf16().collect();
                // SAFETY: `name` is NUL-terminated UTF-16.
                let cf = unsafe { RegisterClipboardFormatW(PCWSTR(name.as_ptr())) } as u16;
                if cf != 0 {
                    payloads.push((cf, png));
                }
            }
            if let Some(dib) = rgba_to_dib(image) {
                payloads.push((CF_DIB.0, dib));
            }
        }
        _ => {}
    }

    let result = if payloads.is_empty() {
        DragResult::Cancelled
    } else {
        let data_object: IDataObject = DragDataObject { payloads }.into();
        let drop_source: IDropSource = DragDropSource.into();

        // Attach translucent OS drag preview bitmap when supplied.
        let mut hbmp = HBITMAP::default();
        if let Some(img) = &request.image {
            hbmp = attach_preview(&data_object, img, request.hotspot);
        }

        let mut effect = DROPEFFECT(0);
        // SAFETY: Valid COM interface pointers and out-parameter live across `DoDragDrop`.
        let hr = unsafe { DoDragDrop(&data_object, &drop_source, DROPEFFECT_COPY, &mut effect) };
        if !hbmp.is_invalid() {
            // SAFETY: `hbmp` came from `CreateDIBSection` and is no longer referenced after `DoDragDrop`.
            let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
        }
        if hr == DRAGDROP_S_DROP && (effect.0 & DROPEFFECT_COPY.0) != 0 {
            DragResult::Completed
        } else {
            DragResult::Cancelled
        }
    };

    if ole_inited {
        // SAFETY: Balances `OleInitialize`.
        unsafe { OleUninitialize() };
    } else if com_inited {
        // SAFETY: Balances `CoInitializeEx`.
        unsafe { CoUninitialize() };
    }
    DragOutcome::Done(result)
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

fn wide_to_bytes(wide: &mut [u16]) -> Vec<u8> {
    wide.iter().flat_map(|u| u.to_le_bytes()).collect()
}

fn build_hdrop(paths: &[PathBuf]) -> Option<Vec<u8>> {
    if paths.is_empty() {
        return None;
    }
    let header_len = size_of::<DROPFILES>();
    let mut wide = Vec::<u16>::new();
    for path in paths {
        wide.extend(path.as_os_str().encode_wide());
        wide.push(0);
    }
    wide.push(0); // double NUL terminator
    let mut bytes = vec![0u8; header_len + wide.len() * 2];
    let header = DROPFILES {
        pFiles: header_len as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    // SAFETY: `bytes` is large enough for `DROPFILES`; copying as raw bytes avoids alignment UB.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const header).cast::<u8>(),
            bytes.as_mut_ptr(),
            header_len,
        );
    }
    for (i, u) in wide.iter().enumerate() {
        let at = header_len + i * 2;
        bytes[at..at + 2].copy_from_slice(&u.to_le_bytes());
    }
    Some(bytes)
}

fn bytes_to_hglobal(bytes: &[u8]) -> WinResult<HGLOBAL> {
    // SAFETY: Allocates moveable global memory and copies `bytes` while locked.
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len())?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err(Error::from(E_UNEXPECTED));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }
}

fn attach_preview(
    data_object: &IDataObject,
    image: &ClipboardImage,
    hotspot: Option<mara_types::Point>,
) -> HBITMAP {
    if !image.has_valid_len() || image.width == 0 || image.height == 0 {
        return HBITMAP::default();
    }
    let w = image.width as i32;
    let h = image.height as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: `info` and `bits` outlive the call; on success `bits` points to `w * h * 4` bytes.
    let Ok(hbmp) = (unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) })
    else {
        return HBITMAP::default();
    };
    if !bits.is_null() {
        let dst =
            // SAFETY: `CreateDIBSection` allocated `w * h * 4` writable bytes.
            unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize) };
        for (src, out) in image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            let a = src[3] as u16;
            let premul = |c: u8| ((c as u16 * a) / 255) as u8;
            *out = [premul(src[2]), premul(src[1]), premul(src[0]), src[3]];
        }
    }
    let pt_offset = match hotspot {
        Some(pt) => POINT {
            x: pt.x.round() as i32,
            y: pt.y.round() as i32,
        },
        None => POINT { x: w / 2, y: h / 2 },
    };
    // SAFETY: Standard Shell DragDropHelper creation and `InitializeFromBitmap`.
    if let Ok(helper) = unsafe {
        CoCreateInstance::<_, IDragSourceHelper>(
            &CLSID_DragDropHelper,
            None,
            windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
        )
    } {
        let drag_img = SHDRAGIMAGE {
            sizeDragImage: windows::Win32::Foundation::SIZE { cx: w, cy: h },
            ptOffset: pt_offset,
            hbmpDragImage: hbmp,
            crColorKey: windows::Win32::Foundation::COLORREF(0xFFFF_FFFF), // CLR_NONE
        };
        // SAFETY: `drag_img` outlives the call, `hbmp` is the bitmap made above
        // and `data_object` is live.
        let _ = unsafe { helper.InitializeFromBitmap(&drag_img, data_object) };
    }
    hbmp
}

#[implement(IDataObject)]
struct DragDataObject {
    payloads: Vec<(u16, Vec<u8>)>,
}

impl IDataObject_Impl for DragDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
        if pformatetcin.is_null() {
            return Err(Error::from(DV_E_FORMATETC));
        }
        // SAFETY: Checked non-null caller pointer.
        let req = unsafe { &*pformatetcin };
        let Some((_, bytes)) = self.payloads.iter().find(|(cf, _)| *cf == req.cfFormat) else {
            return Err(Error::from(DV_E_FORMATETC));
        };
        let hmem = bytes_to_hglobal(bytes)?;
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hmem },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        })
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if pformatetc.is_null() {
            return DV_E_FORMATETC;
        }
        // SAFETY: Checked non-null caller pointer.
        let req = unsafe { &*pformatetc };
        if self.payloads.iter().any(|(cf, _)| *cf == req.cfFormat) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            // SAFETY: Checked non-null caller pointer.
            unsafe { (*pformatetcout).ptd = std::ptr::null_mut() };
        }
        HRESULT(0x0004_0130u32 as i32) // DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> WinResult<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET.0 as u32 {
            return Err(Error::from(E_NOTIMPL));
        }
        let formats: Vec<FORMATETC> = self
            .payloads
            .iter()
            .map(|(cf, _)| format_etc(*cf))
            .collect();
        // SAFETY: `formats` lives across `SHCreateStdEnumFmtEtc`, which copies it.
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Ref<IAdviseSink>,
    ) -> WinResult<u32> {
        Err(Error::from(E_NOTIMPL))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
        Err(Error::from(E_NOTIMPL))
    }
}

#[implement(IDropSource)]
struct DragDropSource;

impl IDropSource_Impl for DragDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drag::win32_target::{
        extract_drag_data, has_format, read_hglobal, register_png_format,
    };
    use std::sync::{Arc, Mutex};
    use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl};

    #[implement(IDropTarget)]
    struct CaptureTarget {
        png_cf: u16,
        captured: Arc<Mutex<Vec<(bool, Option<DragData>)>>>,
    }

    impl IDropTarget_Impl for CaptureTarget_Impl {
        fn DragEnter(
            &self,
            pdataobj: Ref<IDataObject>,
            _: MODIFIERKEYS_FLAGS,
            _: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            if let Some(data) = pdataobj.as_ref() {
                let is_hdrop = has_format(data, CF_HDROP.0);
                let parsed = if is_hdrop {
                    None
                } else {
                    extract_drag_data(data, self.png_cf)
                };
                self.captured.lock().unwrap().push((is_hdrop, parsed));
            }
            if !pdweffect.is_null() {
                // SAFETY: OLE passes a writable effect; checked for null above.
                unsafe { *pdweffect = DROPEFFECT_COPY };
            }
            Ok(())
        }
        fn DragOver(
            &self,
            _: MODIFIERKEYS_FLAGS,
            _: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            if !pdweffect.is_null() {
                // SAFETY: OLE passes a writable effect; checked for null above.
                unsafe { *pdweffect = DROPEFFECT_COPY };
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
            _: &windows::Win32::Foundation::POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            if !pdweffect.is_null() {
                // SAFETY: OLE passes a writable effect; checked for null above.
                unsafe { *pdweffect = DROPEFFECT_COPY };
            }
            Ok(())
        }
    }

    #[test]
    fn real_ole_data_object_delivers_files_text_png_and_dib() {
        // SAFETY: no preconditions on this test thread; balanced at the end.
        let _ = unsafe { OleInitialize(None) };
        let png_cf = register_png_format();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let target: IDropTarget = CaptureTarget {
            png_cf,
            captured: captured.clone(),
        }
        .into();

        // 1. Files (`CF_HDROP`)
        let hdrop = build_hdrop(&[PathBuf::from(r"C:\tmp\mara-test.txt")]).expect("hdrop");
        let files_obj: IDataObject = DragDataObject {
            payloads: vec![(CF_HDROP.0, hdrop)],
        }
        .into();
        let got_hdrop = read_hglobal(&files_obj, CF_HDROP.0).expect("CF_HDROP bytes");
        assert!(got_hdrop.len() > size_of::<DROPFILES>());
        let mut eff = DROPEFFECT(0);
        // SAFETY: interfaces and out parameters live across the calls.
        unsafe {
            target
                .DragEnter(
                    &files_obj,
                    MODIFIERKEYS_FLAGS(0),
                    windows::Win32::Foundation::POINTL { x: 0, y: 0 },
                    &mut eff,
                )
                .unwrap();
        }
        assert_eq!(eff, DROPEFFECT_COPY);

        // 2. Text (`CF_UNICODETEXT`)
        let mut wide: Vec<u16> = "Hello Win32 Drag\0".encode_utf16().collect();
        let text_obj: IDataObject = DragDataObject {
            payloads: vec![(CF_UNICODETEXT.0, wide_to_bytes(&mut wide))],
        }
        .into();
        // SAFETY: interfaces and out parameters live across the calls.
        unsafe {
            target
                .DragEnter(
                    &text_obj,
                    MODIFIERKEYS_FLAGS(0),
                    windows::Win32::Foundation::POINTL { x: 0, y: 0 },
                    &mut eff,
                )
                .unwrap();
        }

        // 3. Image (`PNG` + `CF_DIB` + `IDragSourceHelper` preview bitmap)
        let img = ClipboardImage {
            width: 2,
            height: 2,
            rgba: Arc::from(vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
            ]),
        };
        let png = encode_png(&img).expect("png");
        let dib = rgba_to_dib(&img).expect("dib");
        let img_obj: IDataObject = DragDataObject {
            payloads: vec![(png_cf, png), (CF_DIB.0, dib)],
        }
        .into();
        let hbmp = attach_preview(&img_obj, &img, None);
        if !hbmp.is_invalid() {
            // SAFETY: the bitmap `attach_preview` returned, deleted once.
            let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
        }
        assert!(has_format(&img_obj, png_cf));
        assert!(has_format(&img_obj, CF_DIB.0));
        // SAFETY: interfaces and out parameters live across the calls.
        unsafe {
            target
                .DragEnter(
                    &img_obj,
                    MODIFIERKEYS_FLAGS(0),
                    windows::Win32::Foundation::POINTL { x: 0, y: 0 },
                    &mut eff,
                )
                .unwrap();
        }

        // Verify real `DoDragDrop` runs on the STA thread and completes when woken by a mouse message.
        // In an invisible desktop with no physical button down, `DoDragDrop` can wait in its
        // message loop until a mouse event arrives before polling `QueryContinueDrag`.
        #[implement(IDropSource)]
        struct DropNow;
        impl IDropSource_Impl for DropNow_Impl {
            fn QueryContinueDrag(&self, _: BOOL, _: MODIFIERKEYS_FLAGS) -> HRESULT {
                DRAGDROP_S_DROP
            }
            fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
                DRAGDROP_S_USEDEFAULTCURSORS
            }
        }
        unsafe extern "system" {
            fn GetCurrentThreadId() -> u32;
            fn PostThreadMessageW(id_thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        const WM_LBUTTONUP: u32 = 0x0202;
        // SAFETY: no preconditions.
        let tid = unsafe { GetCurrentThreadId() };
        let waker = std::thread::spawn(move || {
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(30));
                // SAFETY: interfaces and out parameters live across the calls.
                unsafe {
                    PostThreadMessageW(tid, WM_LBUTTONUP, 0, 0);
                }
            }
        });
        let drop_src: IDropSource = DropNow.into();
        let mut out_eff = DROPEFFECT(0);
        // SAFETY: both interfaces and `out_eff` live across the modal call.
        let hr = unsafe { DoDragDrop(&text_obj, &drop_src, DROPEFFECT_COPY, &mut out_eff) };
        let _ = waker.join();
        assert!(matches!(hr, DRAGDROP_S_DROP | DRAGDROP_S_CANCEL));

        let rows = captured.lock().unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].0, "files must expose CF_HDROP");
        assert!(matches!(
            &rows[1].1,
            Some(DragData::Text(t)) if t.as_str() == "Hello Win32 Drag"
        ));
        assert!(matches!(
            &rows[2].1,
            Some(DragData::Image(d)) if d.width == 2 && d.height == 2 && &*d.rgba == &*img.rgba
        ));

        // SAFETY: balances `OleInitialize`.
        unsafe { OleUninitialize() };
    }
}
