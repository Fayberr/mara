//! Systems without popup windows: overlays stay inside their window.

use super::Frame;
use mara_scene::host::PopupKind;
use mara_types::IntRect;
use winit::window::{Window, WindowAttributes};

pub(super) fn native_id(_window: &Window) -> Option<u32> {
    None
}

pub(super) enum Backend {}
pub(super) enum Surface {}

impl Backend {
    pub fn new(_window: &Window) -> Option<Self> {
        None
    }

    pub fn work_areas(&mut self, _window: &Window) -> Vec<IntRect> {
        match *self {}
    }

    pub fn translucent(&mut self) -> bool {
        match *self {}
    }

    pub fn take_frame_press(&mut self) -> bool {
        match *self {}
    }

    pub fn pointer(&mut self, _window: &Window) -> Option<(i32, i32)> {
        match *self {}
    }
}

pub(super) fn attributes(
    _attrs: WindowAttributes,
    _owner: &Window,
    _kind: PopupKind,
) -> Option<WindowAttributes> {
    None
}

impl Surface {
    pub fn new(
        _backend: &mut Backend,
        _window: &Window,
        _owner: &Window,
        _kind: PopupKind,
    ) -> Option<Self> {
        None
    }

    pub fn present(&mut self, _backend: &mut Backend, _window: &Window, _frame: Frame<'_>) -> bool {
        match *self {}
    }

    pub fn raise(&mut self, _backend: &mut Backend) {
        match *self {}
    }
}
