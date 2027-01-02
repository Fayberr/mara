//! Errors that `decodebin` keeps to itself.
//!
//! While it connects an element, `decodebin` holds back the element's errors, so that it can try
//! another one. Once the element runs, it forgets them. A demuxer whose own thread fails just before
//! that has stopped for good, and nobody is told. So we listen in front of `decodebin` and report
//! such an error ourselves, if the element was kept.

use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::ffi::*;

thread_local! {
    /// The error this thread is passing on, until it arrives at the pipeline's bus.
    static ON_ITS_WAY: Cell<*mut GstMessage> = const { Cell::new(ptr::null_mut()) };
}

/// Errors of one pipeline that did not arrive at its bus.
pub(super) struct LostErrors {
    api: &'static GstApi,
    bus: Object<GstBus>,
    held: Mutex<Vec<Message>>,
}

// SAFETY: a bus may be used from every thread, and a message moved to another one.
unsafe impl Send for LostErrors {}
// SAFETY: as above, and the list is behind a lock.
unsafe impl Sync for LostErrors {}

/// What became of the elements with lost errors.
pub(super) enum Lost {
    None,
    /// `decodebin` still decides whether it keeps the element.
    Undecided,
    /// The element was kept, so this error is final.
    Error(Message),
}

/// Stands between an element and the bus its bin gave it.
struct Relay {
    lost: Arc<LostErrors>,
    bin: Object<GstBus>,
}

/// To be called for each message that arrives at the pipeline's bus.
pub(super) fn arrived(message: *mut GstMessage) {
    if ON_ITS_WAY.get() == message {
        ON_ITS_WAY.set(ptr::null_mut());
    }
}

impl LostErrors {
    /// Listens to every element a `decodebin` in `playbin` will connect.
    pub(super) fn watch(
        api: &'static GstApi,
        playbin: &Object<GstElement>,
        bus: Object<GstBus>,
    ) -> Arc<Self> {
        let lost = Arc::new(Self {
            api,
            bus,
            held: Mutex::default(),
        });
        // SAFETY: the signature is the one documented for the signal, and `release` gives the
        // reference in the data back with the closure.
        unsafe {
            let handler = std::mem::transmute::<
                unsafe extern "C" fn(*mut c_void, *mut GstElement, *mut GstElement, *mut c_void),
                GCallback,
            >(on_element_added);
            (api.g_signal_connect_data)(
                playbin.ptr().cast(),
                c"deep-element-added".as_ptr(),
                handler,
                Arc::into_raw(lost.clone()).cast_mut().cast(),
                Some(release),
                0,
            );
        }
        lost
    }

    fn held(&self) -> MutexGuard<'_, Vec<Message>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets everything. The messages hold their elements, which hold us.
    pub(super) fn clear(&self) {
        let held = std::mem::take(&mut *self.held());
        drop(held);
    }

    pub(super) fn next(&self) -> Lost {
        let mut held = self.held();
        while let Some(Message(api, message)) = held.first() {
            // SAFETY: the message holds its source, and the parent comes with a reference.
            let (parent, undecided) = unsafe {
                let src = (**message).src;
                (
                    Object::own(api, (api.gst_object_get_parent)(src), false),
                    (api.gst_element_is_locked_state)(src.cast()) != G_FALSE,
                )
            };
            // `decodebin` removes an element it gives up, and unlocks one it keeps.
            if parent.is_none() {
                held.remove(0);
            } else if undecided {
                return Lost::Undecided;
            } else {
                return Lost::Error(held.remove(0));
            }
        }
        Lost::None
    }
}

unsafe extern "C" fn release(data: *mut c_void, _closure: *mut c_void) {
    // SAFETY: the pointer `watch` made with `Arc::into_raw`.
    unsafe { drop(Arc::from_raw(data.cast::<LostErrors>())) };
}

/// Runs in the thread that connects the element, before the element does anything.
unsafe extern "C" fn on_element_added(
    _playbin: *mut c_void,
    parent: *mut GstElement,
    element: *mut GstElement,
    data: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the signal lends both elements, and the closure keeps `data`. The relay is freed
        // with its bus, which the element holds from here on.
        unsafe {
            Arc::increment_strong_count(data.cast::<LostErrors>());
            let lost = Arc::from_raw(data.cast::<LostErrors>());
            let api = lost.api;
            let factory = (api.gst_element_get_factory)(parent);
            if factory.is_null()
                || owned_str(api, (api.gst_object_get_name)(factory)).as_deref()
                    != Some("decodebin")
            {
                return;
            }
            let bin = Object::own(api, (api.gst_element_get_bus)(element), false);
            let front = Object::own(api, (api.gst_bus_new)(), false);
            let (Some(bin), Some(front)) = (bin, front) else {
                return;
            };
            let relay = Box::into_raw(Box::new(Relay { lost, bin }));
            (api.gst_bus_set_sync_handler)(
                front.ptr(),
                Some(pass_on),
                relay.cast(),
                Some(free_relay),
            );
            (api.gst_element_set_bus)(element, front.ptr());
        }
    }));
}

unsafe extern "C" fn free_relay(data: *mut c_void) {
    // SAFETY: the box made in `on_element_added`, freed once with its bus.
    unsafe { drop(Box::from_raw(data.cast::<Relay>())) };
}

/// Hands each message to the bin, and keeps the errors that get no further.
unsafe extern "C" fn pass_on(
    _bus: *mut GstBus,
    message: *mut GstMessage,
    data: *mut c_void,
) -> c_int {
    // SAFETY: the bus keeps the relay during the call. The message is ours, because we say that
    // we dropped it, and posting gives it away. So an error gets a second reference first.
    unsafe {
        let Relay { lost, bin } = &*data.cast::<Relay>();
        let api = lost.api;
        if (*message).kind != GST_MESSAGE_ERROR {
            (api.gst_bus_post)(bin.ptr(), message);
            return GST_BUS_DROP;
        }
        (api.gst_mini_object_ref)(message.cast());
        let kept = Message(api, message);
        ON_ITS_WAY.set(message);
        (api.gst_bus_post)(bin.ptr(), message);
        if !ON_ITS_WAY.replace(ptr::null_mut()).is_null() {
            lost.held().push(kept);
            let wake = (api.gst_message_new_application)(
                ptr::null_mut(),
                (api.gst_structure_new_empty)(c"mara".as_ptr()),
            );
            (api.gst_bus_post)(lost.bus.ptr(), wake);
        }
    }
    GST_BUS_DROP
}
