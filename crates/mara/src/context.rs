//! Window state signals, native window actions, and frameless title bar helpers.

#[cfg(feature = "export")]
mod export;

use mara_platform::{WindowId, WindowOptions};
use mara_reactive::{Scope, Signal, on_cleanup};
use mara_scene::host::{
    EventResult, Frame, HostRequest, PopupContent, TitlebarRegions, Wakeup, WindowContent,
};
use mara_types::{
    Attention, ClickThrough, ColorScheme, EdgeReserve, FocusPolicy, MonitorInfo, MonitorPlacement,
    Rect, SharedStr, Size, WindowBounds, WindowCapabilities, WindowEvent, WindowLayer,
    WindowSetting,
};
use mara_ui::{Direction, Element, IntoElement, Styled, Ui, UiConfig, row};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// A window's view with its types erased, so that opening a window is compiled once, in this crate,
/// and not again in every app for each view it has.
pub(crate) type ViewFn = Box<dyn FnOnce(Scope) -> Element>;

/// Erases the type of a view. The only window code an app still compiles for itself.
pub(crate) fn erase_view<E: IntoElement + 'static>(
    direction: Direction,
    view: impl FnOnce(Scope) -> E + 'static,
) -> ViewFn {
    Box::new(move |cx| {
        mara_ui::set_direction(direction);
        view(cx).into_element()
    })
}

static NEXT_MARKER: AtomicU64 = AtomicU64::new(1);

/// Answer returned by [`WindowHandle::on_close_requested`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDecision {
    /// Proceed with closing the window.
    Allow,
    /// Keep the window open.
    Prevent,
}

type CloseHandler = Rc<RefCell<dyn FnMut() -> CloseDecision>>;

thread_local! {
    static CURRENT_WINDOW: RefCell<Vec<WindowHandle>> = const { RefCell::new(Vec::new()) };
}

struct WindowScopeGuard;
impl Drop for WindowScopeGuard {
    fn drop(&mut self) {
        CURRENT_WINDOW.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

fn push_window(handle: WindowHandle) -> WindowScopeGuard {
    CURRENT_WINDOW.with(|stack| stack.borrow_mut().push(handle));
    WindowScopeGuard
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TitlebarRole {
    Drag,
    Interactive,
    Maximize,
}

#[derive(Default)]
struct TitlebarRegistry {
    entries: Vec<(SharedStr, TitlebarRole)>,
}

impl TitlebarRegistry {
    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn register(&mut self, role: TitlebarRole) -> SharedStr {
        let id = NEXT_MARKER.fetch_add(1, Ordering::Relaxed);
        let marker = SharedStr::from(format!("__mara_tb_{id}"));
        self.entries.push((marker.clone(), role));
        marker
    }

    fn remove(&mut self, marker: &SharedStr) {
        self.entries.retain(|(id, _)| id != marker);
    }

    fn compute(&self, ui: &Ui) -> Option<TitlebarRegions> {
        if self.entries.is_empty() {
            return None;
        }
        let mut regions = TitlebarRegions::default();
        for (marker, role) in &self.entries {
            let Some(node) = ui.find(marker.as_str()) else {
                continue;
            };
            let Some(rect) = ui.bounds(node) else {
                continue;
            };
            if rect.width <= 0.0 || rect.height <= 0.0 {
                continue;
            }
            match role {
                TitlebarRole::Drag => regions.drag.push(rect),
                TitlebarRole::Interactive => regions.interactive.push(rect),
                TitlebarRole::Maximize => regions.maximize_button = Some(rect),
            }
        }
        Some(regions)
    }
}

#[derive(Default)]
struct ClickRegionRegistry {
    entries: Vec<SharedStr>,
    had_entries: bool,
}

impl ClickRegionRegistry {
    fn is_empty(&self) -> bool {
        self.entries.is_empty() && !self.had_entries
    }

    fn register(&mut self) -> SharedStr {
        let id = NEXT_MARKER.fetch_add(1, Ordering::Relaxed);
        let marker = SharedStr::from(format!("__mara_cr_{id}"));
        self.entries.push(marker.clone());
        self.had_entries = true;
        marker
    }

    fn remove(&mut self, marker: &SharedStr) {
        self.entries.retain(|id| id != marker);
    }

    fn compute(&mut self, ui: &Ui) -> Option<Vec<Rect>> {
        if self.entries.is_empty() {
            if self.had_entries {
                self.had_entries = false;
                return Some(Vec::new());
            }
            return None;
        }
        let mut rects = Vec::with_capacity(self.entries.len());
        for marker in &self.entries {
            let Some(node) = ui.find(marker.as_str()) else {
                continue;
            };
            let Some(rect) = ui.bounds(node) else {
                continue;
            };
            if rect.width > 0.0 && rect.height > 0.0 {
                rects.push(rect);
            }
        }
        Some(rects)
    }
}

type WakerSlot = Rc<RefCell<Option<Arc<dyn Fn() + Send + Sync>>>>;

/// How a window was asked to open, which is what it reports until the system
/// says otherwise: a window that opens maximized still has to remember where
/// it goes when restored.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Opening {
    pub maximized: bool,
    pub position: Option<(i32, i32)>,
}

impl Opening {
    pub(crate) fn of(options: &WindowOptions) -> Self {
        Self {
            maximized: options.maximized,
            position: options.screen_position,
        }
    }
}

struct WindowState {
    id: Option<WindowId>,
    #[cfg(windows)]
    hwnd: Option<isize>,
    size: Signal<Size>,
    scale_factor: Signal<f32>,
    focused: Signal<bool>,
    maximized: Signal<bool>,
    fullscreen: Signal<bool>,
    occluded: Signal<bool>,
    bounds: Signal<WindowBounds>,
    color_scheme: Signal<ColorScheme>,
    capabilities: Signal<WindowCapabilities>,
    #[cfg(feature = "effects")]
    graphics_card: Signal<bool>,
    monitors: Signal<Vec<MonitorInfo>>,
    monitors_requested: Cell<bool>,
    unsupported: Signal<Option<(WindowSetting, SharedStr)>>,
    requests: RefCell<Vec<HostRequest>>,
    #[cfg(feature = "export")]
    pictures: RefCell<Option<Vec<export::PictureRequest>>>,
    titlebar: RefCell<TitlebarRegistry>,
    click_regions: RefCell<ClickRegionRegistry>,
    close_handlers: RefCell<Vec<(u64, CloseHandler)>>,
    waker: WakerSlot,
}

impl WindowState {
    fn new(
        cx: Scope,
        id: WindowId,
        size: Size,
        scale: f32,
        opening: Opening,
        scheme_override: Option<ColorScheme>,
    ) -> Self {
        let initial_scheme = scheme_override
            .or_else(mara_platform::system_color_scheme)
            .unwrap_or(ColorScheme::Light);
        Self {
            id: Some(id),
            #[cfg(windows)]
            hwnd: mara_platform::current_window_hwnd(),
            size: cx.signal(size),
            scale_factor: cx.signal(scale),
            focused: cx.signal(true),
            maximized: cx.signal(opening.maximized),
            fullscreen: cx.signal(false),
            occluded: cx.signal(false),
            bounds: cx.signal(WindowBounds {
                position: opening.position,
                size,
            }),
            color_scheme: cx.signal(initial_scheme),
            capabilities: cx.signal(WindowCapabilities::default()),
            #[cfg(feature = "effects")]
            graphics_card: cx.signal(false),
            monitors: cx.signal(Vec::new()),
            monitors_requested: Cell::new(false),
            unsupported: cx.signal(None),
            requests: RefCell::new(Vec::new()),
            #[cfg(feature = "export")]
            pictures: RefCell::new(Some(Vec::new())),
            titlebar: RefCell::new(TitlebarRegistry::default()),
            click_regions: RefCell::new(ClickRegionRegistry::default()),
            close_handlers: RefCell::new(Vec::new()),
            waker: Rc::new(RefCell::new(None)),
        }
    }

    fn push_request(&self, req: HostRequest) {
        self.requests.borrow_mut().push(req);
        if let Some(waker) = self.waker.borrow().as_ref() {
            waker();
        }
    }
}

/// Reactive handle to the enclosing native window, obtained via [`use_window`].
///
/// Signals stay synchronized with OS window events without requiring a custom
/// [`WindowContent`] wrapper. Actions queue host requests directly on the window.
#[derive(Clone)]
pub struct WindowHandle {
    state: Rc<WindowState>,
}

impl std::fmt::Debug for WindowHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowHandle")
            .field("id", &self.state.id)
            .finish()
    }
}

impl WindowHandle {
    /// The platform window identifier, when hosted by `App`.
    pub fn id(&self) -> Option<WindowId> {
        self.state.id
    }

    /// Raw Win32 `HWND` for this window, suitable for [`mara_desktop::Taskbar::new`](mara_desktop::Taskbar::new).
    ///
    /// Returns `None` outside a live native window (for example in unit tests or headless runs).
    #[cfg(windows)]
    pub fn hwnd(&self) -> Option<isize> {
        self.state.hwnd
    }

    /// Connects to the taskbar badge, progress bar, and flash controls for this window.
    ///
    /// On Windows this supplies [`hwnd`](Self::hwnd) automatically. On Linux `desktop_id`
    /// names the application's `.desktop` file (for example `"com.example.notes.desktop"`).
    #[cfg(feature = "desktop")]
    pub fn taskbar(&self, desktop_id: &str) -> mara_desktop::Result<mara_desktop::Taskbar> {
        #[cfg(windows)]
        let hwnd = self.hwnd();
        #[cfg(not(windows))]
        let hwnd = None;
        mara_desktop::Taskbar::new(desktop_id, hwnd)
    }

    /// Logical content size in pixels.
    pub fn size(&self) -> Signal<Size> {
        self.state.size
    }

    /// Display scale factor (physical pixels per logical pixel).
    pub fn scale_factor(&self) -> Signal<f32> {
        self.state.scale_factor
    }

    /// Whether the window currently has OS keyboard focus.
    pub fn focused(&self) -> Signal<bool> {
        self.state.focused
    }

    /// Whether the window is currently maximized.
    pub fn maximized(&self) -> Signal<bool> {
        self.state.maximized
    }

    /// Whether the window is currently in fullscreen mode.
    pub fn fullscreen(&self) -> Signal<bool> {
        self.state.fullscreen
    }

    /// Whether nobody can see the window: it is minimized or, where the system reports that (X11),
    /// completely covered by others.
    pub fn occluded(&self) -> Signal<bool> {
        self.state.occluded
    }

    /// Where the window is while neither maximized, fullscreen nor minimized.
    /// Save this with [`maximized`](Self::maximized) and hand it to
    /// [`Window::bounds`](crate::Window::bounds) to open the window the same
    /// way next time.
    pub fn bounds(&self) -> Signal<WindowBounds> {
        self.state.bounds
    }

    /// Current system light or dark color scheme preference.
    pub fn color_scheme(&self) -> Signal<ColorScheme> {
        self.state.color_scheme
    }

    /// Whether the graphics card paints this window, so that effects run as WGSL. Otherwise the
    /// processor does and uses their function or stand-in. It is `false` until the first frame,
    /// and changes when a window moves to the card or loses it.
    #[cfg(feature = "effects")]
    pub fn graphics_card(&self) -> Signal<bool> {
        self.state.graphics_card
    }

    /// Capabilities of the active windowing backend for non-normal windows.
    pub fn capabilities(&self) -> Signal<WindowCapabilities> {
        self.state.capabilities
    }

    /// Connected monitors with stable ids, physical bounds, work areas, and scales.
    ///
    /// Lazily requests the first snapshot from the platform backend if none has
    /// arrived yet so normal windows pay nothing at startup.
    pub fn monitors(&self) -> Signal<Vec<MonitorInfo>> {
        if !self.state.monitors_requested.replace(true)
            && self.state.monitors.with_untracked(|m| m.is_empty())
        {
            self.state.push_request(HostRequest::RefreshMonitors);
        }
        self.state.monitors
    }

    /// Most recent setting rejected by the backend, together with its reason.
    pub fn unsupported_setting(&self) -> Signal<Option<(WindowSetting, SharedStr)>> {
        self.state.unsupported
    }

    /// Requests a fresh monitor snapshot via [`monitors`](Self::monitors).
    pub fn refresh_monitors(&self) {
        self.state.monitors_requested.set(true);
        self.state.push_request(HostRequest::RefreshMonitors);
    }

    /// Updates how pointer clicks interact with this window.
    pub fn set_click_through(&self, mode: ClickThrough) {
        self.state.push_request(HostRequest::SetClickThrough(mode));
    }

    /// Updates whether this window accepts keyboard focus.
    pub fn set_focus_policy(&self, policy: FocusPolicy) {
        self.state.push_request(HostRequest::SetFocusPolicy(policy));
    }

    /// Updates whether this window is listed in the taskbar and Alt+Tab.
    pub fn set_show_in_taskbar(&self, show: bool) {
        self.state.push_request(HostRequest::SetShowInTaskbar(show));
    }

    /// Updates the stacking layer relative to normal windows.
    pub fn set_layer(&self, layer: WindowLayer) {
        self.state.push_request(HostRequest::SetLayer(layer));
    }

    /// Reserves or clears a screen edge reservation for this window.
    pub fn set_edge_reserve(&self, reserve: Option<EdgeReserve>) {
        self.state
            .push_request(HostRequest::SetEdgeReserve(reserve));
    }

    /// Moves this window relative to a monitor corner, edge, or center.
    pub fn place_on_monitor(&self, placement: MonitorPlacement) {
        self.state
            .push_request(HostRequest::PlaceOnMonitor(placement));
    }

    /// Marks `element`'s laid-out bounds as clickable while areas outside
    /// registered regions pass clicks through to windows below.
    pub fn click_region(&self, element: Element) -> Element {
        let marker = self.state.click_regions.borrow_mut().register();
        let state = Rc::downgrade(&self.state);
        let cleanup_marker = marker.clone();
        on_cleanup(move || {
            if let Some(state) = state.upgrade() {
                state.click_regions.borrow_mut().remove(&cleanup_marker);
            }
        });
        let marker_node = row()
            .absolute()
            .top(0.0)
            .left(0.0)
            .right(0.0)
            .bottom(0.0)
            .pointer_events(false)
            .test_id(marker);
        element.child(marker_node)
    }

    /// Minimizes the window.
    pub fn minimize(&self) {
        self.state.push_request(HostRequest::Minimize);
    }

    /// Toggles between maximized and restored window states.
    pub fn toggle_maximize(&self) {
        self.state.push_request(HostRequest::ToggleMaximize);
    }

    /// Enters or exits fullscreen mode.
    pub fn set_fullscreen(&self, fullscreen: bool) {
        self.state
            .push_request(HostRequest::SetFullscreen(fullscreen));
    }

    /// Registers a handler invoked when the user or OS requests closing the window
    /// (close button, Alt+F4, or window manager close).
    ///
    /// Returning [`CloseDecision::Prevent`] keeps the window open, for example while
    /// prompting about unsaved work. Programmatic [`close`](Self::close) and
    /// [`close_window`](crate::close_window) bypass this guard and close immediately.
    ///
    /// If multiple handlers are registered, all of them run and any
    /// [`CloseDecision::Prevent`] keeps the window open. Handlers are automatically
    /// removed when the current reactive scope is disposed.
    pub fn on_close_requested(&self, handler: impl FnMut() -> CloseDecision + 'static) {
        let id = NEXT_MARKER.fetch_add(1, Ordering::Relaxed);
        self.state
            .close_handlers
            .borrow_mut()
            .push((id, Rc::new(RefCell::new(handler))));
        let state = Rc::downgrade(&self.state);
        on_cleanup(move || {
            if let Some(state) = state.upgrade() {
                state.close_handlers.borrow_mut().retain(|(k, _)| *k != id);
            }
        });
    }

    fn run_close_handlers(&self) -> bool {
        let handlers: Vec<CloseHandler> = self
            .state
            .close_handlers
            .borrow()
            .iter()
            .map(|(_, h)| Rc::clone(h))
            .collect();
        if handlers.is_empty() {
            return false;
        }
        let mut prevent = false;
        mara_reactive::batch(|| {
            for handler in handlers {
                if let Ok(mut handler) = handler.try_borrow_mut()
                    && handler() == CloseDecision::Prevent
                {
                    prevent = true;
                }
            }
        });
        prevent
    }

    /// Requests closing the window immediately.
    ///
    /// Unlike user-initiated close requests (close button, Alt+F4, or window manager
    /// close), this bypasses [`on_close_requested`](Self::on_close_requested).
    pub fn close(&self) {
        self.state.push_request(HostRequest::Close);
    }

    /// Brings the window in front of the others and gives it the keyboard,
    /// restoring it first if it is minimized. For what the user just asked
    /// for: a click on the tray icon or on a notification, or starting the app
    /// a second time.
    ///
    /// The system decides. Where it does not let an app take the keyboard,
    /// the window is marked in the taskbar instead, and on Wayland that is all
    /// an app can ask for.
    pub fn bring_to_front(&self) {
        self.state.push_request(HostRequest::BringToFront);
    }

    /// Marks the window in the taskbar until the user comes to it. Does
    /// nothing while it has the keyboard.
    pub fn request_attention(&self, attention: Attention) {
        self.state
            .push_request(HostRequest::RequestAttention(attention));
    }

    /// Updates the native window title.
    pub fn set_title(&self, title: impl Into<SharedStr>) {
        self.state.push_request(HostRequest::SetTitle(title.into()));
    }

    /// Starts a native OS window drag from the current pointer press.
    pub fn drag(&self) {
        self.state.push_request(HostRequest::DragWindow);
    }

    /// Overrides the window's native title bar regions directly.
    pub fn set_titlebar(&self, regions: TitlebarRegions) {
        self.state.push_request(HostRequest::SetTitlebar(regions));
    }

    /// Marks `element`'s laid-out bounds as a draggable title bar area.
    pub fn titlebar_drag(&self, element: Element) -> Element {
        self.mark(element, TitlebarRole::Drag)
    }

    /// Marks `element`'s laid-out bounds as interactive inside a drag region
    /// (for example minimize/close buttons, tabs, or a search field).
    pub fn titlebar_interactive(&self, element: Element) -> Element {
        self.mark(element, TitlebarRole::Interactive)
    }

    /// Marks `element`'s laid-out bounds as the maximize button (enables Snap Layouts on Windows).
    pub fn titlebar_maximize(&self, element: Element) -> Element {
        self.mark(element, TitlebarRole::Maximize)
    }

    fn mark(&self, element: Element, role: TitlebarRole) -> Element {
        let marker = self.state.titlebar.borrow_mut().register(role);
        let state = Rc::downgrade(&self.state);
        let cleanup_marker = marker.clone();
        on_cleanup(move || {
            if let Some(state) = state.upgrade() {
                state.titlebar.borrow_mut().remove(&cleanup_marker);
            }
        });
        let marker_node = row()
            .absolute()
            .top(0.0)
            .left(0.0)
            .right(0.0)
            .bottom(0.0)
            .pointer_events(false)
            .test_id(marker);
        element.child(marker_node)
    }
}

/// Returns a [`WindowHandle`] for the current window.
///
/// Panics if called outside a window mounted through [`App`](crate::App) or
/// [`open_window`](crate::open_window). Use [`try_use_window`] for view code
/// that may also run inside headless unit tests.
pub fn use_window() -> WindowHandle {
    try_use_window().expect("use_window() called outside a Mara window")
}

/// Returns a [`WindowHandle`] when called inside a window hosted by [`App`](crate::App),
/// or `None` outside one (for example in `mara-testing` unit tests).
pub fn try_use_window() -> Option<WindowHandle> {
    CURRENT_WINDOW.with(|stack| stack.borrow().last().cloned())
}

/// Marks `element`'s laid-out bounds as a draggable title bar region on the current window.
pub fn titlebar_drag(element: Element) -> Element {
    match try_use_window() {
        Some(win) => win.titlebar_drag(element),
        None => element,
    }
}

/// Marks `element`'s laid-out bounds as interactive inside a custom title bar on the current window.
pub fn titlebar_interactive(element: Element) -> Element {
    match try_use_window() {
        Some(win) => win.titlebar_interactive(element),
        None => element,
    }
}

/// Marks `element`'s laid-out bounds as the maximize button on the current window.
pub fn titlebar_maximize(element: Element) -> Element {
    match try_use_window() {
        Some(win) => win.titlebar_maximize(element),
        None => element,
    }
}

/// Marks `element`'s laid-out bounds as a clickable region on the current window.
pub fn click_region(element: Element) -> Element {
    match try_use_window() {
        Some(win) => win.click_region(element),
        None => element,
    }
}

/// Facade `WindowContent` wrapper that feeds [`WindowHandle`] signals and tracks
/// laid-out title bar regions automatically.
pub(crate) struct WindowHost {
    ui: Ui,
    handle: WindowHandle,
    #[cfg_attr(not(feature = "headless"), allow(dead_code))]
    title: SharedStr,
    last_titlebar: Option<TitlebarRegions>,
    last_click_regions: Option<Vec<Rect>>,
    #[cfg(feature = "dev")]
    dev: crate::dev::WindowDev,
    #[cfg(all(feature = "headless", feature = "dev"))]
    dev_seen: (u64, u64),
}

impl WindowHost {
    #[cfg(test)]
    fn new<E, F>(id: WindowId, config: UiConfig, opening: Opening, view: F) -> Self
    where
        E: IntoElement + 'static,
        F: FnOnce(Scope) -> E + 'static,
    {
        let view = erase_view(Direction::ByText, view);
        Self::new_with_options(id, SharedStr::from(""), config, opening, None, view)
    }

    pub(crate) fn new_with_options(
        id: WindowId,
        title: SharedStr,
        config: UiConfig,
        opening: Opening,
        scheme_override: Option<ColorScheme>,
        view: ViewFn,
    ) -> Self {
        let initial_size = config.size;
        let initial_scale = config.scale;
        // Holds the guard until the whole tree stands: what `dynamic`, `show` and `themed` build is
        // only built after `view` has returned.
        let slot: RefCell<Option<(WindowHandle, WindowScopeGuard)>> = RefCell::new(None);
        #[cfg(feature = "dev")]
        let dev = crate::dev::WindowDev::new(id);
        #[cfg(feature = "dev")]
        crate::dev::mounting(true);
        let ui = Ui::new(
            |cx| {
                let state = Rc::new(WindowState::new(
                    cx,
                    id,
                    initial_size,
                    initial_scale,
                    opening,
                    scheme_override,
                ));
                let handle = WindowHandle { state };
                slot.replace(Some((handle.clone(), push_window(handle))));
                #[cfg(feature = "dev")]
                crate::dev::attach_overlay(cx);
                view(cx)
            },
            config,
        );
        let (handle, guard) = slot.into_inner().expect("Ui::new mounted root view");
        drop(guard);
        #[cfg(feature = "dev")]
        crate::dev::mounting(false);
        #[cfg(all(feature = "headless", feature = "dev"))]
        let dev_seen = {
            let d = crate::dev::dev();
            (d.revision.get_untracked(), d.rebuild.get_untracked())
        };
        Self {
            ui,
            handle,
            title,
            last_titlebar: None,
            last_click_regions: None,
            #[cfg(feature = "dev")]
            dev,
            #[cfg(all(feature = "headless", feature = "dev"))]
            dev_seen,
        }
    }

    #[cfg(feature = "headless")]
    pub(crate) fn ui(&self) -> &Ui {
        &self.ui
    }

    #[cfg(feature = "headless")]
    pub(crate) fn ui_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }

    #[cfg(feature = "headless")]
    pub(crate) fn title(&self) -> &str {
        self.title.as_str()
    }

    #[cfg(feature = "headless")]
    pub(crate) fn set_title_cache(&mut self, title: &str) {
        self.title = SharedStr::from(title.to_owned());
    }

    #[cfg(all(feature = "headless", feature = "dev"))]
    pub(crate) fn dev_poll(&mut self) -> bool {
        let d = crate::dev::dev();
        let next = (d.revision.get_untracked(), d.rebuild.get_untracked());
        let changed = next != self.dev_seen || d.tweaked.get();
        if changed {
            self.dev_seen = next;
        }
        changed
    }

    #[cfg(all(feature = "headless", not(feature = "dev")))]
    pub(crate) fn dev_poll(&mut self) -> bool {
        false
    }

    fn sync_event_signals(&self, event: &WindowEvent) {
        let state = &self.handle.state;
        match event {
            WindowEvent::ScaleFactorChanged(scale) => {
                state.scale_factor.set(*scale);
            }
            WindowEvent::Focused(focused) => {
                state.focused.set(*focused);
            }
            WindowEvent::Maximized(max) => {
                state.maximized.set(*max);
            }
            WindowEvent::Fullscreen(full) => {
                state.fullscreen.set(*full);
            }
            WindowEvent::Occluded(occluded) => {
                state.occluded.set(*occluded);
            }
            WindowEvent::Bounds(bounds) => {
                state.bounds.set(*bounds);
            }
            WindowEvent::ColorSchemeChanged(scheme) => {
                state.color_scheme.set(*scheme);
            }
            #[cfg(feature = "effects")]
            WindowEvent::GraphicsCard(card) => {
                if state.graphics_card.get_untracked() != *card {
                    state.graphics_card.set(*card);
                }
            }
            WindowEvent::Capabilities(caps) => {
                state.capabilities.set(**caps);
            }
            WindowEvent::MonitorsChanged(monitors) => {
                state.monitors_requested.set(true);
                state.monitors.set(monitors.clone());
            }
            WindowEvent::UnsupportedSetting { setting, reason } => {
                state.unsupported.set(Some((*setting, reason.clone())));
            }
            _ => {}
        }
    }

    /// The size of the view, which is the window's with the zoom applied.
    fn sync_size(&self) {
        let size = self.ui.viewport().0;
        if self.handle.state.size.get_untracked() != size {
            self.handle.state.size.set(size);
        }
    }

    fn flush_titlebar(&mut self, out: &mut Vec<HostRequest>) {
        let empty = TitlebarRegions::default();
        let next = if self.handle.state.titlebar.borrow().is_empty() {
            empty.clone()
        } else {
            let Some(mut regions) = self.handle.state.titlebar.borrow().compute(&self.ui) else {
                return;
            };
            let zoom = self.ui.zoom();
            let scale = |r: &mut Rect| {
                *r = Rect::new(r.x * zoom, r.y * zoom, r.width * zoom, r.height * zoom);
            };
            regions.drag.iter_mut().for_each(scale);
            regions.interactive.iter_mut().for_each(scale);
            regions.maximize_button.iter_mut().for_each(scale);
            regions
        };
        let prev = self.last_titlebar.as_ref().unwrap_or(&empty);
        if next != *prev {
            out.push(HostRequest::SetTitlebar(next.clone()));
            self.last_titlebar = (next != empty).then_some(next);
        }
    }
    fn flush_click_regions(&mut self, out: &mut Vec<HostRequest>) {
        if self.handle.state.click_regions.borrow().is_empty() {
            return;
        }
        let Some(mut next) = self
            .handle
            .state
            .click_regions
            .borrow_mut()
            .compute(&self.ui)
        else {
            return;
        };
        let zoom = self.ui.zoom();
        for r in &mut next {
            *r = Rect::new(r.x * zoom, r.y * zoom, r.width * zoom, r.height * zoom);
        }
        if self.last_click_regions.as_ref() != Some(&next) {
            let mode = if next.is_empty() {
                ClickThrough::All
            } else {
                ClickThrough::Regions(next.clone())
            };
            out.push(HostRequest::SetClickThrough(mode));
            self.last_click_regions = Some(next);
        }
    }
}

impl WindowContent for WindowHost {
    fn handle(&mut self, event: WindowEvent) -> EventResult {
        let _guard = push_window(self.handle.clone());
        self.sync_event_signals(&event);
        #[cfg(feature = "dev")]
        self.dev.event(&event);
        let prevent_close =
            matches!(event, WindowEvent::CloseRequested) && self.handle.run_close_handlers();
        let mut result = self.ui.handle(event);
        if prevent_close {
            result.prevent_close = true;
            result.handled = true;
        }
        self.sync_size();
        result
    }

    fn frame(&mut self, now: Instant) -> Frame<'_> {
        let _guard = push_window(self.handle.clone());
        // Without a change in between, the second call returns the same frame.
        #[cfg(feature = "dev")]
        self.dev.frame(&mut self.ui, now);
        // A zoom change takes effect here; views that follow the size need it.
        let _ = self.ui.frame(now);
        self.sync_size();
        #[cfg(feature = "export")]
        if self.picture_requested() {
            self.ui.frame(now);
            self.export_pictures();
        }
        self.ui.frame(now)
    }

    #[cfg(feature = "webview")]
    fn native_views(&self) -> Vec<mara_scene::host::native::MountedView> {
        self.ui.native_views()
    }

    fn next_wakeup(&self) -> Wakeup {
        #[cfg(feature = "export")]
        if self.picture_requested() {
            return Wakeup::NextFrame;
        }
        self.ui.next_wakeup()
    }

    fn take_requests(&mut self) -> Vec<HostRequest> {
        let mut out = self.ui.take_requests();
        self.flush_titlebar(&mut out);
        self.flush_click_regions(&mut out);
        out.append(&mut self.handle.state.requests.borrow_mut());
        out
    }

    fn set_waker(&mut self, waker: Arc<dyn Fn() + Send + Sync>) {
        *self.handle.state.waker.borrow_mut() = Some(waker.clone());
        self.ui.set_waker(waker);
    }

    fn set_access_active(&mut self, active: bool) {
        self.ui.set_access_active(active);
    }

    fn take_access_update(&mut self, full: bool) -> Option<mara_scene::host::AccessTreeUpdate> {
        self.ui.take_access_update(full)
    }

    fn perform_access_action(&mut self, request: mara_scene::host::AccessActionRequest) -> bool {
        let _guard = push_window(self.handle.clone());
        WindowContent::perform_access_action(&mut self.ui, request)
    }

    fn popup_content(&mut self) -> Option<&mut dyn PopupContent> {
        self.ui.popup_content()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::{Anchor, Point, Rect};
    use mara_ui::column;

    #[test]
    fn window_host_syncs_signals_and_actions() {
        let seen = Rc::new(RefCell::new(None));
        let capture = seen.clone();
        let config = UiConfig {
            size: Size::new(800.0, 600.0),
            system_fonts: false,
            ..UiConfig::default()
        };
        let mut host = WindowHost::new(WindowId(1), config, Opening::default(), move |_cx| {
            let win = use_window();
            capture.replace(Some(win));
            column().full()
        });
        let win = seen.borrow().clone().expect("window handle");

        host.handle(WindowEvent::Resized(Size::new(640.0, 480.0)));
        host.handle(WindowEvent::ScaleFactorChanged(2.0));
        host.handle(WindowEvent::Focused(false));
        host.handle(WindowEvent::Maximized(true));
        host.handle(WindowEvent::Fullscreen(true));
        host.handle(WindowEvent::Occluded(true));
        let placed = WindowBounds {
            position: Some((40, -8)),
            size: Size::new(640.0, 480.0),
        };
        host.handle(WindowEvent::Bounds(placed));
        host.handle(WindowEvent::ColorSchemeChanged(ColorScheme::Dark));

        assert_eq!(win.size().get_untracked(), Size::new(640.0, 480.0));
        assert_eq!(win.scale_factor().get_untracked(), 2.0);
        assert!(!win.focused().get_untracked());
        assert!(win.maximized().get_untracked());
        assert!(win.fullscreen().get_untracked());
        assert!(win.occluded().get_untracked());
        assert_eq!(win.bounds().get_untracked(), placed);
        assert_eq!(win.color_scheme().get_untracked(), ColorScheme::Dark);
        host.handle(WindowEvent::Fullscreen(false));
        assert!(!win.fullscreen().get_untracked());
        #[cfg(feature = "effects")]
        for card in [true, false] {
            host.handle(WindowEvent::GraphicsCard(card));
            assert_eq!(win.graphics_card().get_untracked(), card);
        }

        win.minimize();
        win.toggle_maximize();
        win.set_fullscreen(true);
        win.set_title("Renamed");
        win.drag();
        win.close();
        win.bring_to_front();
        win.request_attention(Attention::Urgent);
        let requests = host.take_requests();
        assert!(requests.contains(&HostRequest::Minimize));
        assert!(requests.contains(&HostRequest::ToggleMaximize));
        assert!(requests.contains(&HostRequest::SetFullscreen(true)));
        assert!(requests.contains(&HostRequest::SetTitle("Renamed".into())));
        assert!(requests.contains(&HostRequest::DragWindow));
        assert!(requests.contains(&HostRequest::Close));
        assert!(requests.contains(&HostRequest::BringToFront));
        assert!(requests.contains(&HostRequest::RequestAttention(Attention::Urgent)));
    }

    #[test]
    fn parts_built_after_the_view_know_their_window() {
        let config = UiConfig {
            size: Size::new(800.0, 500.0),
            system_fonts: false,
            ..UiConfig::default()
        };
        let known = Rc::new(RefCell::new(Vec::new()));
        let seen = known.clone();
        let _host = WindowHost::new(WindowId(3), config, Opening::default(), move |_cx| {
            mara_ui::dynamic(move |_| {
                let seen = seen.clone();
                seen.borrow_mut().push(try_use_window().is_some());
                mara_ui::show(
                    || true,
                    move |_| {
                        seen.borrow_mut().push(try_use_window().is_some());
                        column()
                    },
                )
            })
        });
        assert_eq!(*known.borrow(), [true, true]);
        assert!(try_use_window().is_none());
    }

    #[test]
    fn titlebar_helpers_report_laid_out_regions() {
        let config = UiConfig {
            size: Size::new(800.0, 500.0),
            system_fonts: false,
            ..UiConfig::default()
        };
        let mut host = WindowHost::new(WindowId(2), config, Opening::default(), |_cx| {
            column().full().child(titlebar_drag(
                row()
                    .height(36.0)
                    .width(800.0)
                    .child(row().grow(1.0))
                    .child(titlebar_interactive(row().width(46.0).height(36.0)))
                    .child(titlebar_maximize(row().width(46.0).height(36.0)))
                    .child(titlebar_interactive(row().width(46.0).height(36.0))),
            ))
        });
        let _ = host.frame(Instant::now());
        let requests = host.take_requests();
        let regions = requests
            .into_iter()
            .find_map(|r| match r {
                HostRequest::SetTitlebar(regions) => Some(regions),
                _ => None,
            })
            .expect("expected SetTitlebar request");
        assert_eq!(regions.drag, vec![Rect::new(0.0, 0.0, 800.0, 36.0)]);
        assert_eq!(
            regions.maximize_button,
            Some(Rect::new(708.0, 0.0, 46.0, 36.0))
        );
        assert_eq!(regions.interactive.len(), 2);
        assert_eq!(regions.interactive[0].origin(), Point::new(662.0, 0.0));
        assert_eq!(regions.interactive[1].origin(), Point::new(754.0, 0.0));

        // Unchanged layout does not re-emit SetTitlebar.
        let _ = host.frame(Instant::now());
        assert!(
            !host
                .take_requests()
                .iter()
                .any(|r| matches!(r, HostRequest::SetTitlebar(_)))
        );
    }

    #[test]
    fn titlebar_removal_clears_regions_without_redundant_resets() {
        let shown_slot = Rc::new(Cell::new(None));
        let capture = shown_slot.clone();
        let config = UiConfig {
            size: Size::new(800.0, 500.0),
            system_fonts: false,
            ..UiConfig::default()
        };
        let mut host = WindowHost::new(WindowId(4), config, Opening::default(), move |cx| {
            let shown = cx.signal(true);
            capture.set(Some(shown));
            column().full().child(mara_ui::show(shown, |_| {
                titlebar_drag(
                    row()
                        .height(36.0)
                        .width(800.0)
                        .child(row().grow(1.0))
                        .child(titlebar_interactive(row().width(46.0).height(36.0)))
                        .child(titlebar_maximize(row().width(46.0).height(36.0))),
                )
            }))
        });
        let shown = shown_slot.get().expect("shown signal");

        // First frame reports non-empty titlebar regions.
        let _ = host.frame(Instant::now());
        let first = host
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                HostRequest::SetTitlebar(regions) => Some(regions),
                _ => None,
            })
            .expect("expected initial SetTitlebar");
        assert!(!first.drag.is_empty());
        assert!(!first.interactive.is_empty());
        assert!(first.maximize_button.is_some());

        // Removing the titlebar clears drag, interactive, and maximize regions.
        shown.set(false);
        let _ = host.frame(Instant::now());
        let cleared = host
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                HostRequest::SetTitlebar(regions) => Some(regions),
                _ => None,
            })
            .expect("expected clearing SetTitlebar");
        assert_eq!(cleared, TitlebarRegions::default());

        // Staying without a titlebar emits no redundant host call.
        let _ = host.frame(Instant::now());
        assert!(
            !host
                .take_requests()
                .iter()
                .any(|r| matches!(r, HostRequest::SetTitlebar(_)))
        );

        // Restoring the titlebar reports its regions again.
        shown.set(true);
        let _ = host.frame(Instant::now());
        let restored = host
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                HostRequest::SetTitlebar(regions) => Some(regions),
                _ => None,
            })
            .expect("expected restored SetTitlebar");
        assert_eq!(restored, first);
    }

    #[test]
    fn on_close_requested_guards_close_and_cleans_up() {
        let state_slot = Rc::new(Cell::new(None));
        let capture = state_slot.clone();
        let win_slot = Rc::new(RefCell::new(None));
        let win_capture = win_slot.clone();
        let calls = Rc::new(Cell::new(0u32));
        let calls_a = calls.clone();
        let calls_b = calls.clone();
        let config = UiConfig {
            size: Size::new(400.0, 200.0),
            system_fonts: false,
            ..UiConfig::default()
        };
        let mut host = WindowHost::new(WindowId(5), config, Opening::default(), move |cx| {
            let dirty = cx.signal(true);
            let prompt = cx.signal(false);
            let editing = cx.signal(true);
            capture.set(Some((dirty, prompt, editing)));
            let win = use_window();
            win_capture.replace(Some(win.clone()));
            win.on_close_requested(move || {
                calls_a.set(calls_a.get() + 1);
                if dirty.get_untracked() {
                    prompt.set(true);
                    CloseDecision::Prevent
                } else {
                    CloseDecision::Allow
                }
            });
            column()
                .full()
                .child(mara_ui::show(prompt, |_| row().test_id("unsaved-prompt")))
                .child(mara_ui::show(editing, move |_| {
                    let calls_b = calls_b.clone();
                    use_window().on_close_requested(move || {
                        calls_b.set(calls_b.get() + 1);
                        CloseDecision::Prevent
                    });
                    row()
                }))
        });
        let (dirty, prompt, editing) = state_slot.get().expect("signals");
        let win = win_slot.borrow().clone().expect("window handle");

        // Both handlers run; dirty prevents closing and opens the prompt.
        let res = host.handle(WindowEvent::CloseRequested);
        assert!(res.prevent_close);
        assert!(res.handled);
        assert!(res.redraw);
        assert_eq!(calls.get(), 2);
        assert!(prompt.get_untracked());

        // Clearing dirty still keeps the window open while the scoped handler is mounted.
        dirty.set(false);
        let res = host.handle(WindowEvent::CloseRequested);
        assert!(res.prevent_close);
        assert_eq!(calls.get(), 4);

        // Unmounting the scoped branch removes its close handler.
        editing.set(false);
        let _ = host.frame(Instant::now());
        let res = host.handle(WindowEvent::CloseRequested);
        assert!(!res.prevent_close);
        assert_eq!(calls.get(), 5);

        // Programmatic close always queues HostRequest::Close even if a guard prevents close.
        dirty.set(true);
        win.close();
        assert!(host.take_requests().contains(&HostRequest::Close));
    }

    #[test]
    fn desk_window_handle_syncs_and_click_region_reports_bounds() {
        let seen = Rc::new(RefCell::new(None));
        let capture = seen.clone();
        let config = UiConfig {
            size: Size::new(400.0, 200.0),
            system_fonts: false,
            ..UiConfig::default()
        };
        let mut host = WindowHost::new(WindowId(3), config, Opening::default(), move |_cx| {
            let win = use_window();
            capture.replace(Some(win));
            column()
                .full()
                .padding(16.0)
                .child(click_region(row().width(120.0).height(40.0)))
        });
        let win = seen.borrow().clone().expect("window handle");
        let _ = host.frame(Instant::now());
        let reqs = host.take_requests();
        assert!(
            reqs.contains(&HostRequest::SetClickThrough(ClickThrough::Regions(vec![
                Rect::new(16.0, 16.0, 120.0, 40.0)
            ]))),
            "expected click region request, got {reqs:?}"
        );

        let caps = WindowCapabilities {
            click_through_all: mara_types::Support::Supported,
            ..WindowCapabilities::default()
        };
        host.handle(WindowEvent::Capabilities(Box::new(caps)));
        assert_eq!(win.capabilities().get_untracked(), caps);

        win.set_focus_policy(FocusPolicy::Never);
        win.set_show_in_taskbar(false);
        win.set_layer(WindowLayer::Desktop);
        win.set_edge_reserve(Some(EdgeReserve::top(36.0)));
        win.place_on_monitor(MonitorPlacement::new(Anchor::BottomRight).offset(8.0, 12.0));
        let _ = win.monitors();
        let reqs = host.take_requests();
        assert!(reqs.contains(&HostRequest::SetFocusPolicy(FocusPolicy::Never)));
        assert!(reqs.contains(&HostRequest::SetShowInTaskbar(false)));
        assert!(reqs.contains(&HostRequest::SetLayer(WindowLayer::Desktop)));
        assert!(reqs.contains(&HostRequest::SetEdgeReserve(Some(EdgeReserve::top(36.0)))));
        assert!(reqs.contains(&HostRequest::RefreshMonitors));
        assert!(reqs.contains(&HostRequest::PlaceOnMonitor(
            MonitorPlacement::new(Anchor::BottomRight).offset(8.0, 12.0)
        )));
    }
}
