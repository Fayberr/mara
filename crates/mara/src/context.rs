//! Window state signals, native window actions, and frameless title bar helpers.

use mara_platform::{WindowId, WindowOptions};
use mara_reactive::{Scope, Signal, on_cleanup};
use mara_scene::host::{
    EventResult, Frame, HostRequest, PopupContent, TitlebarRegions, Wakeup, WindowContent,
};
use mara_types::{Attention, ColorScheme, SharedStr, Size, WindowBounds, WindowEvent};
use mara_ui::{Element, IntoElement, Styled, Ui, UiConfig, row};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static NEXT_MARKER: AtomicU64 = AtomicU64::new(1);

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
    size: Signal<Size>,
    scale_factor: Signal<f32>,
    focused: Signal<bool>,
    maximized: Signal<bool>,
    occluded: Signal<bool>,
    bounds: Signal<WindowBounds>,
    color_scheme: Signal<ColorScheme>,
    requests: RefCell<Vec<HostRequest>>,
    titlebar: RefCell<TitlebarRegistry>,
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
            size: cx.signal(size),
            scale_factor: cx.signal(scale),
            focused: cx.signal(true),
            maximized: cx.signal(opening.maximized),
            occluded: cx.signal(false),
            bounds: cx.signal(WindowBounds {
                position: opening.position,
                size,
            }),
            color_scheme: cx.signal(initial_scheme),
            requests: RefCell::new(Vec::new()),
            titlebar: RefCell::new(TitlebarRegistry::default()),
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

    /// Whether the window is completely hidden behind other windows.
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

    /// Requests closing the window.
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

/// Facade `WindowContent` wrapper that feeds [`WindowHandle`] signals and tracks
/// laid-out title bar regions automatically.
pub(crate) struct WindowHost {
    ui: Ui,
    handle: WindowHandle,
    #[cfg_attr(not(feature = "headless"), allow(dead_code))]
    title: SharedStr,
    last_titlebar: Option<TitlebarRegions>,
    #[cfg(feature = "dev")]
    dev: crate::dev::WindowDev,
    #[cfg(all(feature = "headless", feature = "dev"))]
    dev_seen: (u64, u64),
}

impl WindowHost {
    pub(crate) fn new<E, F>(id: WindowId, config: UiConfig, opening: Opening, view: F) -> Self
    where
        E: IntoElement + 'static,
        F: FnOnce(Scope) -> E + 'static,
    {
        Self::new_with_options(id, SharedStr::from(""), config, opening, None, view)
    }

    pub(crate) fn new_with_options<E, F>(
        id: WindowId,
        title: SharedStr,
        config: UiConfig,
        opening: Opening,
        scheme_override: Option<ColorScheme>,
        view: F,
    ) -> Self
    where
        E: IntoElement + 'static,
        F: FnOnce(Scope) -> E + 'static,
    {
        let initial_size = config.size;
        let initial_scale = config.scale;
        let slot: RefCell<Option<WindowHandle>> = RefCell::new(None);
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
                slot.replace(Some(handle.clone()));
                let _guard = push_window(handle);
                #[cfg(feature = "dev")]
                crate::dev::attach_overlay(cx);
                view(cx)
            },
            config,
        );
        let handle = slot.into_inner().expect("Ui::new mounted root view");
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
            WindowEvent::Occluded(occluded) => {
                state.occluded.set(*occluded);
            }
            WindowEvent::Bounds(bounds) => {
                state.bounds.set(*bounds);
            }
            WindowEvent::ColorSchemeChanged(scheme) => {
                state.color_scheme.set(*scheme);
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
        if self.handle.state.titlebar.borrow().is_empty() {
            return;
        }
        let mut next = self.handle.state.titlebar.borrow().compute(&self.ui);
        let zoom = self.ui.zoom();
        if let Some(regions) = &mut next {
            let scale = |r: &mut mara_types::Rect| {
                *r = mara_types::Rect::new(r.x * zoom, r.y * zoom, r.width * zoom, r.height * zoom);
            };
            regions.drag.iter_mut().for_each(scale);
            regions.interactive.iter_mut().for_each(scale);
            regions.maximize_button.iter_mut().for_each(scale);
        }
        if next.is_some() && next != self.last_titlebar {
            if let Some(regions) = &next {
                out.push(HostRequest::SetTitlebar(regions.clone()));
            }
            self.last_titlebar = next;
        }
    }
}

impl WindowContent for WindowHost {
    fn handle(&mut self, event: WindowEvent) -> EventResult {
        let _guard = push_window(self.handle.clone());
        self.sync_event_signals(&event);
        #[cfg(feature = "dev")]
        self.dev.event(&event);
        let result = self.ui.handle(event);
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
        self.ui.frame(now)
    }

    #[cfg(feature = "webview")]
    fn native_views(&self) -> Vec<mara_scene::host::native::MountedView> {
        self.ui.native_views()
    }

    fn next_wakeup(&self) -> Wakeup {
        self.ui.next_wakeup()
    }

    fn take_requests(&mut self) -> Vec<HostRequest> {
        let mut out = self.ui.take_requests();
        self.flush_titlebar(&mut out);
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
    use mara_types::{Point, Rect};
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
        assert!(win.occluded().get_untracked());
        assert_eq!(win.bounds().get_untracked(), placed);
        assert_eq!(win.color_scheme().get_untracked(), ColorScheme::Dark);

        win.minimize();
        win.toggle_maximize();
        win.set_title("Renamed");
        win.drag();
        win.close();
        win.bring_to_front();
        win.request_attention(Attention::Urgent);
        let requests = host.take_requests();
        assert!(requests.contains(&HostRequest::Minimize));
        assert!(requests.contains(&HostRequest::ToggleMaximize));
        assert!(requests.contains(&HostRequest::SetTitle("Renamed".into())));
        assert!(requests.contains(&HostRequest::DragWindow));
        assert!(requests.contains(&HostRequest::Close));
        assert!(requests.contains(&HostRequest::BringToFront));
        assert!(requests.contains(&HostRequest::RequestAttention(Attention::Urgent)));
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
}
