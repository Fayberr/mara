//! Hooks for live reload during development. Only with the `dev` feature.
//!
//! The host of the windows says where a window should appear and hears where it
//! is, without this crate knowing why.

use crate::options::WindowId;
use std::cell::RefCell;
use std::rc::Rc;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};

/// Where a window is, in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Geometry {
    /// Outer position; zero where the system does not tell (Wayland).
    pub x: i32,
    pub y: i32,
    /// Content size.
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub minimized: bool,
}

/// Where a new window should appear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub geometry: Geometry,
    /// Whether the window may take the keyboard when it appears.
    pub active: bool,
}

/// Implemented by whoever wants to place and follow windows. A `handle` is the
/// Win32 `HWND` or X11 window id, `0` where there is none.
pub trait DevHooks {
    /// Asked before a window is created.
    fn placement(&self, window: WindowId) -> Option<Placement>;
    /// The window exists and has not been shown.
    fn created(&self, window: WindowId, handle: u64);
    /// The first frame is on screen.
    fn shown(&self, window: WindowId, handle: u64, geometry: Geometry);
    /// Moved, resized, maximized or minimized.
    fn moved(&self, window: WindowId, handle: u64, geometry: Geometry);
}

thread_local! {
    static HOOKS: RefCell<Option<Rc<dyn DevHooks>>> = const { RefCell::new(None) };
}

/// Installs the hooks of this UI thread. Call before [`run_many`](crate::run_many).
pub fn set_hooks(hooks: Rc<dyn DevHooks>) {
    HOOKS.with(|slot| *slot.borrow_mut() = Some(hooks));
}

fn hooks() -> Option<Rc<dyn DevHooks>> {
    HOOKS.with(|slot| slot.borrow().clone())
}

pub(crate) fn place(mut attrs: WindowAttributes, id: WindowId) -> WindowAttributes {
    let Some(placement) = hooks().and_then(|h| h.placement(id)) else {
        return attrs;
    };
    let g = placement.geometry;
    if g.width > 0 && g.height > 0 {
        attrs = attrs.with_inner_size(PhysicalSize::new(g.width, g.height));
    }
    attrs
        .with_position(PhysicalPosition::new(g.x, g.y))
        .with_maximized(g.maximized)
        .with_active(placement.active)
}

fn handle(window: &Window) -> u64 {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as u64,
        #[allow(clippy::useless_conversion)] // `c_ulong` is `u32` on 32-bit targets.
        Ok(RawWindowHandle::Xlib(h)) => h.window.into(),
        Ok(RawWindowHandle::Xcb(h)) => h.window.get().into(),
        _ => 0,
    }
}

fn geometry(window: &Window) -> Geometry {
    let position = window.outer_position().unwrap_or_default();
    let size = window.inner_size();
    Geometry {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: window.is_maximized(),
        minimized: window.is_minimized().unwrap_or(false),
    }
}

pub(crate) fn created(id: WindowId, window: &Window) {
    if let Some(hooks) = hooks() {
        hooks.created(id, handle(window));
    }
}

pub(crate) fn shown(id: WindowId, window: &Window) {
    let Some(hooks) = hooks() else {
        return;
    };
    if let Some(placement) = hooks.placement(id) {
        let wanted = placement.geometry;
        // Window managers take a requested position as a wish.
        if !wanted.maximized
            && window
                .outer_position()
                .is_ok_and(|p| (p.x, p.y) != (wanted.x, wanted.y))
        {
            window.set_outer_position(PhysicalPosition::new(wanted.x, wanted.y));
        }
        if wanted.minimized {
            window.set_minimized(true);
        }
    }
    hooks.shown(id, handle(window), geometry(window));
}

pub(crate) fn moved(id: WindowId, window: &Window) {
    if let Some(hooks) = hooks() {
        hooks.moved(id, handle(window), geometry(window));
    }
}
