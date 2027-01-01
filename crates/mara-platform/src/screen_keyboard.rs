//! The keyboard on the screen of Windows, for windows somebody writes in on a touch screen.
//!
//! `IFrameworkInputPane` is the interface for desktop programs, and says where the keyboard is on
//! the screen. Nothing of this is loaded before a text field of a window gets the keyboard focus,
//! nor on a computer without a touch screen.

use crate::front::in_window;
use crate::managed_window::ManagedWindow;
use mara_types::{Rect, WindowEvent};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FrameworkInputPane, IFrameworkInputPane, IFrameworkInputPaneHandler,
    IFrameworkInputPaneHandler_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_MAXIMUMTOUCHES};
use windows::core::{BOOL, Result, implement};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

#[derive(Default)]
struct Place {
    /// On the screen, in physical pixels.
    rect: Option<RECT>,
    changed: bool,
}

fn lock(place: &Mutex<Place>) -> MutexGuard<'_, Place> {
    place.lock().unwrap_or_else(PoisonError::into_inner)
}

#[implement(IFrameworkInputPaneHandler)]
struct Handler {
    place: Arc<Mutex<Place>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Handler {
    fn note(&self, rect: Option<RECT>) {
        *lock(&self.place) = Place {
            rect,
            changed: true,
        };
        (self.wake)();
    }
}

impl IFrameworkInputPaneHandler_Impl for Handler_Impl {
    fn Showing(&self, rect: *const RECT, _: BOOL) -> Result<()> {
        // SAFETY: Windows passes a rectangle that lives for the call, or null.
        self.note(unsafe { rect.as_ref() }.copied());
        Ok(())
    }

    fn Hiding(&self, _: BOOL) -> Result<()> {
        self.note(None);
        Ok(())
    }
}

/// Follows the keyboard for one window.
pub(crate) struct ScreenKeyboard {
    pane: IFrameworkInputPane,
    cookie: u32,
    place: Arc<Mutex<Place>>,
    /// What the content heard last.
    told: Option<Rect>,
}

impl ScreenKeyboard {
    /// `None` without a touch screen or without the service.
    pub fn follow(window: &Window, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        // SAFETY: takes a constant.
        if unsafe { GetSystemMetrics(SM_MAXIMUMTOUCHES) } == 0 {
            return None;
        }
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let place = Arc::new(Mutex::new(Place::default()));
        let handler: IFrameworkInputPaneHandler = Handler {
            place: Arc::clone(&place),
            wake,
        }
        .into();
        // SAFETY: winit initialized COM for this thread, as an apartment whose calls arrive on
        // it, when it registered the window for drag and drop. Without that this fails, which is
        // handled. The window lives, as its owner calls this.
        unsafe {
            let pane: IFrameworkInputPane =
                CoCreateInstance(&FrameworkInputPane, None, CLSCTX_INPROC_SERVER).ok()?;
            let cookie = pane
                .AdviseWithHWND(HWND(handle.hwnd.get() as *mut _), &handler)
                .ok()?;
            // It may be open already.
            if let Ok(rect) = pane.Location()
                && rect.right > rect.left
                && rect.bottom > rect.top
            {
                *lock(&place) = Place {
                    rect: Some(rect),
                    changed: true,
                };
            }
            Some(Self {
                pane,
                cookie,
                place,
                told: None,
            })
        }
    }

    /// Whether it came, went or moved since this was asked last.
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut lock(&self.place).changed)
    }

    /// The event for the content, if something is new for a window whose content starts at
    /// `origin` on the screen and has this size, both in physical pixels.
    fn news(&mut self, origin: (i32, i32), size: (u32, u32), scale: f64) -> Option<WindowEvent> {
        let screen = lock(&self.place).rect;
        let rect =
            screen.and_then(|r| in_window((r.left, r.top, r.right, r.bottom), origin, size, scale));
        (rect != self.told).then(|| {
            self.told = rect;
            WindowEvent::KeyboardAreaChanged(rect)
        })
    }
}

impl Drop for ScreenKeyboard {
    fn drop(&mut self) {
        // SAFETY: ends what `AdviseWithHWND` started, on the same thread.
        let _ = unsafe { self.pane.Unadvise(self.cookie) };
    }
}

impl ManagedWindow {
    /// Starts following the keyboard, now that a field can be written in.
    pub(crate) fn follow_screen_keyboard(&mut self) {
        if !std::mem::replace(&mut self.keyboard_asked, true) {
            self.screen_keyboard = ScreenKeyboard::follow(&self.window, self.waker.clone());
        }
    }

    /// Tells the content where the keyboard covers the window, after one of them moved.
    pub(crate) fn report_screen_keyboard(&mut self) {
        let Some(keyboard) = &mut self.screen_keyboard else {
            return;
        };
        let Ok(at) = self.window.inner_position() else {
            return;
        };
        let size = self.window.inner_size();
        let news = keyboard.news(
            (at.x, at.y),
            (size.width, size.height),
            self.window.scale_factor(),
        );
        if let Some(event) = news
            && self.content.handle(event).redraw
        {
            self.scheduler.needs_redraw = true;
        }
    }
}
