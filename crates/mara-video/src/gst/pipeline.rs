//! Building `playbin` with our sinks for one input.

use std::ffi::{CStr, CString, c_char, c_int, c_uint};
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::ptr;
use std::sync::Arc;

use super::ffi::*;
use super::frames::Stream;
use super::license::Allowed;
use super::lost::LostErrors;
use crate::types::{MediaInput, PlaybackError};

/// Names another sink for the sound, or describes a whole bin in the syntax of
/// `gst-launch-1.0`. Tests use it to stay silent and to make sinks fail.
const AUDIO_SINK_VARIABLE: &str = "MARA_VIDEO_AUDIO_SINK";

pub(super) struct Pipeline {
    pub(super) api: &'static GstApi,
    pub(super) playbin: Object<GstElement>,
    pub(super) bus: Object<GstBus>,
    pub(super) lost: Arc<LostErrors>,
    /// The sink for the sound, or why there is only a silent one.
    pub(super) audio_sink: Result<Object<GstElement>, String>,
    /// Holds `MediaInput::Bytes` while the pipeline reads it by its number.
    _file: Option<File>,
    uri: CString,
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // Joins the streaming threads, after which no callback runs.
        self.set_state(GST_STATE_NULL);
        self.lost.clear();
    }
}

fn element(api: &'static GstApi, factory: &CStr) -> Option<Object<GstElement>> {
    // SAFETY: the name is NUL-terminated, and a new element is floating.
    unsafe {
        let element = (api.gst_element_factory_make)(factory.as_ptr(), ptr::null());
        Object::own(api, element, true)
    }
}

fn required(api: &'static GstApi, factory: &CStr) -> Result<Object<GstElement>, PlaybackError> {
    element(api, factory).ok_or_else(|| PlaybackError::Unavailable {
        library: factory.to_string_lossy().into_owned(),
        detail: "this GStreamer element is not installed".to_owned(),
    })
}

fn audio_sink(api: &'static GstApi) -> Result<Object<GstElement>, String> {
    let Ok(text) = std::env::var(AUDIO_SINK_VARIABLE) else {
        return element(api, c"autoaudiosink").ok_or_else(|| "no audio sink is installed".into());
    };
    if text == "fakesink" {
        return silent_sink(api).map_err(|err| err.to_string());
    }
    let text = CString::new(text).map_err(|err| err.to_string())?;
    let mut err = ptr::null_mut();
    // SAFETY: the text is NUL-terminated, a new bin is floating, and the error
    // is ours to free.
    unsafe {
        let bin = (api.gst_parse_bin_from_description)(text.as_ptr(), G_TRUE, &mut err);
        let bin = Object::own(api, bin, true);
        if !err.is_null() {
            return Err(take_gerror(api, err));
        }
        bin.ok_or_else(|| "the audio sink is empty".into())
    }
}

/// Plays sound to nobody at the right speed, so that the clock stays correct.
fn silent_sink(api: &'static GstApi) -> Result<Object<GstElement>, PlaybackError> {
    let sink = required(api, c"fakesink")?;
    // SAFETY: a documented boolean property.
    unsafe {
        (api.g_object_set)(
            sink.ptr().cast(),
            c"sync".as_ptr(),
            G_TRUE,
            ptr::null::<c_char>(),
        );
    }
    Ok(sink)
}

fn video_sink(
    api: &'static GstApi,
    stream: &Arc<Stream>,
) -> Result<Object<GstElement>, PlaybackError> {
    let sink = required(api, c"appsink")?;
    // SAFETY: documented properties of these types. The sink takes its own
    // reference to the caps.
    unsafe {
        let caps = c"video/x-raw,format={NV12,I420,BGRA,BGRx}";
        let caps = (api.gst_caps_from_string)(caps.as_ptr());
        (api.g_object_set)(
            sink.ptr().cast(),
            c"caps".as_ptr(),
            caps,
            c"sync".as_ptr(),
            G_TRUE,
            c"max-buffers".as_ptr(),
            1 as c_uint,
            c"drop".as_ptr(),
            G_TRUE,
            c"enable-last-sample".as_ptr(),
            G_FALSE,
            ptr::null::<c_char>(),
        );
        if !caps.is_null() {
            (api.gst_mini_object_unref)(caps.cast());
        }
    }
    stream.attach(&sink);
    Ok(sink)
}

impl Pipeline {
    pub(super) fn build(
        api: &'static GstApi,
        input: &MediaInput,
        stream: &Arc<Stream>,
        allowed: Option<&Arc<Allowed>>,
    ) -> Result<Self, PlaybackError> {
        let (uri, file) = input_uri(input)?;
        let playbin = required(api, c"playbin")?;
        if let Some(allowed) = allowed {
            allowed.guard(&playbin)?;
        }
        let video = video_sink(api, stream)?;
        let sound = audio_sink(api);
        let silence = match sound {
            Ok(_) => None,
            Err(_) => Some(silent_sink(api)?),
        };
        let audio = sound.as_ref().ok().or(silence.as_ref());
        let audio = audio.map_or(ptr::null_mut(), Object::ptr);
        let object = playbin.ptr().cast();
        // SAFETY: documented properties of these types. `playbin` takes its own
        // references to the elements.
        let bus = unsafe {
            let mut flags: c_uint = 0;
            (api.g_object_get)(
                object,
                c"flags".as_ptr(),
                &mut flags as *mut c_uint,
                ptr::null::<c_char>(),
            );
            (api.g_object_set)(
                object,
                c"uri".as_ptr(),
                uri.as_ptr(),
                c"flags".as_ptr(),
                flags & !GST_PLAY_FLAG_SOFT_COLORBALANCE,
                c"video-sink".as_ptr(),
                video.ptr(),
                c"audio-sink".as_ptr(),
                audio,
                ptr::null::<c_char>(),
            );
            // Keeps the pitch at other speeds.
            if let Some(tempo) = element(api, c"scaletempo") {
                (api.g_object_set)(
                    object,
                    c"audio-filter".as_ptr(),
                    tempo.ptr(),
                    ptr::null::<c_char>(),
                );
            }
            let bus = || Object::own(api, (api.gst_element_get_bus)(playbin.ptr()), false);
            bus().zip(bus())
        };
        let (bus, second) = bus.ok_or_else(|| PlaybackError::OpenFailed {
            detail: "the pipeline has no bus".to_owned(),
        })?;
        let lost = LostErrors::watch(api, &playbin, second);
        // SAFETY: the handler only compares the pointer of the pipeline.
        unsafe {
            (api.gst_bus_set_sync_handler)(
                bus.ptr(),
                Some(super::worker::keep_relevant),
                playbin.ptr().cast(),
                None,
            );
        }
        Ok(Self {
            api,
            playbin,
            bus,
            lost,
            audio_sink: sound,
            _file: file,
            uri,
        })
    }

    pub(super) fn set_state(&self, state: GstState) -> GstStateChangeReturn {
        // SAFETY: we hold the pipeline.
        unsafe { (self.api.gst_element_set_state)(self.playbin.ptr(), state) }
    }

    /// The state now, and whether a change to it is still going on.
    pub(super) fn state(&self) -> (GstStateChangeReturn, GstState) {
        let (mut state, mut pending) = (0, 0);
        // SAFETY: we hold the pipeline. Without a timeout this does not wait.
        let result = unsafe {
            (self.api.gst_element_get_state)(self.playbin.ptr(), &mut state, &mut pending, 0)
        };
        (result, state)
    }

    pub(super) fn duration(&self) -> Option<std::time::Duration> {
        let mut duration = -1;
        // SAFETY: we hold the pipeline, and `duration` outlives the call.
        let ok = unsafe {
            (self.api.gst_element_query_duration)(
                self.playbin.ptr(),
                GST_FORMAT_TIME,
                &mut duration,
            )
        };
        let nanos = u64::try_from(duration).ok().filter(|nanos| *nanos > 0)?;
        (ok != G_FALSE).then(|| std::time::Duration::from_nanos(nanos))
    }

    /// Streams with a decoder.
    pub(super) fn stream_counts(&self) -> (c_int, c_int) {
        let (mut sound, mut pictures): (c_int, c_int) = (0, 0);
        // SAFETY: documented integer properties.
        unsafe {
            (self.api.g_object_get)(
                self.playbin.ptr().cast(),
                c"n-audio".as_ptr(),
                &mut sound as *mut c_int,
                c"n-video".as_ptr(),
                &mut pictures as *mut c_int,
                ptr::null::<c_char>(),
            );
        }
        (sound, pictures)
    }

    pub(super) fn set_volume(&self, volume: f32, muted: bool) {
        // SAFETY: documented properties, a double and a boolean.
        unsafe {
            (self.api.g_object_set)(
                self.playbin.ptr().cast(),
                c"volume".as_ptr(),
                f64::from(volume),
                c"mute".as_ptr(),
                c_int::from(muted),
                ptr::null::<c_char>(),
            );
        }
    }

    /// Drops messages nobody has read yet.
    pub(super) fn forget_messages(&self) {
        self.lost.clear();
        // SAFETY: we hold the bus.
        unsafe {
            (self.api.gst_bus_set_flushing)(self.bus.ptr(), G_TRUE);
            (self.api.gst_bus_set_flushing)(self.bus.ptr(), G_FALSE);
        }
    }

    /// Whether `object` is the sink for the sound or a part of it.
    pub(super) fn is_audio_sink(&self, object: *mut GstObject) -> bool {
        let Ok(sink) = &self.audio_sink else {
            return false;
        };
        let sink = sink.ptr().cast::<GstObject>();
        if object.is_null() || object == sink {
            return object == sink;
        }
        // SAFETY: the message that names `object` holds it, and each parent is
        // returned with a reference of its own.
        unsafe {
            let mut parent = (self.api.gst_object_get_parent)(object);
            while let Some(held) = Object::own(self.api, parent, false) {
                if held.ptr() == sink {
                    return true;
                }
                parent = (self.api.gst_object_get_parent)(held.ptr());
            }
        }
        false
    }

    /// Stops the pipeline and replaces the sink for the sound by a silent one.
    pub(super) fn silence(&mut self, reason: &str) -> Result<(), PlaybackError> {
        self.set_state(GST_STATE_NULL);
        self.forget_messages();
        let sink = silent_sink(self.api)?;
        // SAFETY: documented properties, changed while the pipeline is stopped. It
        // forgot its input if the old sink failed before the input was opened.
        unsafe {
            (self.api.g_object_set)(
                self.playbin.ptr().cast(),
                c"uri".as_ptr(),
                self.uri.as_ptr(),
                c"audio-sink".as_ptr(),
                sink.ptr(),
                ptr::null::<c_char>(),
            );
        }
        self.audio_sink = Err(reason.to_owned());
        Ok(())
    }
}

fn open_failed(what: &str, err: impl std::fmt::Display) -> PlaybackError {
    PlaybackError::OpenFailed {
        detail: format!("{what}: {err}"),
    }
}

fn input_uri(input: &MediaInput) -> Result<(CString, Option<File>), PlaybackError> {
    let (uri, file) = match input {
        MediaInput::Path(path) => {
            let path = std::path::absolute(path).map_err(|e| open_failed("invalid path", e))?;
            let mut uri = String::from("file://");
            for &byte in path.as_os_str().as_bytes() {
                if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
                    uri.push(char::from(byte));
                } else {
                    uri.push_str(&format!("%{byte:02X}"));
                }
            }
            (uri, None)
        }
        MediaInput::Url(url) => (url.clone(), None),
        MediaInput::Bytes(bytes) => {
            // SAFETY: the new descriptor is owned by nobody else.
            let mut file = unsafe {
                let fd = libc::memfd_create(c"mara-video".as_ptr(), libc::MFD_CLOEXEC);
                if fd < 0 {
                    let err = std::io::Error::last_os_error();
                    return Err(open_failed("cannot hold the media in memory", err));
                }
                File::from_raw_fd(fd)
            };
            file.write_all(bytes)
                .map_err(|err| open_failed("cannot hold the media in memory", err))?;
            (
                format!("file:///proc/self/fd/{}", file.as_raw_fd()),
                Some(file),
            )
        }
    };
    let uri = CString::new(uri).map_err(|err| open_failed("invalid address", err))?;
    Ok((uri, file))
}
