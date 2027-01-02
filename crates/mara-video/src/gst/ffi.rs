//! Hand-written dynamic bindings to GStreamer 1.x, GLib, and GObject loaded
//! strictly at run time through `dlopen`. No headers or generated code are
//! copied or linked at build time.

use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uint, c_ulong, c_void};
use std::ptr;
use std::sync::OnceLock;

use crate::types::PlaybackError;

// Opaque C types.
pub(super) enum GstElement {}
pub(super) enum GstBus {}
pub(super) enum GstPad {}
pub(super) enum GstObject {}
pub(super) enum GstCaps {}
pub(super) enum GstSample {}
pub(super) enum GstSegment {}
pub(super) enum GstQuery {}
pub(super) enum GstRegistry {}
pub(super) enum GstPlugin {}
pub(super) enum GstStructure {}
pub(super) enum GstTagList {}
pub(super) enum GstMemory {}
pub(super) enum GValue {}

/// The head of everything reference counted that is not a `GstObject`.
#[repr(C)]
pub(super) struct GstMiniObject {
    gtype: GType,
    refcount: c_int,
    lockstate: c_int,
    flags: c_uint,
    copy: *const c_void,
    dispose: *const c_void,
    free: *const c_void,
    priv_uint: c_uint,
    priv_pointer: *mut c_void,
}

#[repr(C)]
pub(super) struct GstMessage {
    mini_object: GstMiniObject,
    pub(super) kind: GstMessageType,
    timestamp: u64,
    pub(super) src: *mut GstObject,
    pub(super) seqnum: u32,
}

#[repr(C)]
pub(super) struct GstEvent {
    mini_object: GstMiniObject,
    pub(super) kind: c_uint,
}

#[repr(C)]
pub(super) struct GstBuffer {
    mini_object: GstMiniObject,
    pool: *mut c_void,
    pub(super) pts: GstClockTime,
}

pub(super) type GType = usize;
pub(super) type GBoolean = c_int;
pub(super) type GstClockTime = u64;
pub(super) type GstState = c_int;
pub(super) type GstStateChangeReturn = c_int;
pub(super) type GstMessageType = u32;
pub(super) type GstFormat = c_int;
pub(super) type GstSeekFlags = c_int;
pub(super) type GstSeekType = c_int;
pub(super) type GstFlowReturn = c_int;
pub(super) type GstMapFlags = c_int;
pub(super) type GstVideoFormat = c_int;

pub(super) const G_FALSE: GBoolean = 0;
pub(super) const G_TRUE: GBoolean = 1;

pub(super) const GST_CLOCK_TIME_NONE: GstClockTime = u64::MAX;

pub(super) const GST_STATE_NULL: GstState = 1;
pub(super) const GST_STATE_READY: GstState = 2;
pub(super) const GST_STATE_PAUSED: GstState = 3;
pub(super) const GST_STATE_PLAYING: GstState = 4;

pub(super) const GST_STATE_CHANGE_FAILURE: GstStateChangeReturn = 0;
pub(super) const GST_STATE_CHANGE_NO_PREROLL: GstStateChangeReturn = 3;

pub(super) const GST_STATE_CHANGE_ASYNC: GstStateChangeReturn = 2;

pub(super) const GST_EVENT_FLUSH_STOP: c_uint = 0x1407;
pub(super) const GST_EVENT_STREAM_START: c_uint = 0x280e;
pub(super) const GST_EVENT_SEGMENT: c_uint = 0x460e;
pub(super) const GST_EVENT_TAG: c_uint = 0x501e;
pub(super) const GST_QUERY_ALLOCATION: c_uint = 0x8c06;

pub(super) const GST_PAD_PROBE_TYPE_EVENT_DOWNSTREAM: c_uint = 1 << 6;
pub(super) const GST_PAD_PROBE_TYPE_EVENT_FLUSH: c_uint = 1 << 8;
pub(super) const GST_PAD_PROBE_TYPE_QUERY_DOWNSTREAM: c_uint = 1 << 9;
pub(super) const GST_PAD_PROBE_TYPE_PUSH: c_uint = 1 << 12;
pub(super) const GST_PAD_PROBE_OK: c_int = 1;
pub(super) const GST_PAD_PROBE_HANDLED: c_int = 4;

pub(super) const GST_BUS_DROP: c_int = 0;
pub(super) const GST_BUS_PASS: c_int = 1;

pub(super) const GST_MESSAGE_EOS: GstMessageType = 1 << 0;
pub(super) const GST_MESSAGE_ERROR: GstMessageType = 1 << 1;
pub(super) const GST_MESSAGE_WARNING: GstMessageType = 1 << 2;
pub(super) const GST_MESSAGE_BUFFERING: GstMessageType = 1 << 5;
pub(super) const GST_MESSAGE_STATE_CHANGED: GstMessageType = 1 << 6;
pub(super) const GST_MESSAGE_CLOCK_LOST: GstMessageType = 1 << 10;
pub(super) const GST_MESSAGE_APPLICATION: GstMessageType = 1 << 14;
pub(super) const GST_MESSAGE_ELEMENT: GstMessageType = 1 << 15;
pub(super) const GST_MESSAGE_DURATION_CHANGED: GstMessageType = 1 << 18;
pub(super) const GST_MESSAGE_LATENCY: GstMessageType = 1 << 19;
pub(super) const GST_MESSAGE_ASYNC_DONE: GstMessageType = 1 << 21;
pub(super) const GST_MESSAGE_STREAM_START: GstMessageType = 1 << 28;

pub(super) const GST_FORMAT_TIME: GstFormat = 3;
pub(super) const GST_SEEK_FLAG_FLUSH: GstSeekFlags = 1 << 0;
pub(super) const GST_SEEK_FLAG_ACCURATE: GstSeekFlags = 1 << 1;
pub(super) const GST_SEEK_TYPE_NONE: GstSeekType = 0;
pub(super) const GST_SEEK_TYPE_SET: GstSeekType = 1;

pub(super) const GST_FLOW_OK: GstFlowReturn = 0;
pub(super) const GST_MAP_READ: GstMapFlags = 1 << 0;

// GstVideoFormat enum values (documented GStreamer 1.x ABI).
pub(super) const GST_VIDEO_FORMAT_I420: GstVideoFormat = 2;
pub(super) const GST_VIDEO_FORMAT_BGRX: GstVideoFormat = 8;
pub(super) const GST_VIDEO_FORMAT_BGRA: GstVideoFormat = 12;
pub(super) const GST_VIDEO_FORMAT_NV12: GstVideoFormat = 23;

// GstVideoColorRange / Matrix values.
pub(super) const GST_VIDEO_COLOR_RANGE_0_255: c_int = 1;
pub(super) const GST_VIDEO_COLOR_MATRIX_BT601: c_int = 4;

// GstPlayFlags bits on playbin.
pub(super) const GST_PLAY_FLAG_SOFT_COLORBALANCE: c_uint = 1 << 10;

// GstAutoplugSelectResult.
pub(super) const GST_AUTOPLUG_SELECT_TRY: c_int = 0;
pub(super) const GST_AUTOPLUG_SELECT_SKIP: c_int = 2;

#[repr(C)]
pub(super) struct GError {
    pub(super) domain: u32,
    pub(super) code: c_int,
    pub(super) message: *mut c_char,
}

/// The head of a `GValueArray`.
#[repr(C)]
pub(super) struct GValueArray {
    pub(super) len: c_uint,
}

#[repr(C)]
pub(super) struct GList {
    pub(super) data: *mut c_void,
    pub(super) next: *mut GList,
    pub(super) prev: *mut GList,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct GstVideoColorimetry {
    pub(super) range: c_int,
    pub(super) matrix: c_int,
    pub(super) transfer: c_int,
    pub(super) primaries: c_int,
}

/// Only the first field is read, through a pointer GStreamer owns.
#[repr(C)]
pub(super) struct GstVideoFormatInfo {
    pub(super) format: GstVideoFormat,
}

/// Sized generously so GStreamer's `gst_video_info_from_caps` never overflows
/// across 1.x releases (actual struct is ~200 bytes on 64-bit).
#[repr(C, align(16))]
pub(super) struct GstVideoInfo {
    pub(super) finfo: *const GstVideoFormatInfo,
    pub(super) interlace_mode: c_int,
    pub(super) flags: c_int,
    pub(super) width: c_int,
    pub(super) height: c_int,
    pub(super) size: usize,
    pub(super) views: c_int,
    pub(super) chroma_site: c_int,
    pub(super) colorimetry: GstVideoColorimetry,
    pub(super) par_n: c_int,
    pub(super) par_d: c_int,
    pub(super) fps_n: c_int,
    pub(super) fps_d: c_int,
    pub(super) offset: [usize; 4],
    pub(super) stride: [c_int; 4],
    pub(super) abi_pad: [u8; 256],
}

impl Default for GstVideoInfo {
    fn default() -> Self {
        Self {
            finfo: ptr::null(),
            interlace_mode: 0,
            flags: 0,
            width: 0,
            height: 0,
            size: 0,
            views: 0,
            chroma_site: 0,
            colorimetry: GstVideoColorimetry {
                range: 0,
                matrix: 0,
                transfer: 0,
                primaries: 0,
            },
            par_n: 1,
            par_d: 1,
            fps_n: 0,
            fps_d: 1,
            offset: [0; 4],
            stride: [0; 4],
            abi_pad: [0; 256],
        }
    }
}

#[repr(C)]
pub(super) struct GstMapInfo {
    pub(super) memory: *mut GstMemory,
    pub(super) flags: GstMapFlags,
    pub(super) data: *mut u8,
    pub(super) size: usize,
    pub(super) maxsize: usize,
    pub(super) user_data: [*mut c_void; 4],
    pub(super) gst_reserved: [*mut c_void; 4],
}

impl Default for GstMapInfo {
    fn default() -> Self {
        Self {
            memory: ptr::null_mut(),
            flags: 0,
            data: ptr::null_mut(),
            size: 0,
            maxsize: 0,
            user_data: [ptr::null_mut(); 4],
            gst_reserved: [ptr::null_mut(); 4],
        }
    }
}

#[repr(C)]
pub(super) struct GstMeta {
    pub(super) flags: c_int,
    pub(super) info: *const c_void,
}

#[repr(C)]
pub(super) struct GstVideoMeta {
    pub(super) meta: GstMeta,
    pub(super) buffer: *mut GstBuffer,
    pub(super) flags: c_int,
    pub(super) format: GstVideoFormat,
    pub(super) id: c_int,
    pub(super) width: c_uint,
    pub(super) height: c_uint,
    pub(super) n_planes: c_uint,
    pub(super) offset: [usize; 4],
    pub(super) stride: [c_int; 4],
}

#[repr(C)]
pub(super) struct GstVideoCropMeta {
    pub(super) meta: GstMeta,
    pub(super) x: c_uint,
    pub(super) y: c_uint,
    pub(super) width: c_uint,
    pub(super) height: c_uint,
}

#[repr(C)]
pub(super) struct GstPadProbeInfo {
    pub(super) kind: c_uint,
    pub(super) id: c_ulong,
    pub(super) data: *mut c_void,
}

type SinkCallback = unsafe extern "C" fn(*mut GstElement, *mut c_void) -> GstFlowReturn;

#[repr(C)]
pub(super) struct GstAppSinkCallbacks {
    pub(super) eos: *const c_void,
    pub(super) new_preroll: Option<SinkCallback>,
    pub(super) new_sample: Option<SinkCallback>,
    /// Members of later versions, unused.
    pub(super) reserved: [*const c_void; 4],
}

pub(super) type GDestroyNotify = unsafe extern "C" fn(*mut c_void);
pub(super) type GClosureNotify = unsafe extern "C" fn(*mut c_void, *mut c_void);
pub(super) type GCallback = unsafe extern "C" fn();
pub(super) type GstPadProbeCallback =
    unsafe extern "C" fn(*mut GstPad, *mut GstPadProbeInfo, *mut c_void) -> c_int;
pub(super) type GstBusSyncHandler =
    unsafe extern "C" fn(*mut GstBus, *mut GstMessage, *mut c_void) -> c_int;

macro_rules! load_sym {
    ($lib:expr, $name:expr, $ty:ty) => {{
        let sym_name = concat!($name, "\0");
        // SAFETY: `sym_name` is NUL-terminated and `$lib` is a valid dlopen handle.
        let ptr = unsafe { libc::dlsym($lib, sym_name.as_ptr().cast()) };
        if ptr.is_null() {
            return Err(PlaybackError::Unavailable {
                library: $name.to_owned(),
                detail: "required symbol not found in loaded library".to_owned(),
            });
        }
        // SAFETY: the table declares the documented signature of each function.
        unsafe { std::mem::transmute::<*mut c_void, $ty>(ptr) }
    }};
}

fn dlopen_lib(name: &str) -> Result<*mut c_void, PlaybackError> {
    let cname = CString::new(name).map_err(|_| PlaybackError::Unavailable {
        library: name.to_owned(),
        detail: "invalid library name".to_owned(),
    })?;
    // SAFETY: `cname` is NUL-terminated; RTLD_LAZY | RTLD_LOCAL keeps symbols isolated.
    let handle = unsafe { libc::dlopen(cname.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    if handle.is_null() {
        // SAFETY: dlerror returns a thread-local NUL-terminated string or null.
        let err = unsafe { libc::dlerror() };
        let detail = if err.is_null() {
            "library could not be loaded".to_owned()
        } else {
            // SAFETY: err is valid until the next dl* call on this thread.
            unsafe { CStr::from_ptr(err) }
                .to_string_lossy()
                .into_owned()
        };
        return Err(PlaybackError::Unavailable {
            library: name.to_owned(),
            detail,
        });
    }
    Ok(handle)
}

struct Libs {
    glib: *mut c_void,
    gobject: *mut c_void,
    gst: *mut c_void,
    app: *mut c_void,
    video: *mut c_void,
    pbutils: *mut c_void,
}

/// Declares the function table and how to fill it from the libraries.
macro_rules! api {
    ($($lib:ident { $($name:ident: $ty:ty;)* })*) => {
        pub(super) struct GstApi {
            $($(pub(super) $name: $ty,)*)*
        }

        impl GstApi {
            fn resolve(libs: &Libs) -> Result<Self, PlaybackError> {
                Ok(Self {
                    $($($name: load_sym!(libs.$lib, stringify!($name), $ty),)*)*
                })
            }
        }
    };
}

api! {
    glib {
        g_free: unsafe extern "C" fn(ptr: *mut c_void);
        g_error_free: unsafe extern "C" fn(err: *mut GError);
    }
    gobject {
        g_object_set: unsafe extern "C" fn(object: *mut c_void, name: *const c_char, ...);
        g_object_get: unsafe extern "C" fn(object: *mut c_void, name: *const c_char, ...);
        g_signal_connect_data: unsafe extern "C" fn(instance: *mut c_void, signal: *const c_char, handler: GCallback, data: *mut c_void, destroy: Option<GClosureNotify>, flags: c_int) -> c_ulong;
        g_value_array_copy: unsafe extern "C" fn(array: *const GValueArray) -> *mut GValueArray;
        g_value_array_get_nth:
            unsafe extern "C" fn(array: *mut GValueArray, index: c_uint) -> *mut GValue;
        g_value_array_remove:
            unsafe extern "C" fn(array: *mut GValueArray, index: c_uint) -> *mut GValueArray;
        g_value_get_object: unsafe extern "C" fn(value: *const GValue) -> *mut c_void;
        g_type_name: unsafe extern "C" fn(gtype: GType) -> *const c_char;
    }
    gst {
        gst_init_check: unsafe extern "C" fn(argc: *mut c_int, argv: *mut *mut *mut c_char, err: *mut *mut GError) -> GBoolean;
        gst_object_ref_sink: unsafe extern "C" fn(object: *mut c_void) -> *mut c_void;
        gst_object_unref: unsafe extern "C" fn(object: *mut c_void);
        gst_object_get_name: unsafe extern "C" fn(object: *mut GstObject) -> *mut c_char;
        gst_object_get_parent: unsafe extern "C" fn(object: *mut GstObject) -> *mut GstObject;
        gst_element_factory_make: unsafe extern "C" fn(factory: *const c_char, name: *const c_char) -> *mut GstElement;
        gst_element_get_factory: unsafe extern "C" fn(element: *mut GstElement) -> *mut GstObject;
        gst_element_set_state: unsafe extern "C" fn(element: *mut GstElement, state: GstState) -> GstStateChangeReturn;
        gst_element_get_state: unsafe extern "C" fn(element: *mut GstElement, state: *mut GstState, pending: *mut GstState, timeout: GstClockTime) -> GstStateChangeReturn;
        gst_element_set_bus: unsafe extern "C" fn(element: *mut GstElement, bus: *mut GstBus);
        gst_element_is_locked_state: unsafe extern "C" fn(element: *mut GstElement) -> GBoolean;
        gst_element_get_bus: unsafe extern "C" fn(element: *mut GstElement) -> *mut GstBus;
        gst_element_get_static_pad: unsafe extern "C" fn(element: *mut GstElement, name: *const c_char) -> *mut GstPad;
        gst_element_send_event: unsafe extern "C" fn(element: *mut GstElement, event: *mut GstEvent) -> GBoolean;
        gst_element_query_position: unsafe extern "C" fn(element: *mut GstElement, format: GstFormat, position: *mut i64) -> GBoolean;
        gst_element_query_duration: unsafe extern "C" fn(element: *mut GstElement, format: GstFormat, duration: *mut i64) -> GBoolean;
        gst_bin_recalculate_latency: unsafe extern "C" fn(bin: *mut GstElement) -> GBoolean;
        gst_parse_bin_from_description: unsafe extern "C" fn(text: *const c_char, ghost_pads: GBoolean, err: *mut *mut GError) -> *mut GstElement;
        gst_event_new_seek: unsafe extern "C" fn(rate: c_double, format: GstFormat, flags: GstSeekFlags, start_type: GstSeekType, start: i64, stop_type: GstSeekType, stop: i64) -> *mut GstEvent;
        gst_event_get_seqnum: unsafe extern "C" fn(event: *mut GstEvent) -> u32;
        gst_event_parse_tag: unsafe extern "C" fn(event: *mut GstEvent, tags: *mut *mut GstTagList);
        gst_query_add_allocation_meta: unsafe extern "C" fn(query: *mut GstQuery, api: GType, params: *const GstStructure);
        gst_pad_add_probe: unsafe extern "C" fn(pad: *mut GstPad, mask: c_uint, callback: GstPadProbeCallback, data: *mut c_void, destroy: Option<GDestroyNotify>) -> c_ulong;
        gst_bus_new: unsafe extern "C" fn() -> *mut GstBus;
        gst_bus_timed_pop: unsafe extern "C" fn(bus: *mut GstBus, timeout: GstClockTime) -> *mut GstMessage;
        gst_bus_post: unsafe extern "C" fn(bus: *mut GstBus, message: *mut GstMessage) -> GBoolean;
        gst_bus_set_flushing: unsafe extern "C" fn(bus: *mut GstBus, flushing: GBoolean);
        gst_bus_set_sync_handler: unsafe extern "C" fn(bus: *mut GstBus, handler: Option<GstBusSyncHandler>, data: *mut c_void, destroy: Option<GDestroyNotify>);
        gst_message_new_application: unsafe extern "C" fn(src: *mut GstObject, structure: *mut GstStructure) -> *mut GstMessage;
        gst_message_parse_error: unsafe extern "C" fn(message: *mut GstMessage, err: *mut *mut GError, debug: *mut *mut c_char);
        gst_message_parse_warning: unsafe extern "C" fn(message: *mut GstMessage, err: *mut *mut GError, debug: *mut *mut c_char);
        gst_message_parse_buffering: unsafe extern "C" fn(message: *mut GstMessage, percent: *mut c_int);
        gst_message_parse_state_changed: unsafe extern "C" fn(message: *mut GstMessage, old: *mut GstState, new: *mut GstState, pending: *mut GstState);
        gst_structure_new_empty: unsafe extern "C" fn(name: *const c_char) -> *mut GstStructure;
        gst_tag_list_get_string: unsafe extern "C" fn(tags: *const GstTagList, tag: *const c_char, value: *mut *mut c_char) -> GBoolean;
        gst_mini_object_ref: unsafe extern "C" fn(object: *mut GstMiniObject) -> *mut GstMiniObject;
        gst_mini_object_unref: unsafe extern "C" fn(object: *mut GstMiniObject);
        gst_caps_from_string: unsafe extern "C" fn(text: *const c_char) -> *mut GstCaps;
        gst_sample_get_buffer: unsafe extern "C" fn(sample: *mut GstSample) -> *mut GstBuffer;
        gst_sample_get_caps: unsafe extern "C" fn(sample: *mut GstSample) -> *mut GstCaps;
        gst_sample_get_segment: unsafe extern "C" fn(sample: *mut GstSample) -> *mut GstSegment;
        gst_segment_to_stream_time: unsafe extern "C" fn(segment: *const GstSegment, format: GstFormat, position: u64) -> u64;
        gst_buffer_map: unsafe extern "C" fn(buffer: *mut GstBuffer, info: *mut GstMapInfo, flags: GstMapFlags) -> GBoolean;
        gst_buffer_unmap: unsafe extern "C" fn(buffer: *mut GstBuffer, info: *mut GstMapInfo);
        gst_buffer_get_meta: unsafe extern "C" fn(buffer: *mut GstBuffer, api: GType) -> *mut GstMeta;
        gst_registry_get: unsafe extern "C" fn() -> *mut GstRegistry;
        gst_registry_get_plugin_list: unsafe extern "C" fn(registry: *mut GstRegistry) -> *mut GList;
        gst_plugin_list_free: unsafe extern "C" fn(list: *mut GList);
        gst_plugin_get_name: unsafe extern "C" fn(plugin: *mut GstPlugin) -> *const c_char;
        gst_plugin_get_license: unsafe extern "C" fn(plugin: *mut GstPlugin) -> *const c_char;
        gst_plugin_get_filename: unsafe extern "C" fn(plugin: *mut GstPlugin) -> *const c_char;
        gst_plugin_feature_get_plugin_name: unsafe extern "C" fn(feature: *mut GstObject) -> *const c_char;
    }
    app {
        gst_app_sink_set_callbacks: unsafe extern "C" fn(sink: *mut GstElement, callbacks: *mut GstAppSinkCallbacks, data: *mut c_void, destroy: Option<GDestroyNotify>);
        gst_app_sink_pull_sample: unsafe extern "C" fn(sink: *mut GstElement) -> *mut GstSample;
        gst_app_sink_pull_preroll: unsafe extern "C" fn(sink: *mut GstElement) -> *mut GstSample;
    }
    video {
        gst_video_info_init: unsafe extern "C" fn(info: *mut GstVideoInfo);
        gst_video_info_from_caps: unsafe extern "C" fn(info: *mut GstVideoInfo, caps: *const GstCaps) -> GBoolean;
        gst_video_meta_api_get_type: unsafe extern "C" fn() -> GType;
        gst_video_crop_meta_api_get_type: unsafe extern "C" fn() -> GType;
    }
    pbutils {
        gst_is_missing_plugin_message: unsafe extern "C" fn(message: *mut GstMessage) -> GBoolean;
        gst_missing_plugin_message_get_description: unsafe extern "C" fn(message: *mut GstMessage) -> *mut c_char;
    }
}

// SAFETY: All pointers in GstApi are immutable function pointers resolved once
// from shared libraries that stay mapped for the lifetime of the process.
unsafe impl Send for GstApi {}
// SAFETY: Same rationale as Send.
unsafe impl Sync for GstApi {}

static GST_API: OnceLock<Result<GstApi, PlaybackError>> = OnceLock::new();

impl GstApi {
    /// Returns the loaded GStreamer API, loading libraries and running
    /// `gst_init_check` once on first call.
    pub(super) fn load() -> Result<&'static Self, PlaybackError> {
        GST_API
            .get_or_init(Self::load_inner)
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Returns the loaded GStreamer API if already initialized, without
    /// triggering `dlopen`.
    pub(super) fn loaded() -> Option<&'static Self> {
        GST_API.get()?.as_ref().ok()
    }

    fn load_inner() -> Result<Self, PlaybackError> {
        let libs = Libs {
            glib: dlopen_lib("libglib-2.0.so.0")?,
            gobject: dlopen_lib("libgobject-2.0.so.0")?,
            gst: dlopen_lib("libgstreamer-1.0.so.0")?,
            app: dlopen_lib("libgstapp-1.0.so.0")?,
            video: dlopen_lib("libgstvideo-1.0.so.0")?,
            pbutils: dlopen_lib("libgstpbutils-1.0.so.0")?,
        };
        let api = Self::resolve(&libs)?;

        let mut gerr: *mut GError = ptr::null_mut();
        // SAFETY: passing null argc/argv is documented for gst_init_check.
        let ok = unsafe { (api.gst_init_check)(ptr::null_mut(), ptr::null_mut(), &mut gerr) };
        if ok == G_FALSE {
            let detail = take_gerror(&api, gerr);
            return Err(PlaybackError::Unavailable {
                library: "libgstreamer-1.0.so.0".to_owned(),
                detail,
            });
        }
        Ok(api)
    }
}

pub(super) fn take_gerror(api: &GstApi, err: *mut GError) -> String {
    if err.is_null() {
        return "unknown GStreamer error".to_owned();
    }
    // SAFETY: `err` is a non-null GError owned by caller; message is NUL-terminated or null.
    let msg = unsafe {
        let m = (*err).message;
        if m.is_null() {
            "unknown GStreamer error".to_owned()
        } else {
            CStr::from_ptr(m).to_string_lossy().into_owned()
        }
    };
    // SAFETY: frees the GError allocated by GStreamer/GLib.
    unsafe { (api.g_error_free)(err) };
    msg
}

/// Copies a string GStreamer keeps, or `None` for null.
///
/// # Safety
/// `text` is null or NUL-terminated and stays valid during the call.
pub(super) unsafe fn borrowed_str(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: promised by the caller.
    let text = unsafe { CStr::from_ptr(text) };
    Some(text.to_string_lossy().into_owned())
}

/// Copies and frees a string GStreamer allocated for the caller.
///
/// # Safety
/// `text` is null or a NUL-terminated string the caller has to `g_free`.
pub(super) unsafe fn owned_str(api: &GstApi, text: *mut c_char) -> Option<String> {
    // SAFETY: promised by the caller. `g_free` accepts null.
    unsafe {
        let copy = borrowed_str(text);
        (api.g_free)(text.cast());
        copy
    }
}

/// One strong reference to a message.
pub(super) struct Message(pub(super) &'static GstApi, pub(super) *mut GstMessage);

impl Drop for Message {
    fn drop(&mut self) {
        // SAFETY: gives back the reference its maker took over.
        unsafe { (self.0.gst_mini_object_unref)(self.1.cast()) };
    }
}

/// One strong reference to a `GstObject`: an element, pad or bus.
pub(super) struct Object<T> {
    api: &'static GstApi,
    ptr: *mut T,
}

impl<T> Object<T> {
    /// Takes over the reference a constructor or getter returned. New elements
    /// have a floating one, which the first container would otherwise claim.
    ///
    /// # Safety
    /// `ptr` is null or a `GstObject` whose full or floating reference the
    /// caller gives up.
    pub(super) unsafe fn own(api: &'static GstApi, ptr: *mut T, floating: bool) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        if floating {
            // SAFETY: turns the floating reference into ours.
            unsafe { (api.gst_object_ref_sink)(ptr.cast()) };
        }
        Some(Self { api, ptr })
    }

    pub(super) fn ptr(&self) -> *mut T {
        self.ptr
    }
}

impl<T> Drop for Object<T> {
    fn drop(&mut self) {
        // SAFETY: gives back the reference taken by `own`.
        unsafe { (self.api.gst_object_unref)(self.ptr.cast()) };
    }
}
