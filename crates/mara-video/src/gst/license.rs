//! Strict license mode: which plugins automatic plugging may use.

use std::collections::HashSet;
use std::ffi::{CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::ffi::*;
use crate::types::PlaybackError;

/// The plugins that were found to be free of the GPL when the media was opened.
/// Whatever is not in here is refused, known or not.
pub(super) struct Allowed {
    api: &'static GstApi,
    plugins: HashSet<String>,
    refused: AtomicBool,
}

/// Whether a declared license is known and is neither GPL nor nonfree.
fn is_free(license: &str) -> bool {
    let license = license.to_ascii_uppercase();
    let mut words = license.split(|c: char| !c.is_ascii_alphanumeric());
    !matches!(license.trim(), "" | "UNKNOWN")
        && words.all(|word| !word.starts_with("GPL") && word != "NONFREE")
}

/// The license of the FFmpeg that this plugin is linked to. Searching by name
/// could find another version than the one the plugin loads.
fn ffmpeg_license(plugin_file: &str) -> Option<String> {
    let file = CString::new(plugin_file).ok()?;
    // SAFETY: opens a library, looks a symbol up in it and its dependencies, and
    // copies the static string before closing it again.
    unsafe {
        let plugin = libc::dlopen(file.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if plugin.is_null() {
            return None;
        }
        let symbol = libc::dlsym(plugin, c"avcodec_license".as_ptr());
        let license = if symbol.is_null() {
            None
        } else {
            let license =
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> *const c_char>(symbol);
            borrowed_str(license())
        };
        libc::dlclose(plugin);
        license
    }
}

impl Allowed {
    pub(super) fn collect(api: &'static GstApi) -> Self {
        let mut plugins = HashSet::new();
        // SAFETY: the registry is a borrowed singleton, and the list is ours to
        // free. Names and licenses are valid as long as the list holds the plugin.
        unsafe {
            let list = (api.gst_registry_get_plugin_list)((api.gst_registry_get)());
            let mut node = list;
            while let Some(item) = node.as_ref() {
                let plugin = item.data.cast::<GstPlugin>();
                let license = borrowed_str((api.gst_plugin_get_license)(plugin));
                let name = borrowed_str((api.gst_plugin_get_name)(plugin));
                if let (Some(name), Some(license)) = (name, license)
                    && is_free(&license)
                    && (name != "libav"
                        || borrowed_str((api.gst_plugin_get_filename)(plugin))
                            .and_then(|file| ffmpeg_license(&file))
                            .is_some_and(|license| is_free(&license)))
                {
                    plugins.insert(name);
                }
                node = item.next;
            }
            (api.gst_plugin_list_free)(list);
        }
        Self {
            api,
            plugins,
            refused: AtomicBool::new(false),
        }
    }

    /// Whether a plugin was left out, which may be why a format is missing.
    pub(super) fn refused_any(&self) -> bool {
        self.refused.load(Ordering::SeqCst)
    }

    /// Whether an element may be made, and a note of it if not.
    ///
    /// # Safety
    /// `factory` is null or a valid element factory.
    unsafe fn allows(&self, factory: *mut GstObject) -> bool {
        let plugin = if factory.is_null() {
            None
        } else {
            // SAFETY: the factory lends the name of its plugin.
            unsafe { borrowed_str((self.api.gst_plugin_feature_get_plugin_name)(factory)) }
        };
        let allowed = plugin.is_some_and(|name| self.plugins.contains(&name));
        if !allowed {
            self.refused.store(true, Ordering::SeqCst);
        }
        allowed
    }

    /// Refuses decoders before they are made, for every element in `playbin`
    /// that chooses some.
    pub(super) fn guard(
        self: &Arc<Self>,
        playbin: &Object<GstElement>,
    ) -> Result<(), PlaybackError> {
        // SAFETY: an instance starts with its class, and a class with its type.
        let kind = unsafe {
            let gtype = **playbin.ptr().cast::<*const GType>();
            borrowed_str((self.api.g_type_name)(gtype))
        };
        if kind.as_deref() != Some("GstPlayBin") {
            return Err(PlaybackError::Unsupported {
                reason: format!(
                    "strict license mode cannot control this pipeline ({})",
                    kind.as_deref().unwrap_or("unknown")
                ),
            });
        }
        // SAFETY: the signature is the one documented for the signal.
        unsafe {
            let handler = std::mem::transmute::<
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut GstElement, *mut c_void),
                GCallback,
            >(on_element_added);
            self.connect(playbin.ptr(), c"deep-element-added".as_ptr(), handler);
        }
        Ok(())
    }

    /// # Safety
    /// `handler` must have the signature of `signal` with a pointer to
    /// `Allowed` at its end, and `element` must have that signal.
    unsafe fn connect(
        self: &Arc<Self>,
        element: *mut GstElement,
        signal: *const c_char,
        handler: GCallback,
    ) {
        let data = Arc::into_raw(self.clone()).cast_mut().cast();
        // SAFETY: `release` gives the reference in `data` back with the closure.
        unsafe {
            (self.api.g_signal_connect_data)(
                element.cast(),
                signal,
                handler,
                data,
                Some(release),
                0,
            );
        }
    }
}

unsafe extern "C" fn release(data: *mut c_void, _closure: *mut c_void) {
    // SAFETY: the pointer `connect` made with `Arc::into_raw`.
    unsafe { drop(Arc::from_raw(data.cast::<Allowed>())) };
}

unsafe extern "C" fn on_element_added(
    _bin: *mut c_void,
    _parent: *mut c_void,
    element: *mut GstElement,
    data: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the signal lends the element, and the closure keeps `data`.
        unsafe {
            Arc::increment_strong_count(data.cast::<Allowed>());
            let allowed = Arc::from_raw(data.cast::<Allowed>());
            let factory = (allowed.api.gst_element_get_factory)(element);
            if factory.is_null() {
                return;
            }
            let name = owned_str(allowed.api, (allowed.api.gst_object_get_name)(factory));
            if matches!(
                name.as_deref(),
                Some("decodebin" | "uridecodebin" | "parsebin")
            ) {
                let handler = std::mem::transmute::<
                    unsafe extern "C" fn(
                        *mut c_void,
                        *mut c_void,
                        *mut c_void,
                        *mut GstObject,
                        *mut c_void,
                    ) -> c_int,
                    GCallback,
                >(on_autoplug_select);
                allowed.connect(element, c"autoplug-select".as_ptr(), handler);
                let handler = std::mem::transmute::<
                    unsafe extern "C" fn(
                        *mut c_void,
                        *mut c_void,
                        *mut c_void,
                        *mut GValueArray,
                        *mut c_void,
                    ) -> *mut GValueArray,
                    GCallback,
                >(on_autoplug_sort);
                allowed.connect(element, c"autoplug-sort".as_ptr(), handler);
            }
        }
    }));
}

/// The refusal: an element is only made if this says so.
unsafe extern "C" fn on_autoplug_select(
    _bin: *mut c_void,
    _pad: *mut c_void,
    _caps: *mut c_void,
    factory: *mut GstObject,
    data: *mut c_void,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the signal lends the factory, and the closure keeps `data`.
        if unsafe { (*data.cast::<Allowed>()).allows(factory) } {
            GST_AUTOPLUG_SELECT_TRY
        } else {
            GST_AUTOPLUG_SELECT_SKIP
        }
    }))
    .unwrap_or(GST_AUTOPLUG_SELECT_SKIP)
}

/// Takes refused decoders off the list beforehand. Otherwise a parser settles on
/// a stream format that only the refused ones understand. Returns null to leave
/// the list as it is.
unsafe extern "C" fn on_autoplug_sort(
    _bin: *mut c_void,
    _pad: *mut c_void,
    _caps: *mut c_void,
    factories: *mut GValueArray,
    data: *mut c_void,
) -> *mut GValueArray {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the signal lends an array of factories, and takes over the one
        // that is returned. The closure keeps `data`.
        unsafe {
            let allowed = &*data.cast::<Allowed>();
            let api = allowed.api;
            if factories.is_null() {
                return ptr::null_mut();
            }
            let kept = (api.g_value_array_copy)(factories);
            for index in (0..(*kept).len).rev() {
                let value = (api.g_value_array_get_nth)(kept, index);
                if !allowed.allows((api.g_value_get_object)(value).cast()) {
                    (api.g_value_array_remove)(kept, index);
                }
            }
            kept
        }
    }))
    .unwrap_or(ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::is_free;

    #[test]
    fn only_known_licenses_without_the_gpl_are_free() {
        for license in ["LGPL", "BSD", "MIT/X11", "MPL", "LGPL version 2.1 or later"] {
            assert!(is_free(license), "{license}");
        }
        for license in [
            "GPL",
            "GPL/QPL",
            "GPLv3",
            "GPL version 3 or later",
            "nonfree and unredistributable",
            "unknown",
            "",
        ] {
            assert!(!is_free(license), "{license}");
        }
    }
}
