//! From the sink's streaming thread to the player: pictures, their size and
//! the time they belong to.

use std::ffi::{c_int, c_uint, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mara_scene::{
    ColorMatrix, ColorRange, VideoColor, VideoFrame, VideoPlane, VideoRotation, VideoSource,
};

use super::ffi::*;
use crate::backend::{BackendEvent, EventSender};

/// How often the running clock is compared with the player's own.
const CLOCK_INTERVAL: Duration = Duration::from_secs(1);

/// What the worker and the streaming threads share about one open input.
pub(super) struct Stream {
    api: &'static GstApi,
    source: VideoSource,
    events: EventSender,
    state: Mutex<State>,
}

struct State {
    generation: u64,
    /// The generation that begins when the running seek reaches the sink.
    next: Option<u64>,
    /// The sink was flushed for `next`, and its new segment has to follow.
    flushed: bool,
    /// Timestamp of the last picture delivered in this generation.
    delivered: Option<Duration>,
    rotation: VideoRotation,
    size: Option<(u32, u32)>,
    clock_sent: Instant,
}

impl State {
    fn begin_next(&mut self) {
        if let Some(next) = self.next.take() {
            self.generation = next;
            self.delivered = None;
        }
        self.flushed = false;
    }
}

impl Stream {
    pub(super) fn new(
        api: &'static GstApi,
        source: VideoSource,
        events: EventSender,
        generation: u64,
    ) -> Self {
        Self {
            api,
            source,
            events,
            state: Mutex::new(State {
                generation,
                next: None,
                flushed: false,
                delivered: None,
                rotation: VideoRotation::None,
                size: None,
                clock_sent: Instant::now(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn send(&self, event: BackendEvent) {
        self.events.send(event);
    }

    pub(super) fn generation(&self) -> u64 {
        self.state().generation
    }

    pub(super) fn size(&self) -> Option<(u32, u32)> {
        self.state().size
    }

    /// Starts a generation at once. Only for a pipeline that does not stream.
    pub(super) fn restart(&self, generation: u64) {
        let mut state = self.state();
        state.next = Some(generation);
        state.begin_next();
    }

    /// Announces the generation of a seek. Pictures keep the old one until the
    /// first segment after the flush, which the streaming thread delivers in
    /// order with them.
    pub(super) fn expect(&self, generation: u64) {
        let mut state = self.state();
        state.next = Some(generation);
        state.flushed = false;
    }

    /// The seek is done, also when no picture stream took part in it.
    pub(super) fn arrived(&self) {
        self.state().begin_next();
    }

    /// Sends the position of `element` as the player's new anchor.
    pub(super) fn send_clock(&self, element: *mut GstElement) {
        let Some(position) = query_position(self.api, element) else {
            return;
        };
        let generation = {
            let mut state = self.state();
            state.clock_sent = Instant::now();
            state.generation
        };
        self.send(BackendEvent::Clock {
            generation,
            position,
        });
    }

    /// Connects the sink's callbacks. `sink` is an appsink not yet in use.
    pub(super) fn attach(self: &Arc<Self>, sink: &Object<GstElement>) {
        let api = self.api;
        let data = || Arc::into_raw(self.clone()).cast_mut().cast::<c_void>();
        let mut callbacks = GstAppSinkCallbacks {
            eos: ptr::null(),
            new_preroll: Some(on_preroll),
            new_sample: Some(on_sample),
            reserved: [ptr::null(); 4],
        };
        // SAFETY: the sink copies the callbacks, and `release` gives each
        // reference back when sink or pad let go of it.
        unsafe {
            (api.gst_app_sink_set_callbacks)(sink.ptr(), &mut callbacks, data(), Some(release));
            let pad = (api.gst_element_get_static_pad)(sink.ptr(), c"sink".as_ptr());
            if let Some(pad) = Object::own(api, pad, false) {
                (api.gst_pad_add_probe)(
                    pad.ptr(),
                    GST_PAD_PROBE_TYPE_PUSH
                        | GST_PAD_PROBE_TYPE_EVENT_DOWNSTREAM
                        | GST_PAD_PROBE_TYPE_EVENT_FLUSH
                        | GST_PAD_PROBE_TYPE_QUERY_DOWNSTREAM,
                    on_probe,
                    data(),
                    Some(release),
                );
            }
        }
    }

    fn on_event(&self, event: *mut GstEvent) {
        // SAFETY: the probe lends a valid event.
        match unsafe { (*event).kind } {
            GST_EVENT_FLUSH_STOP => {
                let mut state = self.state();
                state.flushed = state.next.is_some();
            }
            GST_EVENT_SEGMENT => {
                let mut state = self.state();
                if state.flushed {
                    state.begin_next();
                }
            }
            GST_EVENT_STREAM_START => self.state().rotation = VideoRotation::None,
            GST_EVENT_TAG => {
                // SAFETY: a tag event lends its list, and the string is a copy.
                let orientation = unsafe {
                    let mut tags = ptr::null_mut();
                    (self.api.gst_event_parse_tag)(event, &mut tags);
                    let mut text = ptr::null_mut();
                    let key = c"image-orientation".as_ptr();
                    (self.api.gst_tag_list_get_string)(tags, key, &mut text);
                    owned_str(self.api, text)
                };
                if let Some(orientation) = orientation {
                    self.state().rotation = rotation(&orientation);
                }
            }
            _ => {}
        }
    }

    /// `sink` holds `sample` for the length of the call.
    fn on_picture(&self, sink: *mut GstElement, sample: *mut GstSample, preroll: bool) {
        // Read first: a seek may start while this picture is on its way.
        let (generation, delivered, rotation, clock_due) = {
            let state = self.state();
            (
                state.generation,
                state.delivered,
                state.rotation,
                !preroll && state.clock_sent.elapsed() >= CLOCK_INTERVAL,
            )
        };
        if !self.source.is_visible() && delivered.is_some() && !preroll {
            return;
        }
        // The system clock drifts against the one of the sound device.
        if clock_due {
            self.send_clock(sink);
        }
        let Some((frame, pts)) = self.frame(sample) else {
            return;
        };
        // The picture that was shown while paused comes again when playback starts.
        if delivered == Some(pts) {
            return;
        }
        let frame = frame.with_rotation(rotation);
        let size = frame.display_size();
        let new_size = {
            let mut state = self.state();
            if state.generation == generation {
                state.delivered = Some(pts);
            }
            state.size.replace(size) != Some(size)
        };
        if new_size {
            self.send(BackendEvent::VideoSize { generation, size });
        }
        self.send(BackendEvent::Frame {
            generation,
            pts,
            frame,
        });
    }

    /// Wraps the sample's buffer without copying it.
    fn frame(&self, sample: *mut GstSample) -> Option<(VideoFrame, Duration)> {
        let api = self.api;
        // SAFETY: `sample` is valid, and lends its buffer, caps and segment. The
        // metas belong to the buffer. Plane bounds are checked below.
        let (buffer, info, pts, meta, crop) = unsafe {
            let buffer = (api.gst_sample_get_buffer)(sample);
            let caps = (api.gst_sample_get_caps)(sample);
            if buffer.is_null() || caps.is_null() {
                return None;
            }
            let mut info = GstVideoInfo::default();
            (api.gst_video_info_init)(&mut info);
            if (api.gst_video_info_from_caps)(&mut info, caps) == G_FALSE || info.finfo.is_null() {
                return None;
            }
            // Streams may start at any timestamp. The player counts from zero.
            let segment = (api.gst_sample_get_segment)(sample);
            let pts = (*buffer).pts;
            let time = (api.gst_segment_to_stream_time)(segment, GST_FORMAT_TIME, pts);
            let pts = if time == GST_CLOCK_TIME_NONE {
                pts
            } else {
                time
            };
            let meta = (api.gst_buffer_get_meta)(buffer, (api.gst_video_meta_api_get_type)());
            let crop = (api.gst_buffer_get_meta)(buffer, (api.gst_video_crop_meta_api_get_type)());
            (
                buffer,
                info,
                pts,
                meta.cast::<GstVideoMeta>().as_ref(),
                crop.cast::<GstVideoCropMeta>().as_ref(),
            )
        };
        let pts = match pts {
            GST_CLOCK_TIME_NONE => Duration::ZERO,
            nanos => Duration::from_nanos(nanos),
        };
        let (offsets, strides) = meta.map_or((info.offset, info.stride), |meta| {
            (meta.offset, meta.stride)
        });
        let (mut width, mut height) = (
            u32::try_from(info.width).ok()?,
            u32::try_from(info.height).ok()?,
        );
        let (mut left, mut top) = (0, 0);
        if let Some(crop) = crop
            && crop.x.checked_add(crop.width).is_some_and(|x| x <= width)
            && crop.y.checked_add(crop.height).is_some_and(|y| y <= height)
        {
            (left, top) = (crop.x as usize, crop.y as usize);
            (width, height) = (crop.width, crop.height);
        }

        let mapped = Arc::new(MappedBuffer::read(api, buffer)?);
        let plane = |index: usize, left: usize, top: usize, row: u32, rows: u32| {
            let stride = usize::try_from(strides[index]).ok()?;
            let start = offsets[index]
                .checked_add(top.checked_mul(stride)?)?
                .checked_add(left)?;
            let len = (rows as usize)
                .checked_sub(1)?
                .checked_mul(stride)?
                .checked_add(row as usize)?;
            let slice = PlaneSlice {
                range: start..start.checked_add(len)?,
                buffer: mapped.clone(),
            };
            slice.buffer.bytes().get(slice.range.clone())?;
            Some(VideoPlane::new(slice, stride))
        };
        let (half_width, half_height) = mara_scene::chroma_size(width, height);
        let (half_left, half_top) = (left / 2, top / 2);
        // SAFETY: GStreamer's format description is static.
        let frame = match unsafe { (*info.finfo).format } {
            GST_VIDEO_FORMAT_NV12 => VideoFrame::nv12(
                width,
                height,
                plane(0, left, top, width, height)?,
                plane(1, half_left * 2, half_top, half_width * 2, half_height)?,
            ),
            GST_VIDEO_FORMAT_I420 => VideoFrame::i420(
                width,
                height,
                plane(0, left, top, width, height)?,
                plane(1, half_left, half_top, half_width, half_height)?,
                plane(2, half_left, half_top, half_width, half_height)?,
            ),
            GST_VIDEO_FORMAT_BGRA | GST_VIDEO_FORMAT_BGRX => VideoFrame::bgra(
                width,
                height,
                plane(0, left * 4, top, width.checked_mul(4)?, height)?,
            ),
            _ => return None,
        };
        let matrix = match info.colorimetry.matrix {
            GST_VIDEO_COLOR_MATRIX_BT601 => ColorMatrix::Bt601,
            _ => ColorMatrix::Bt709,
        };
        let range = match info.colorimetry.range {
            GST_VIDEO_COLOR_RANGE_0_255 => ColorRange::Full,
            _ => ColorRange::Limited,
        };
        Some((frame.ok()?.with_color(VideoColor::new(matrix, range)), pts))
    }
}

/// The turn of an `image-orientation` tag. The renderers cannot mirror, so a
/// mirrored picture is only turned.
fn rotation(orientation: &str) -> VideoRotation {
    match orientation.trim_start_matches("flip-") {
        "rotate-90" => VideoRotation::Cw90,
        "rotate-180" => VideoRotation::Cw180,
        "rotate-270" => VideoRotation::Cw270,
        _ => VideoRotation::None,
    }
}

pub(super) fn query_position(api: &GstApi, element: *mut GstElement) -> Option<Duration> {
    let mut position = -1;
    // SAFETY: the caller holds the element, and `position` outlives the call.
    let ok = unsafe { (api.gst_element_query_position)(element, GST_FORMAT_TIME, &mut position) };
    let nanos = u64::try_from(position).ok()?;
    (ok != G_FALSE).then(|| Duration::from_nanos(nanos))
}

/// A decoded buffer, mapped for reading until the last plane is dropped.
struct MappedBuffer {
    api: &'static GstApi,
    buffer: *mut GstBuffer,
    map: GstMapInfo,
}

// SAFETY: buffers are reference counted atomically, and mapping, unmapping and
// releasing them is allowed on any thread.
unsafe impl Send for MappedBuffer {}
// SAFETY: a buffer with a second reference is read-only to everybody.
unsafe impl Sync for MappedBuffer {}

impl MappedBuffer {
    fn read(api: &'static GstApi, buffer: *mut GstBuffer) -> Option<Self> {
        let mut map = GstMapInfo::default();
        // SAFETY: the reference taken here is given back below or by `drop`.
        unsafe {
            (api.gst_mini_object_ref)(buffer.cast());
            if (api.gst_buffer_map)(buffer, &mut map, GST_MAP_READ) == G_FALSE {
                (api.gst_mini_object_unref)(buffer.cast());
                return None;
            }
        }
        Some(Self { api, buffer, map })
    }

    fn bytes(&self) -> &[u8] {
        if self.map.data.is_null() {
            return &[];
        }
        // SAFETY: the mapping lasts as long as `self` and nobody writes to it.
        unsafe { std::slice::from_raw_parts(self.map.data, self.map.size) }
    }
}

impl Drop for MappedBuffer {
    fn drop(&mut self) {
        // SAFETY: undoes `read`.
        unsafe {
            (self.api.gst_buffer_unmap)(self.buffer, &mut self.map);
            (self.api.gst_mini_object_unref)(self.buffer.cast());
        }
    }
}

struct PlaneSlice {
    buffer: Arc<MappedBuffer>,
    range: std::ops::Range<usize>,
}

impl AsRef<[u8]> for PlaneSlice {
    fn as_ref(&self) -> &[u8] {
        &self.buffer.bytes()[self.range.clone()]
    }
}

unsafe extern "C" fn release(data: *mut c_void) {
    // SAFETY: one of the pointers `attach` made with `Arc::into_raw`.
    let stream = unsafe { Arc::from_raw(data.cast::<Stream>()) };
    let _ = catch_unwind(AssertUnwindSafe(|| drop(stream)));
}

unsafe extern "C" fn on_probe(
    _pad: *mut GstPad,
    info: *mut GstPadProbeInfo,
    data: *mut c_void,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the pad lends `info` and keeps `data`. The kind says which
        // object the probe was called for.
        unsafe {
            let stream = &*data.cast::<Stream>();
            let (kind, object) = ((*info).kind, (*info).data);
            if object.is_null() {
                return GST_PAD_PROBE_OK;
            }
            if kind & GST_PAD_PROBE_TYPE_QUERY_DOWNSTREAM == 0 {
                stream.on_event(object.cast());
                return GST_PAD_PROBE_OK;
            }
            // Events and queries begin alike. The sink itself would not say that it
            // understands strides, and every decoder would copy its pictures.
            if (*object.cast::<GstEvent>()).kind as c_uint != GST_QUERY_ALLOCATION {
                return GST_PAD_PROBE_OK;
            }
            let meta = (stream.api.gst_video_meta_api_get_type)();
            (stream.api.gst_query_add_allocation_meta)(object.cast(), meta, ptr::null());
            GST_PAD_PROBE_HANDLED
        }
    }))
    .unwrap_or(GST_PAD_PROBE_OK)
}

unsafe extern "C" fn on_preroll(sink: *mut GstElement, data: *mut c_void) -> GstFlowReturn {
    // SAFETY: GStreamer calls this with the sink and the data of `attach`.
    unsafe { on_sample_ready(sink, data, true) }
}

unsafe extern "C" fn on_sample(sink: *mut GstElement, data: *mut c_void) -> GstFlowReturn {
    // SAFETY: GStreamer calls this with the sink and the data of `attach`.
    unsafe { on_sample_ready(sink, data, false) }
}

/// # Safety
/// `data` is the `Stream` that was attached to `sink`.
unsafe fn on_sample_ready(
    sink: *mut GstElement,
    data: *mut c_void,
    preroll: bool,
) -> GstFlowReturn {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: promised by the caller. The sample is ours to release.
        unsafe {
            let stream = &*data.cast::<Stream>();
            let pull = if preroll {
                stream.api.gst_app_sink_pull_preroll
            } else {
                stream.api.gst_app_sink_pull_sample
            };
            let sample = pull(sink);
            if !sample.is_null() {
                let sample = OwnedSample(stream.api, sample);
                stream.on_picture(sink, sample.1, preroll);
            }
        }
    }));
    GST_FLOW_OK
}

struct OwnedSample(&'static GstApi, *mut GstSample);

impl Drop for OwnedSample {
    fn drop(&mut self) {
        // SAFETY: the sink gave this reference to us.
        unsafe { (self.0.gst_mini_object_unref)(self.1.cast()) };
    }
}
