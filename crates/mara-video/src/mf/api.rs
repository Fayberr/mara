//! Load Media Foundation only when a worker first needs it. Calling the
//! generated free functions would add PE imports even on Windows N.

use std::mem;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, IStream};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{HRESULT, PCSTR, PCWSTR, w};

use crate::PlaybackError;

/// A system library that stays loaded. A thread of Media Foundation may still
/// be on its way out of it when the last player has closed.
#[derive(Clone, Copy)]
pub(super) struct Library(HMODULE);

impl Library {
    pub(super) fn system(name: PCWSTR) -> windows::core::Result<Self> {
        // SAFETY: callers supply a static NUL-terminated name. Search only System32.
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.map(Self)
    }

    pub(super) fn procedure(
        &self,
        name: PCSTR,
    ) -> windows::core::Result<unsafe extern "system" fn() -> isize> {
        // SAFETY: the module is live and callers supply a static C export name.
        unsafe { GetProcAddress(self.0, name) }.ok_or_else(windows::core::Error::from_thread)
    }

    fn load(name: PCWSTR, label: &str) -> Result<Self, PlaybackError> {
        Self::system(name).map_err(|error| unavailable(label, &error.to_string()))
    }
}

fn unavailable(library: &str, detail: &str) -> PlaybackError {
    PlaybackError::Unavailable {
        library: library.to_owned(),
        detail: format!(
            "Windows Media Foundation could not start ({detail}). On Windows N, enable the Media Feature Pack."
        ),
    }
}

// The spelled-out Win32 signatures match the workspace Windows bindings. Each
// out interface is nullable and owns the returned reference on success.
macro_rules! exports {
    ($library:ident, $display:literal, $( $export:ident as $field:ident : ($($param:ty),*) ),+ $(,)?) => {
        $(let $field = {
            let export = $library.procedure(PCSTR(concat!(stringify!($export), "\0").as_ptr()))
                .map_err(|_| unavailable($display, stringify!($export)))?;
            // SAFETY: the export has the system ABI and the signature below.
            unsafe { mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($param),*) -> HRESULT>(export) }
        };)+
    };
}

/// Startup is balanced after the decoder, media types and callback references
/// used by this worker have been released.
pub(super) struct Api {
    pub(super) dxgi_manager:
        unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    pub(super) attributes: unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT,
    pub(super) media_type: unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT,
    pub(super) file: unsafe extern "system" fn(
        MF_FILE_ACCESSMODE,
        MF_FILE_OPENMODE,
        MF_FILE_FLAGS,
        PCWSTR,
        *mut Option<IMFByteStream>,
    ) -> HRESULT,
    pub(super) stream:
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut Option<IMFByteStream>) -> HRESULT,
    pub(super) resolver: unsafe extern "system" fn(*mut Option<IMFSourceResolver>) -> HRESULT,
    pub(super) reader: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *mut std::ffi::c_void,
        *mut Option<IMFSourceReader>,
    ) -> HRESULT,
}

impl Api {
    pub(super) fn load() -> Result<Self, PlaybackError> {
        let platform = Library::load(w!("mfplat.dll"), "mfplat.dll")?;
        let readwrite = Library::load(w!("mfreadwrite.dll"), "mfreadwrite.dll")?;
        exports!(platform, "mfplat.dll",
            MFCreateDXGIDeviceManager as dxgi_manager: (*mut u32, *mut Option<IMFDXGIDeviceManager>),
            MFStartup as startup: (u32, u32),
            MFShutdown as shutdown: (),
            MFCreateAttributes as attributes: (*mut Option<IMFAttributes>, u32),
            MFCreateMediaType as media_type: (*mut Option<IMFMediaType>),
            MFCreateFile as file: (MF_FILE_ACCESSMODE, MF_FILE_OPENMODE, MF_FILE_FLAGS, PCWSTR, *mut Option<IMFByteStream>),
            MFCreateMFByteStreamOnStream as stream: (*mut std::ffi::c_void, *mut Option<IMFByteStream>),
            MFCreateSourceResolver as resolver: (*mut Option<IMFSourceResolver>),
        );
        exports!(readwrite, "mfreadwrite.dll",
            MFCreateSourceReaderFromMediaSource as reader: (*mut std::ffi::c_void, *mut std::ffi::c_void, *mut Option<IMFSourceReader>),
        );
        // SAFETY: this is Mara's worker, with COM initialized, outside any MF callback.
        unsafe { startup(MF_VERSION, MFSTARTUP_FULL).ok() }
            .map_err(|error| unavailable("Media Foundation", &error.to_string()))?;
        Ok(Self {
            shutdown,
            dxgi_manager,
            attributes,
            media_type,
            file,
            stream,
            resolver,
            reader,
        })
    }

    pub(super) fn new_type(&self) -> windows::core::Result<IMFMediaType> {
        let mut ty = None;
        // SAFETY: the API is initialized and `ty` is a live out pointer.
        unsafe { (self.media_type)(&mut ty).ok()? };
        required(ty)
    }

    pub(super) fn byte_stream(&self, stream: &IStream) -> windows::core::Result<IMFByteStream> {
        use windows::core::Interface;
        let mut output = None;
        // SAFETY: the stream is live and the API takes a reference for its wrapper.
        unsafe { (self.stream)(stream.as_raw(), &mut output).ok()? };
        required(output)
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: balances our startup on the worker.
        let _ = unsafe { (self.shutdown)() };
    }
}

pub(super) fn required<T>(value: Option<T>) -> windows::core::Result<T> {
    value.ok_or_else(|| windows::Win32::Foundation::E_UNEXPECTED.into())
}

pub(super) struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);

impl Apartment {
    pub(super) fn enter() -> Result<Self, PlaybackError> {
        // SAFETY: a newly spawned worker, with no COM calls made on it yet.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }.map_err(|error| {
            PlaybackError::OpenFailed {
                detail: format!("cannot initialize COM on the video thread: {error}"),
            }
        })?;
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: pairs with enter on this thread, after releasing its COM interfaces.
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_dll_is_a_playback_error() {
        let error = Library::load(
            w!("mara-test-missing-media-foundation.dll"),
            "Media Foundation",
        )
        .err()
        .expect("missing library");
        assert!(
            matches!(error, PlaybackError::Unavailable { detail, .. } if detail.contains("Media Feature Pack"))
        );
    }
}
