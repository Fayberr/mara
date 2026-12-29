//! Lifetime of the child window behind a swapchain. Not inside `gpu_win32.rs`:
//! an acceptance test includes that file, and a process has one event loop.

use crate::gpu_win32::SwapchainHost;
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use winit::event_loop::EventLoop;
use winit::platform::windows::EventLoopBuilderExtWindows as _;
use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use winit::window::Window;

#[test]
fn the_child_window_lives_as_long_as_something_can_draw_into_it() {
    let events = EventLoop::builder()
        .with_any_thread(true)
        .build()
        .expect("event loop");
    #[allow(deprecated)] // no loop needs to run for a window nothing shows
    let parent = events
        .create_window(Window::default_attributes().with_visible(false))
        .expect("window");
    let host = SwapchainHost::new(&Arc::new(parent)).expect("child window");
    // What a swapchain keeps hold of.
    let target = host.target();
    let Ok(RawWindowHandle::Win32(handle)) = target.window_handle().map(|h| h.as_raw()) else {
        panic!("not a Win32 window");
    };
    let child = HWND(handle.hwnd.get() as *mut _);
    let alive = || {
        // SAFETY: asks about a handle; any value is allowed.
        unsafe { IsWindow(Some(child)) }.as_bool()
    };
    drop(host);
    assert!(alive(), "destroyed while a surface can still present to it");
    drop(target);
    assert!(!alive(), "left behind");
}
