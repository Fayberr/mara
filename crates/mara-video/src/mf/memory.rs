//! Read-only IStream over the application's encoded bytes. MF can seek and
//! clone it without duplicating a potentially large compressed input.

use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Foundation::{
    E_INVALIDARG, E_NOTIMPL, E_POINTER, S_FALSE, S_OK, STG_E_ACCESSDENIED,
};
use windows::Win32::System::Com::*;
use windows::core::{HRESULT, Ref, implement};

#[implement(IStream)]
struct Memory {
    data: Arc<[u8]>,
    position: Mutex<u64>,
}

pub(super) fn stream(data: Arc<[u8]>) -> IStream {
    Memory {
        data,
        position: Mutex::default(),
    }
    .into()
}

impl ISequentialStream_Impl for Memory_Impl {
    fn Read(&self, out: *mut c_void, count: u32, read: *mut u32) -> HRESULT {
        if count > 0 && out.is_null() {
            return E_POINTER;
        }
        let mut position = self.position.lock().unwrap_or_else(PoisonError::into_inner);
        let start = (*position).min(self.data.len() as u64) as usize;
        let len = (self.data.len() - start).min(count as usize);
        // SAFETY: IStream callers supply an output buffer of count bytes and,
        // optionally, a writable length. Source bytes belong to our Arc.
        unsafe {
            if len > 0 {
                ptr::copy_nonoverlapping(self.data.as_ptr().add(start), out.cast::<u8>(), len);
            }
            if !read.is_null() {
                read.write(len as u32);
            }
        }
        *position += len as u64;
        if len == count as usize { S_OK } else { S_FALSE }
    }

    fn Write(&self, _source: *const c_void, _count: u32, _written: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Memory_Impl {
    fn Seek(&self, offset: i64, origin: STREAM_SEEK, new: *mut u64) -> windows::core::Result<()> {
        let mut position = self.position.lock().unwrap_or_else(PoisonError::into_inner);
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *position,
            STREAM_SEEK_END => self.data.len() as u64,
            _ => return Err(E_INVALIDARG.into()),
        };
        *position = base.checked_add_signed(offset).ok_or(E_INVALIDARG)?;
        if !new.is_null() {
            // SAFETY: IStream callers either omit this pointer or lend a writable u64.
            unsafe { new.write(*position) };
        }
        Ok(())
    }

    fn SetSize(&self, _size: u64) -> windows::core::Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(
        &self,
        _dest: Ref<IStream>,
        _count: u64,
        _read: *mut u64,
        _written: *mut u64,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _flags: &STGC) -> windows::core::Result<()> {
        Ok(())
    }

    fn Revert(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _offset: u64, _count: u64, _kind: &LOCKTYPE) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(&self, _offset: u64, _count: u64, _kind: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Stat(&self, stat: *mut STATSTG, _flags: &STATFLAG) -> windows::core::Result<()> {
        if stat.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: IStream callers lend this writable output structure. This
        // anonymous stream has no name or other owned fields.
        unsafe {
            stat.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.data.len() as u64,
                grfMode: STGM_READ,
                ..Default::default()
            });
        }
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IStream> {
        let position = *self.position.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(Memory {
            data: self.data.clone(),
            position: Mutex::new(position),
        }
        .into())
    }
}
