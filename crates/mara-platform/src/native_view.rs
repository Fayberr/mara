use mara_scene::host::native::{MountedView, NativeView};
use std::{collections::HashMap, rc::Rc, sync::Arc};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Lives before the Window field so its children close while the HWND is valid.
pub(crate) struct NativeViews {
    active: HashMap<u64, Rc<dyn NativeView>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl NativeViews {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            active: HashMap::new(),
            wake,
        }
    }

    pub fn sync(&mut self, window: &Window, mounted: Vec<MountedView>) {
        if mounted.is_empty() && self.active.is_empty() {
            return;
        }
        self.active.retain(|id, view| {
            let mounted = mounted
                .iter()
                .any(|entry| entry.id == *id && Rc::ptr_eq(&entry.view, view));
            if !mounted {
                view.close();
            }
            mounted
        });
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        for entry in mounted {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.active.entry(entry.id) {
                if entry.placement.as_ref().is_none_or(|place| place.covered) {
                    continue;
                }
                // SAFETY: this adapter and its children are owned by the window's UI thread.
                // ManagedWindow drops NativeViews before it drops this HWND.
                unsafe { entry.view.attach(handle.hwnd.get(), self.wake.clone()) };
                slot.insert(entry.view.clone());
            }
            entry.view.place(entry.placement.as_ref());
        }
    }

    pub fn hide(&self) {
        for view in self.active.values() {
            view.place(None);
        }
    }

    pub fn parent_moved(&self) {
        for view in self.active.values() {
            view.parent_moved();
        }
    }
}

impl Drop for NativeViews {
    fn drop(&mut self) {
        for (_, view) in self.active.drain() {
            view.close();
        }
    }
}
