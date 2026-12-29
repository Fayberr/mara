//! Lends the font bytes to DirectWrite without a copy.
//!
//! The in-memory loader copies data unless it gets an object that keeps it alive. This is that
//! object: a reference counted COM `IUnknown` holding the blob. A copy would double the memory
//! of large fonts.

use parley::fontique::Blob;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory5, IDWriteFontFile, IDWriteInMemoryFontFileLoader,
};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

#[repr(C)]
struct Owner {
    /// Must stay the first field: a COM pointer points at the vtable pointer.
    vtable: &'static IUnknown_Vtbl,
    references: AtomicU32,
    _data: Blob<u8>,
}

const S_OK: HRESULT = HRESULT(0);
const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);
const E_POINTER: HRESULT = HRESULT(0x8000_4003_u32 as i32);

static VTABLE: IUnknown_Vtbl = IUnknown_Vtbl {
    QueryInterface: query_interface,
    AddRef: add_ref,
    Release: release,
};

unsafe extern "system" fn query_interface(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: both pointers were checked, and COM passes valid ones.
    unsafe {
        if *iid == IUnknown::IID {
            add_ref(this);
            *out = this;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: COM calls this only on a live object made by `owner`.
    let owner = unsafe { &*this.cast::<Owner>() };
    owner.references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as in `add_ref`.
    let owner = unsafe { &*this.cast::<Owner>() };
    let left = owner.references.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: that was the last reference, so nothing can reach the box again.
        drop(unsafe { Box::from_raw(this.cast::<Owner>()) });
    }
    left
}

fn owner(data: Blob<u8>) -> IUnknown {
    let owner = Box::new(Owner {
        vtable: &VTABLE,
        references: AtomicU32::new(1),
        _data: data,
    });
    // SAFETY: the pointer is a COM object with one reference, which the IUnknown takes over.
    unsafe { IUnknown::from_raw(Box::into_raw(owner).cast()) }
}

pub(super) fn font_file(
    factory: &IDWriteFactory5,
    loader: &IDWriteInMemoryFontFileLoader,
    data: &Blob<u8>,
) -> Option<IDWriteFontFile> {
    let bytes: &[u8] = data.as_ref();
    let length = u32::try_from(bytes.len()).ok()?;
    let keeper = owner(data.clone());
    // SAFETY: `keeper` holds the blob, and DirectWrite holds `keeper` for as long as it reads
    // the bytes.
    unsafe {
        loader
            .CreateInMemoryFontFileReference(factory, bytes.as_ptr().cast(), length, &keeper)
            .ok()
    }
}
