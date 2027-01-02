//! Select audio and video independently. The native subtype names failed decoders.

use std::time::{Duration, Instant};

use windows::Win32::Media::MediaFoundation::*;

use super::Opening;
use super::api::Api;
use super::audio::Audio;
use super::frames::Layout;
use super::reader::{Read, Reader, codec, decode_error};
use crate::PlaybackError;

pub(super) struct Video {
    pub(super) index: u32,
    codec: String,
    pub(super) layout: Layout,
    pub(super) decoded: Option<Read>,
    /// The last picture before the target of a seek, for a seek past the last one.
    pub(super) skipped: Option<Read>,
    pub(super) reading: Option<Instant>,
    pub(super) end: bool,
    pub(super) until: Duration,
}

impl Video {
    pub(super) fn error(&self, detail: impl std::fmt::Display) -> PlaybackError {
        decode_error(format_args!("{} video: {detail}", self.codec))
    }
}

pub(super) struct Tracks {
    pub(super) video: Option<Video>,
    pub(super) audio: Option<Audio>,
    pub(super) audio_warning: Option<String>,
    pub(super) missing: Vec<String>,
}

impl Tracks {
    #[allow(non_upper_case_globals)] // Match the Windows SDK media type names.
    pub(super) fn select(
        api: &Api,
        reader: &Reader,
        opening: &Opening,
    ) -> Result<Self, PlaybackError> {
        let mut video = None;
        let mut audio = None;
        let mut audio_warning = None;
        let mut missing = Vec::new();
        for index in 0.. {
            let native = match reader.native(index) {
                Ok(native) => native,
                Err(error) if error.code() == MF_E_INVALIDSTREAMNUMBER => break,
                Err(error) => return Err(decode_error(error)),
            };
            // SAFETY: the live type owns this scalar attribute.
            let major = unsafe { native.GetGUID(&MF_MT_MAJOR_TYPE) }.map_err(decode_error)?;
            let selected = match major {
                MFMediaType_Video if video.is_none() => reader
                    .select(api, index, &major, &MFVideoFormat_NV12)
                    .and_then(|ty| Layout::from_type(&ty))
                    .map(|layout| {
                        video = Some(Video {
                            index,
                            codec: codec(&native),
                            layout,
                            decoded: None,
                            skipped: None,
                            reading: None,
                            end: false,
                            until: Duration::ZERO,
                        })
                    }),
                MFMediaType_Audio if audio.is_none() => reader
                    .select(api, index, &major, &MFAudioFormat_Float)
                    .and_then(|ty| Audio::format(&ty))
                    .map(|format| {
                        let (track, warning) =
                            Audio::new(index, format, opening.speed, opening.volume, opening.muted);
                        audio = Some(track);
                        audio_warning = warning;
                    }),
                MFMediaType_Subtitle | MFMediaType_SAMI | MFMediaType_Script
                | MFMediaType_Binary => {
                    missing.push(format!("auxiliary track {}", codec(&native)));
                    continue;
                }
                _ => continue,
            };
            if let Err(error) = selected {
                reader.deselect(index);
                missing.push(format!("{} ({error})", codec(&native)));
            }
        }
        if audio.is_none() && video.is_none() {
            return Err(PlaybackError::UnsupportedFormat {
                detail: if missing.is_empty() {
                    "no audio or video track found".to_owned()
                } else {
                    missing.join(", ")
                },
            });
        }
        Ok(Self {
            video,
            audio,
            audio_warning,
            missing,
        })
    }
}
