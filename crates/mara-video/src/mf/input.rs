//! Media Foundation input resolution. File paths remain UTF-16 filenames.
//! Network resolution can be canceled when the user replaces or closes it.

use std::os::windows::ffi::OsStrExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Foundation::{E_ABORT, E_FAIL, E_INVALIDARG, E_NOTIMPL};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{HRESULT, Interface, PCWSTR, Ref, implement};

use super::api::{Api, required};
use super::{Command, Wake, Work, memory};
use crate::MediaInput;

pub(super) struct Source(Option<IMFMediaSource>);

impl Source {
    pub(super) fn get(&self) -> windows::core::Result<&IMFMediaSource> {
        required(self.0.as_ref())
    }

    /// The reader has accepted responsibility for IMFMediaSource::Shutdown.
    pub(super) fn release_to_reader(mut self) {
        self.0 = None;
    }
}

// SAFETY: the source is moved from a Media Foundation callback to the reader
// worker in the same MTA. Both use an in-process source resolver.
unsafe impl Send for Source {}

impl Drop for Source {
    fn drop(&mut self) {
        if let Some(source) = &self.0 {
            // SAFETY: no reader took ownership. Shut down the live media source in its MTA.
            let _ = unsafe { source.Shutdown() };
        }
    }
}

#[derive(Default)]
struct Reply {
    canceled: bool,
    source: Option<windows::core::Result<Source>>,
}

struct MtaResolver(IMFSourceResolver);

// SAFETY: this resolver is created and used exclusively in the MTA. Windows
// calls Invoke on an MF MTA work queue, in the same COM apartment as the creator.
unsafe impl Send for MtaResolver {}
// SAFETY: COM's MTA objects support concurrent use from threads in the MTA.
unsafe impl Sync for MtaResolver {}

#[implement(IMFAsyncCallback)]
struct Resolved {
    resolver: MtaResolver,
    reply: Arc<Mutex<Reply>>,
    wake: Arc<Wake>,
}

impl IMFAsyncCallback_Impl for Resolved_Impl {
    fn GetParameters(&self, _flags: *mut u32, _queue: *mut u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<()> {
        let resolved = catch_unwind(AssertUnwindSafe(|| {
            let mut object = None;
            let mut kind = MF_OBJECT_TYPE::default();
            // SAFETY: MF's MTA lends the result of this resolver's Begin call.
            // EndCreateObjectFromURL transfers the source to the application.
            unsafe {
                self.resolver
                    .0
                    .EndCreateObjectFromURL(result.ok()?, &mut kind, &mut object)?
            };
            Ok(Source(Some(required(object)?.cast()?)))
        }))
        .unwrap_or_else(|_| Err(E_FAIL.into()));
        let mut reply = self.reply.lock().unwrap_or_else(PoisonError::into_inner);
        if reply.canceled {
            // Media source shutdown can invoke callbacks. Do not hold the mailbox lock.
            drop(reply);
            drop(resolved);
        } else {
            reply.source = Some(resolved);
            self.wake.signal();
        }
        Ok(())
    }
}

pub(super) fn resolve(api: &Api, input: &MediaInput, work: &Work) -> windows::core::Result<Source> {
    let mut resolver = None;
    // SAFETY: initialized MF and a live out pointer.
    unsafe { (api.resolver)(&mut resolver).ok()? };
    let resolver = required(resolver)?;
    let flags = (MF_RESOLUTION_MEDIASOURCE
        | MF_RESOLUTION_CONTENT_DOES_NOT_HAVE_TO_MATCH_EXTENSION_OR_MIME_TYPE)
        .0 as u32;
    if let MediaInput::Url(url) = input {
        return resolve_url(&resolver, &wide(url.encode_utf16())?, flags, work);
    }
    let (stream, hint) = match input {
        MediaInput::Path(path) => {
            // Some file systems, such as RAM disks, cannot name a file's canonical path.
            let absolute = path.canonicalize().or_else(|error| match path.exists() {
                true => std::path::absolute(path),
                false => Err(error),
            });
            let absolute = absolute.map_err(|error| {
                HRESULT::from_components(1, 7, error.raw_os_error().unwrap_or(3) as u32 & 0xffff)
            })?;
            let name = wide(absolute.as_os_str().encode_wide())?;
            let mut stream = None;
            // SAFETY: the complete verbatim path is NUL-terminated. MFCreateFile
            // takes a filename, so URL escapes and Unicode replacement are unnecessary.
            unsafe {
                (api.file)(
                    MF_ACCESSMODE_READ,
                    MF_OPENMODE_FAIL_IF_NOT_EXIST,
                    MF_FILEFLAGS_NONE,
                    PCWSTR(name.as_ptr()),
                    &mut stream,
                )
                .ok()?
            };
            let hint = path
                .extension()
                .map(|ext| wide("video.".encode_utf16().chain(ext.encode_wide())))
                .transpose()?;
            (required(stream)?, hint)
        }
        MediaInput::Bytes(bytes) if !bytes.is_empty() => {
            (api.byte_stream(&memory::stream(bytes.clone()))?, None)
        }
        MediaInput::Bytes(_) => return Err(E_INVALIDARG.into()),
        MediaInput::Url(_) => unreachable!(),
    };
    let hint = hint
        .as_ref()
        .map_or(PCWSTR::null(), |ext| PCWSTR(ext.as_ptr()));
    let mut kind = MF_OBJECT_TYPE::default();
    let mut object = None;
    // SAFETY: the name only supplies the optional extension. The stream and out pointers are live.
    unsafe {
        resolver.CreateObjectFromByteStream(&stream, hint, flags, None, &mut kind, &mut object)?
    };
    Ok(Source(Some(required(object)?.cast()?)))
}

fn resolve_url(
    resolver: &IMFSourceResolver,
    url: &[u16],
    flags: u32,
    work: &Work,
) -> windows::core::Result<Source> {
    let reply = Arc::new(Mutex::new(Reply::default()));
    let callback: IMFAsyncCallback = Resolved {
        resolver: MtaResolver(resolver.clone()),
        reply: reply.clone(),
        wake: work.wake.clone(),
    }
    .into();
    let mut cookie = None;
    // SAFETY: URL was NUL-terminated by wide(), callback is in the MTA and MF owns a
    // reference to it until resolution completes. The cookie out pointer is live.
    unsafe {
        resolver.BeginCreateObjectFromURL(
            PCWSTR(url.as_ptr()),
            flags,
            None,
            Some(&mut cookie),
            &callback,
            None,
        )?
    };
    loop {
        let canceled = work
            .queue()
            .commands
            .iter()
            .any(|cmd| matches!(cmd, Command::Close | Command::Open(_) | Command::Stop(_)));
        let mut response = reply.lock().unwrap_or_else(PoisonError::into_inner);
        if canceled {
            response.canceled = true;
            let finished = response.source.take();
            drop(response);
            if finished.is_none()
                && let Some(cookie) = cookie
            {
                // SAFETY: cookie belongs to this Begin call, and a late callback owns its resolver.
                let _ = unsafe { resolver.CancelObjectCreation(&cookie) };
            }
            return Err(E_ABORT.into());
        }
        if let Some(source) = response.source.take() {
            return source;
        }
        drop(response);
        work.wake.wait(None, None);
    }
}

fn wide(units: impl IntoIterator<Item = u16>) -> windows::core::Result<Vec<u16>> {
    let mut value: Vec<_> = units.into_iter().collect();
    if value.contains(&0) {
        return Err(E_INVALIDARG.into());
    }
    value.push(0);
    Ok(value)
}
