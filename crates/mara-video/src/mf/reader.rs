//! Input resolution, stream negotiation and the asynchronous read mailbox.

use std::mem::ManuallyDrop;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{E_ABORT, E_FAIL, REGDB_E_CLASSNOTREG};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0, PropVariantClear,
};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};
use windows::core::{GUID, HRESULT, Interface, Ref, implement};

use super::api::{Api, required};
use super::gpu::Gpu;
use super::{Wake, Work, input};
use crate::{MediaInput, PlaybackError};

const PASSTHROUGH_MODE: GUID = GUID::from_u128(0x043ff126_fe2c_4708_a09b_da2ab435ced9);

pub(super) const ANY: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;

pub(super) fn time(ticks: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ticks).unwrap_or_default().saturating_mul(100))
}

/// The sample comes from an in-process MF callback in the MTA. Only this
/// worker (in the same MTA) accesses the reference after the callback lends it.
pub(super) struct Sample(pub(super) IMFSample);

// SAFETY: MF's work queue and our decoder worker share the MTA. Moving this
// reference there does not cross an apartment boundary. Sample data is read
// only after the callback transfers our reference.
unsafe impl Send for Sample {}

pub(super) struct Read {
    pub(super) status: HRESULT,
    pub(super) index: u32,
    pub(super) flags: u32,
    pub(super) pts: Duration,
    pub(super) sample: Option<Sample>,
}

#[derive(Default)]
pub(super) struct Mail {
    closed: bool,
    pub(super) reads: Vec<Read>,
    pub(super) flushed: bool,
    pub(super) buffering: Option<bool>,
}

#[implement(IMFSourceReaderCallback)]
struct Callback {
    wake: Arc<Wake>,
    mail: Arc<Mutex<Mail>>,
}

impl Callback {
    fn post(&self, write: impl FnOnce(&mut Mail)) -> windows::core::Result<()> {
        catch_unwind(AssertUnwindSafe(|| {
            let mut mail = self.mail.lock().unwrap_or_else(PoisonError::into_inner);
            if !mail.closed {
                write(&mut mail);
                self.wake.signal();
            }
        }))
        .map_err(|_| E_FAIL.into())
    }
}

impl IMFSourceReaderCallback_Impl for Callback_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        index: u32,
        flags: u32,
        pts: i64,
        sample: Ref<IMFSample>,
    ) -> windows::core::Result<()> {
        self.post(|mail| {
            mail.reads.push(Read {
                status,
                index,
                flags,
                pts: time(pts),
                sample: sample.as_ref().cloned().map(Sample),
            });
        })
    }

    fn OnFlush(&self, _index: u32) -> windows::core::Result<()> {
        self.post(|mail| {
            mail.reads.clear();
            mail.flushed = true;
        })
    }

    fn OnEvent(&self, _index: u32, event: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
        let event = event.ok()?;
        // SAFETY: MF lends the event for this call and GetType returns a scalar.
        let kind = unsafe { event.GetType() }? as i32;
        if kind == MEBufferingStarted.0 || kind == MEBufferingStopped.0 {
            self.post(|mail| mail.buffering = Some(kind == MEBufferingStarted.0))?;
        }
        Ok(())
    }
}

pub(super) struct Reader {
    reader: IMFSourceReader,
    mail: Arc<Mutex<Mail>>,
    pub(super) gpu: Option<Gpu>,
}

impl Reader {
    pub(super) fn open(
        api: &Api,
        input: &MediaInput,
        work: &Work,
        hardware: bool,
    ) -> Result<Self, PlaybackError> {
        Self::create(api, input, work, hardware).map_err(|error| open_error(input, error))
    }

    fn create(
        api: &Api,
        input: &MediaInput,
        work: &Work,
        hardware: bool,
    ) -> windows::core::Result<Self> {
        let mut attributes = None;
        // SAFETY: the out pointer is live, and the worker holds its startup reference.
        unsafe { (api.attributes)(&mut attributes, 5).ok()? };
        let attributes = required(attributes)?;
        let mail = Arc::new(Mutex::new(Mail::default()));
        let callback: IMFSourceReaderCallback = Callback {
            wake: work.wake.clone(),
            mail: mail.clone(),
        }
        .into();
        let source = input::resolve(api, input, work)?;
        let media = source.get()?;
        let gpu = if hardware && has_video(media).unwrap_or(false) {
            Gpu::new(api, work.retire.clone()).ok()
        } else {
            None
        };
        let mut reader = None;
        // SAFETY: MF takes a reference to the callback and to the media source.
        // The worker stays in the MTA until all its references are released.
        unsafe {
            attributes.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback)?;
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            if let Some(gpu) = &gpu {
                attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &gpu.manager)?;
                attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                attributes.SetUINT32(&PASSTHROUGH_MODE, 1)?;
            }
            (api.reader)(media.as_raw(), attributes.as_raw(), &mut reader).ok()?;
        }
        let reader = required(reader)?;
        source.release_to_reader();
        // SAFETY: async streams have not begun reading. Disable all streams before negotiating.
        unsafe { reader.SetStreamSelection(ANY, false)? };
        Ok(Self { reader, mail, gpu })
    }

    pub(super) fn take_mail(&self) -> Mail {
        std::mem::take(&mut *self.mail.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// First native media type of each stream, in source order.
    pub(super) fn native(&self, index: u32) -> windows::core::Result<IMFMediaType> {
        // SAFETY: this is a live reader in its MTA. Invalid index is reported by MF.
        unsafe { self.reader.GetNativeMediaType(index, 0) }
    }

    pub(super) fn select(
        &self,
        api: &Api,
        index: u32,
        major: &GUID,
        subtype: &GUID,
    ) -> windows::core::Result<IMFMediaType> {
        let ty = api.new_type()?;
        // SAFETY: valid partial media type and selected stream. No read is pending for it.
        unsafe {
            ty.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
            ty.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            self.reader.SetCurrentMediaType(index, None, &ty)?;
            self.reader.SetStreamSelection(index, true)?;
            self.reader.GetCurrentMediaType(index)
        }
    }

    pub(super) fn deselect(&self, index: u32) {
        // SAFETY: this stream is being configured and has no pending reads.
        let _ = unsafe { self.reader.SetStreamSelection(index, false) };
    }

    pub(super) fn current(&self, index: u32) -> windows::core::Result<IMFMediaType> {
        // SAFETY: live reader in its MTA and the worker owns stream configuration.
        unsafe { self.reader.GetCurrentMediaType(index) }
    }

    pub(super) fn duration(&self) -> Option<Duration> {
        // SAFETY: the initialized variant returned by MF is cleared before use ends.
        unsafe {
            let mut value = self
                .reader
                .GetPresentationAttribute(SOURCE, &MF_PD_DURATION)
                .ok()?;
            let duration = &*value.Anonymous.Anonymous;
            let ticks = match duration.vt {
                VT_UI8 => i64::try_from(duration.Anonymous.uhVal).ok(),
                VT_I8 => Some(duration.Anonymous.hVal),
                _ => None,
            };
            let _ = PropVariantClear(&mut value);
            ticks.filter(|ticks| *ticks >= 0).map(time)
        }
    }

    pub(super) fn read(&self, index: u32) -> windows::core::Result<()> {
        // SAFETY: async mode requires null output pointers. One request per stream at a time.
        unsafe { self.reader.ReadSample(index, 0, None, None, None, None) }
    }

    pub(super) fn flush(&self) -> windows::core::Result<()> {
        // SAFETY: async completion is delivered through the still-live callback.
        unsafe { self.reader.Flush(ANY) }
    }

    pub(super) fn seek(&self, target: Duration) -> windows::core::Result<()> {
        let value = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_I8,
                    Anonymous: PROPVARIANT_0_0_0 {
                        hVal: i64::try_from(target.as_nanos() / 100).unwrap_or(i64::MAX),
                    },
                    ..Default::default()
                }),
            },
        };
        // SAFETY: the active variant is VT_I8, which owns no resources. After
        // OnFlush, no read is pending. The zero GUID selects 100-ns units.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &value) }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut mail = self.mail.lock().unwrap_or_else(PoisonError::into_inner);
        mail.closed = true;
        mail.reads.clear();
        drop(mail);
        // Clear pending requests before releasing the reader. A late callback
        // still owns its mailbox and event, but cannot leave a sample there.
        let _ = self.flush();
    }
}

fn has_video(source: &IMFMediaSource) -> windows::core::Result<bool> {
    // SAFETY: all descriptors come from the live source. MF fills a live bool
    // and an owned descriptor reference for each valid stream index.
    unsafe {
        let presentation = source.CreatePresentationDescriptor()?;
        for index in 0..presentation.GetStreamDescriptorCount()? {
            let mut selected = windows::core::BOOL(0);
            let mut descriptor = None;
            presentation.GetStreamDescriptorByIndex(index, &mut selected, &mut descriptor)?;
            let ty = required(descriptor)?
                .GetMediaTypeHandler()?
                .GetMajorType()?;
            if ty == MFMediaType_Video {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn open_error(input: &MediaInput, error: windows::core::Error) -> PlaybackError {
    match error.code() {
        E_ABORT => PlaybackError::Closed,
        REGDB_E_CLASSNOTREG => PlaybackError::Unavailable {
            library: "Media Foundation".to_owned(),
            detail:
                "The media source is not registered. On Windows N, enable the Media Feature Pack."
                    .to_owned(),
        },
        MF_E_UNSUPPORTED_BYTESTREAM_TYPE | MF_E_UNSUPPORTED_SCHEME => {
            let format = match input {
                MediaInput::Path(path) => path
                    .extension()
                    .map(|ext| ext.to_string_lossy().into_owned()),
                MediaInput::Url(url) => url.split_once(':').map(|(scheme, _)| scheme.to_owned()),
                MediaInput::Bytes(_) => None,
            };
            let format = format.as_deref().unwrap_or("encoded byte stream");
            PlaybackError::UnsupportedFormat {
                detail: format!("Media Foundation could not recognize {format}: {error}"),
            }
        }
        _ => PlaybackError::OpenFailed {
            detail: format!("Media Foundation: {error}"),
        },
    }
}

pub(super) fn decode_error(error: impl std::fmt::Display) -> PlaybackError {
    PlaybackError::DecodeFailed {
        detail: format!("Media Foundation: {error}"),
    }
}

#[allow(non_upper_case_globals)] // Match the Windows SDK names.
pub(super) fn codec(ty: &IMFMediaType) -> String {
    // SAFETY: GetGUID reads a scalar attribute on a live type.
    let Ok(tag) = (unsafe { ty.GetGUID(&MF_MT_SUBTYPE) }) else {
        return "unknown codec".to_owned();
    };
    let name = match tag {
        MFVideoFormat_H264 => "H.264",
        MFVideoFormat_HEVC | MFVideoFormat_HEVC_ES => "HEVC (H.265)",
        MFVideoFormat_VP80 => "VP8",
        MFVideoFormat_VP90 => "VP9",
        MFVideoFormat_AV1 => "AV1",
        MFVideoFormat_MP4V => "MPEG-4 Part 2",
        MFAudioFormat_AAC => "AAC",
        MFAudioFormat_MP3 => "MP3",
        MFAudioFormat_Opus => "Opus",
        MFAudioFormat_Vorbis => "Vorbis",
        MFAudioFormat_FLAC => "FLAC",
        MFAudioFormat_Dolby_AC3 => "Dolby Digital (AC-3)",
        MFAudioFormat_Dolby_DDPlus => "Dolby Digital Plus (E-AC-3)",
        MFAudioFormat_DTS | MFAudioFormat_DTS_RAW => "DTS",
        _ => {
            let tag_bytes = tag.data1.to_le_bytes();
            return match std::str::from_utf8(&tag_bytes) {
                Ok(text) if tag_bytes.iter().all(u8::is_ascii_graphic) => text.to_owned(),
                _ => format!("subtype {tag:?}"),
            };
        }
    };
    name.to_owned()
}
