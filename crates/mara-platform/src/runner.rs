use crate::after_present::{AfterPresentCallback, PresentObserver};
#[cfg(not(windows))]
use crate::events::map_resize_edge;
use crate::events::{
    EventTranslator, map_ime_event, map_key_event, map_modifiers, map_theme, rescaled_size,
};
use crate::managed_window::ManagedWindow;
use crate::options::{Decorations, PlatformError, WindowId, WindowOptions, validate_render_mode};
use crate::popup::Popups;
use crate::prefs::Readable;
use crate::presenter::Surfaces;
use crate::scheduler::{LoopWait, WindowScheduler, combine_wait};
#[cfg(not(windows))]
use crate::titlebar::{
    CSD_RESIZE_BORDER, DoubleClickTracker, TitlebarHit, hit_test_resize_edge, hit_test_titlebar,
};
use mara_scene::Cursor;
#[cfg(not(windows))]
use mara_scene::host::TitlebarRegions;
use mara_scene::host::{Wakeup, WindowContent};
#[cfg(windows)]
use mara_types::ColorScheme;
use mara_types::{PointerEventKind, WindowEvent};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
#[cfg(not(windows))]
use winit::event::{ElementState, MouseButton};
use winit::event::{StartCause, WindowEvent as WinitEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Icon, WindowAttributes, WindowId as WinitWindowId, WindowLevel};

static NEXT_WINDOW_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(windows)]
thread_local! {
    static CURRENT_HWND: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
}

#[cfg(windows)]
struct HwndGuard(Option<isize>);

#[cfg(windows)]
impl Drop for HwndGuard {
    fn drop(&mut self) {
        CURRENT_HWND.with(|slot| slot.set(self.0));
    }
}

/// Returns the native `HWND` of the window currently being mounted on this thread.
#[cfg(windows)]
#[doc(hidden)]
pub fn current_window_hwnd() -> Option<isize> {
    CURRENT_HWND.with(std::cell::Cell::get)
}

#[cfg(windows)]
fn extract_hwnd(window: &winit::window::Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    window.window_handle().ok().and_then(|h| match h.as_raw() {
        RawWindowHandle::Win32(raw) => Some(raw.hwnd.get()),
        _ => None,
    })
}

fn allocate_window_id() -> WindowId {
    WindowId(NEXT_WINDOW_ID.fetch_add(1, Ordering::Relaxed))
}

type LocalWindowFactory = Box<dyn FnOnce(WindowId, RunnerHandle) -> Box<dyn WindowContent>>;
type SendWindowFactory = Box<dyn FnOnce(WindowId) -> Box<dyn WindowContent> + Send>;

/// One window specification passed to [`run_many`].
pub type WindowSpec = (WindowOptions, LocalWindowFactory);

struct PendingLocalOpen {
    id: WindowId,
    options: WindowOptions,
    after_present: Option<AfterPresentCallback>,
    make_content: LocalWindowFactory,
}

pub(crate) enum LoopMessage {
    /// Wakes the UI thread and polls every window (reactive waker is per UI thread).
    WakeAll,
    FlushLocal,
    OpenSend {
        id: WindowId,
        options: WindowOptions,
        make_content: SendWindowFactory,
    },
    RequestRedraw(WindowId),
    Close(WindowId),
    #[cfg(windows)]
    DataDrop {
        id: WindowId,
        event: mara_types::DataDropEvent,
    },
    #[cfg(any(windows, feature = "access"))]
    Access(crate::access::AccessEvent),
    /// A system setting as the desktop portal reports it.
    #[cfg(target_os = "linux")]
    Setting(WindowEvent),
}

#[cfg(any(windows, feature = "access"))]
impl From<crate::access::AccessEvent> for LoopMessage {
    fn from(event: crate::access::AccessEvent) -> Self {
        LoopMessage::Access(event)
    }
}

/// Thread-safe handle to the running event loop.
///
/// Use [`PlatformHandle::open_window`] from any thread to open additional windows
/// with a `Send` content factory, or [`RunnerHandle::open_window`] on the UI thread
/// for `!Send` content.
#[derive(Clone)]
pub struct PlatformHandle {
    proxy: EventLoopProxy<LoopMessage>,
    pending_send_opens: Arc<AtomicUsize>,
}

impl std::fmt::Debug for PlatformHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlatformHandle").finish_non_exhaustive()
    }
}

impl PlatformHandle {
    /// Wakes the event loop so pending work runs on the main thread.
    pub fn wake(&self) -> Result<(), PlatformError> {
        self.proxy
            .send_event(LoopMessage::FlushLocal)
            .map_err(|_| PlatformError::Closed)
    }

    /// Requests opening a new window from any thread.
    pub fn open_window<F>(
        &self,
        options: WindowOptions,
        make_content: F,
    ) -> Result<WindowId, PlatformError>
    where
        F: FnOnce(WindowId) -> Box<dyn WindowContent> + Send + 'static,
    {
        validate_render_mode(options.render_mode)?;
        let id = allocate_window_id();
        self.pending_send_opens.fetch_add(1, Ordering::AcqRel);
        if self
            .proxy
            .send_event(LoopMessage::OpenSend {
                id,
                options,
                make_content: Box::new(make_content),
            })
            .is_err()
        {
            self.pending_send_opens.fetch_sub(1, Ordering::AcqRel);
            return Err(PlatformError::Closed);
        }
        Ok(id)
    }

    /// Requests a redraw for an existing window.
    pub fn request_redraw(&self, id: WindowId) -> Result<(), PlatformError> {
        self.proxy
            .send_event(LoopMessage::RequestRedraw(id))
            .map_err(|_| PlatformError::Closed)
    }

    /// Requests closing an existing window.
    pub fn close_window(&self, id: WindowId) -> Result<(), PlatformError> {
        self.proxy
            .send_event(LoopMessage::Close(id))
            .map_err(|_| PlatformError::Closed)
    }
}

/// Main-thread handle passed to window factories so UI code can open further windows
/// (including `!Send` `WindowContent` such as `mara-ui`).
#[derive(Clone)]
pub struct RunnerHandle {
    proxy: EventLoopProxy<LoopMessage>,
    local_opens: Rc<RefCell<VecDeque<PendingLocalOpen>>>,
    pending_send_opens: Arc<AtomicUsize>,
}

impl std::fmt::Debug for RunnerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunnerHandle").finish_non_exhaustive()
    }
}

impl RunnerHandle {
    /// Returns a `Send + Sync` handle for waking or opening windows from background threads.
    pub fn thread_handle(&self) -> PlatformHandle {
        PlatformHandle {
            proxy: self.proxy.clone(),
            pending_send_opens: Arc::clone(&self.pending_send_opens),
        }
    }

    /// Queues a new window to be opened by the event loop on the main thread.
    pub fn open_window<F>(
        &self,
        options: WindowOptions,
        make_content: F,
    ) -> Result<WindowId, PlatformError>
    where
        F: FnOnce(WindowId) -> Box<dyn WindowContent> + 'static,
    {
        self.open_window_with_after_present(options, None, make_content)
    }

    /// Queues a window with the facade's optional UI-thread present callback.
    #[doc(hidden)]
    pub fn open_window_with_after_present<F>(
        &self,
        options: WindowOptions,
        after_present: Option<AfterPresentCallback>,
        make_content: F,
    ) -> Result<WindowId, PlatformError>
    where
        F: FnOnce(WindowId) -> Box<dyn WindowContent> + 'static,
    {
        validate_render_mode(options.render_mode)?;
        let id = allocate_window_id();
        self.local_opens.borrow_mut().push_back(PendingLocalOpen {
            id,
            options,
            after_present,
            make_content: Box::new(move |wid, _handle| make_content(wid)),
        });
        let _ = self.proxy.send_event(LoopMessage::FlushLocal);
        Ok(id)
    }

    /// Requests closing an existing window.
    pub fn close_window(&self, id: WindowId) -> Result<(), PlatformError> {
        self.proxy
            .send_event(LoopMessage::Close(id))
            .map_err(|_| PlatformError::Closed)
    }
}

struct App {
    runner_handle: RunnerHandle,
    surfaces: Surfaces,
    initial_opens: VecDeque<PendingLocalOpen>,
    windows: HashMap<WinitWindowId, ManagedWindow>,
    id_map: HashMap<WindowId, WinitWindowId>,
    clipboard: Option<arboard::Clipboard>,
    waker_queued: Arc<AtomicBool>,
    ui_waker: Arc<dyn Fn() + Send + Sync>,
    first_error: Option<PlatformError>,
    exit_when_empty: bool,
    popups: Popups,
    /// Pointers made from pictures.
    pictures: crate::cursor::Pictures,
    /// The settings as last read, to tell windows only what changed.
    settings: Readable,
    /// What the desktop portal said, for windows that open later.
    reported: Vec<WindowEvent>,
}

impl App {
    fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        open: PendingLocalOpen,
    ) -> Result<(), PlatformError> {
        let PendingLocalOpen {
            id,
            options,
            after_present,
            make_content,
        } = open;
        validate_render_mode(options.render_mode)?;

        let mut attrs = WindowAttributes::default()
            .with_title(options.title.to_string())
            .with_inner_size(LogicalSize::new(options.size.width, options.size.height))
            .with_resizable(options.resizable)
            .with_transparent(options.transparent)
            .with_maximized(options.maximized)
            // Stay hidden until the first frame is presented to eliminate blank/white flashes.
            .with_visible(false);

        // Hidden test-harness switch or explicit FocusPolicy::Never: show without stealing focus.
        if options.focus_policy == mara_types::FocusPolicy::Never
            || std::env::var_os("MARA_NO_ACTIVATE").is_some_and(|v| v == "1")
        {
            attrs = attrs.with_active(false);
        }
        #[cfg(windows)]
        if !options.show_in_taskbar {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_skip_taskbar(true);
        }

        // On Windows custom frames keep native WS_CAPTION | WS_THICKFRAME styles and remove the
        // chrome in WM_NCCALCSIZE so shadows, rounded corners, and Aero Snap continue to work.
        #[cfg(windows)]
        let winit_decorations = true;
        #[cfg(not(windows))]
        let winit_decorations = options.decorations == Decorations::System;
        attrs = attrs.with_decorations(winit_decorations);

        if let Some(min) = options.min_size {
            attrs = attrs.with_min_inner_size(LogicalSize::new(min.width, min.height));
        }
        if let Some(max) = options.max_size {
            attrs = attrs.with_max_inner_size(LogicalSize::new(max.width, max.height));
        }
        if let Some(pos) = options.position {
            attrs = attrs.with_position(LogicalPosition::new(pos.x, pos.y));
        }
        let restore = options.screen_position.and_then(|at| {
            let screens = event_loop
                .available_monitors()
                .map(|m| crate::front::Screen {
                    x: m.position().x,
                    y: m.position().y,
                    width: m.size().width,
                    height: m.size().height,
                    scale: m.scale_factor(),
                });
            crate::front::reachable(at, options.size.width, screens)
        });
        if let Some(at) = restore {
            attrs = attrs.with_position(at);
        }
        let effective_layer = options.effective_layer();
        if effective_layer == mara_types::WindowLayer::AlwaysOnTop {
            attrs = attrs.with_window_level(WindowLevel::AlwaysOnTop);
        }
        let has_desk = options.has_desk_settings();
        let initial_click_through = options.click_through.clone();
        let initial_focus_policy = options.focus_policy;
        let initial_show_in_taskbar = options.show_in_taskbar;
        let initial_edge_reserve = options.edge_reserve;
        let initial_monitor_placement = options.monitor_placement.clone();

        if let Some(icon) = options.icon {
            let winit_icon = Icon::from_rgba(icon.rgba, icon.width, icon.height)
                .map_err(|e| PlatformError::Window(e.to_string()))?;
            attrs = attrs.with_window_icon(Some(winit_icon));
        }
        #[cfg(feature = "dev")]
        let attrs = crate::dev::place(attrs, id);

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| PlatformError::Window(e.to_string()))?,
        );

        #[cfg(any(windows, feature = "access"))]
        let access = crate::access::AccessBridge::new(
            &window,
            self.runner_handle.proxy.clone(),
            options.title.to_string(),
        );

        #[cfg(feature = "dev")]
        crate::dev::created(id, &window);

        #[cfg(windows)]
        let win32_state = crate::win32::attach(
            &window,
            options.decorations == Decorations::Custom,
            options.resizable,
            options.maximized,
            window
                .theme()
                .map_or(true, |t| t == winit::window::Theme::Dark),
        );

        let presenter = self.surfaces.presenter(&window, options.render_mode)?;

        #[cfg(windows)]
        let _hwnd_guard = {
            let next = extract_hwnd(&window);
            let prev = CURRENT_HWND.with(|slot| slot.replace(next));
            HwndGuard(prev)
        };
        let mut content = make_content(id, self.runner_handle.clone());
        #[cfg(windows)]
        drop(_hwnd_guard);
        content.set_waker(Arc::clone(&self.ui_waker));

        let scale = window.scale_factor();
        let refresh_mhz = window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz());
        let winit_id = window.id();
        let maximized = window.is_maximized();
        let fullscreen = window.fullscreen().is_some();
        #[cfg(windows)]
        let drop_target = crate::drag::win32_target::attach(
            &window,
            &window,
            id,
            self.runner_handle.proxy.clone(),
        );

        let backend = crate::desk::detect_backend(&window);
        let capabilities = crate::desk::capabilities_for(backend);

        let mut managed = ManagedWindow {
            #[cfg(all(windows, feature = "native-view"))]
            native_views: crate::native_view::NativeViews::new(self.ui_waker.clone()),
            id,
            window,
            content,
            presenter,
            translator: EventTranslator::new(scale),
            scheduler: WindowScheduler::new(WindowScheduler::refresh_interval_from_mhz(
                refresh_mhz,
            )),
            after_present: after_present.map(|callback| PresentObserver::new(id, callback)),
            #[cfg(not(windows))]
            decorations: options.decorations,
            #[cfg(not(windows))]
            resizable: options.resizable,
            maximized,
            fullscreen,
            last_window_fullscreen: fullscreen,
            ime_allowed: false,
            #[cfg(windows)]
            waker: self.ui_waker.clone(),
            #[cfg(windows)]
            keyboard_asked: false,
            #[cfg(windows)]
            screen_keyboard: None,
            cursor: Cursor::default(),
            cursor_due: false,
            cursor_visible: true,
            cursor_inside: false,
            csd_override_cursor: None,
            #[cfg(not(windows))]
            titlebar: TitlebarRegions::default(),
            #[cfg(not(windows))]
            double_click: DoubleClickTracker::default(),
            report_size: false,
            dragging_files: false,
            pending_drag: None,
            close_requested: false,
            shown: false,
            wants_attention: false,
            bounds: None,
            restore,
            #[cfg(any(windows, feature = "access"))]
            access,
            #[cfg(windows)]
            win32_state,
            #[cfg(windows)]
            _drop_target: drop_target,
            backend,
            capabilities,
            #[cfg(feature = "gpu")]
            on_card: false,
            #[cfg(feature = "3d")]
            card_settled: false,
            desk_focus_policy: mara_types::FocusPolicy::Normal,
            desk_show_in_taskbar: true,
            desk_layer: mara_types::WindowLayer::Normal,
            desk_edge_reserve: None,
            desk_last_monitors: None,
            desk_monitor_bounds: None,
            desk_watching_monitors: has_desk,
            #[cfg(all(unix, not(target_os = "macos")))]
            x11_desk: None,
        };

        #[cfg(windows)]
        managed.access.bind_content(managed.content.as_mut());

        managed.send_initial_capabilities();
        if has_desk {
            if let Some(placement) = &initial_monitor_placement {
                managed.apply_monitor_placement(placement);
            } else {
                managed.emit_monitors_if_changed(true);
            }
            if initial_focus_policy != mara_types::FocusPolicy::Normal {
                managed.apply_focus_policy(initial_focus_policy);
            }
            if !initial_show_in_taskbar {
                managed.apply_show_in_taskbar(false);
            }
            if effective_layer != mara_types::WindowLayer::Normal {
                managed.apply_layer(effective_layer);
            }
            if let Some(reserve) = initial_edge_reserve {
                managed.apply_edge_reserve(Some(reserve));
            }
            if initial_click_through != mara_types::ClickThrough::Normal {
                managed.apply_click_through(&initial_click_through);
            }
        }

        // Inform content of the initial logical size and scale factor before its first frame.
        let initial_phys = managed.window.inner_size();
        let logical = managed.translator.to_logical_size(initial_phys);
        let _ = managed
            .content
            .handle(WindowEvent::ScaleFactorChanged(scale as f32));
        if initial_phys.width > 0 && initial_phys.height > 0 {
            managed
                .scheduler
                .resized((initial_phys.width, initial_phys.height), false);
            let _ = managed.content.handle(WindowEvent::Resized(logical));
        }
        let initial_scheme = managed
            .window
            .theme()
            .map(map_theme)
            .or_else(crate::system::system_color_scheme);
        if let Some(scheme) = initial_scheme {
            #[cfg(windows)]
            if let Some(state) = &managed.win32_state {
                state.set_dark_mode(scheme == ColorScheme::Dark);
            }
            let _ = managed
                .content
                .handle(WindowEvent::ColorSchemeChanged(scheme));
        }
        managed.apply_requests(&mut self.clipboard);

        // Draw and present the first frame before showing the window.
        let now = Instant::now();
        managed.render_and_present(now, &mut self.clipboard, &mut self.popups);

        for event in &self.reported {
            if managed.content.handle(event.clone()).redraw {
                managed.scheduler.needs_redraw = true;
            }
        }
        self.id_map.insert(id, winit_id);
        self.windows.insert(winit_id, managed);
        Ok(())
    }

    /// Tells every window about a changed system setting.
    fn tell(&mut self, event: WindowEvent) {
        for w in self.windows.values_mut() {
            #[cfg(windows)]
            if let (Some(state), WindowEvent::ColorSchemeChanged(scheme)) = (&w.win32_state, &event)
            {
                state.set_dark_mode(*scheme == ColorScheme::Dark);
            }
            if w.content.handle(event.clone()).redraw {
                w.scheduler.needs_redraw = true;
            }
            w.apply_requests(&mut self.clipboard);
        }
    }

    /// Reads the settings again and passes on what changed.
    fn reread_settings(&mut self) {
        let now = Readable::now();
        for event in std::mem::replace(&mut self.settings, now).changes(now) {
            self.tell(event);
        }
    }

    fn flush_local_opens(&mut self, event_loop: &ActiveEventLoop) {
        // Pop one at a time so remaining opens stay visible if a callback checks empty exit.
        loop {
            let Some(open) = self.runner_handle.local_opens.borrow_mut().pop_front() else {
                break;
            };
            if let Err(err) = self.create_window(event_loop, open)
                && self.first_error.is_none()
            {
                self.first_error = Some(err);
                event_loop.exit();
                return;
            }
        }
    }

    fn remove_closed_windows(&mut self, event_loop: &ActiveEventLoop) {
        let closed: Vec<WinitWindowId> = self
            .windows
            .iter()
            .filter(|(_, w)| w.close_requested)
            .map(|(id, _)| *id)
            .collect();
        for winit_id in closed {
            // Before the owner: Windows destroys owned windows along with it.
            self.popups.remove_owner(winit_id);
            if let Some(w) = self.windows.remove(&winit_id) {
                self.id_map.remove(&w.id);
            }
        }
        if should_exit_when_empty(
            self.exit_when_empty,
            self.windows.len(),
            self.initial_opens.len(),
            self.runner_handle.local_opens.borrow().len(),
            self.runner_handle
                .pending_send_opens
                .load(Ordering::Acquire),
        ) {
            event_loop.exit();
        }
    }

    fn update_control_flow(&self, event_loop: &ActiveEventLoop, now: Instant) {
        let wait = combine_wait(self.windows.values().map(|w| &w.scheduler), now);
        match wait {
            LoopWait::Wait => event_loop.set_control_flow(ControlFlow::Wait),
            LoopWait::WaitUntil(t) => event_loop.set_control_flow(ControlFlow::WaitUntil(t)),
        }
    }
}

impl ApplicationHandler<LoopMessage> for App {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, _cause: StartCause) {
        for w in self.windows.values_mut() {
            w.scheduler.drew_this_turn = false;
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        let _callback = crate::access_win::InCallback::enter();
        while let Some(open) = self.initial_opens.pop_front() {
            if let Err(err) = self.create_window(event_loop, open) {
                self.first_error = Some(err);
                event_loop.exit();
                return;
            }
        }
        self.flush_local_opens(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: LoopMessage) {
        #[cfg(windows)]
        let _callback = crate::access_win::InCallback::enter();
        match event {
            #[cfg(target_os = "linux")]
            LoopMessage::Setting(event) => {
                let kind = std::mem::discriminant(&event);
                self.reported.retain(|e| std::mem::discriminant(e) != kind);
                self.reported.push(event.clone());
                self.tell(event);
            }
            LoopMessage::WakeAll => {
                self.waker_queued.store(false, Ordering::Release);
                for w in self.windows.values_mut() {
                    w.scheduler.wakeup = w.content.next_wakeup();
                    // Pending work is drawn at the display's pace, so that
                    // producers pushing faster than that, such as video
                    // decoders, cost no extra frames.
                    if w.scheduler.wakeup != Wakeup::NextFrame {
                        w.scheduler.needs_redraw = true;
                    }
                }
            }
            LoopMessage::FlushLocal => {
                self.flush_local_opens(event_loop);
            }
            LoopMessage::OpenSend {
                id,
                options,
                make_content,
            } => {
                self.runner_handle
                    .pending_send_opens
                    .fetch_sub(1, Ordering::AcqRel);
                let open = PendingLocalOpen {
                    id,
                    options,
                    after_present: None,
                    make_content: Box::new(move |wid, _handle| make_content(wid)),
                };
                if let Err(err) = self.create_window(event_loop, open)
                    && self.first_error.is_none()
                {
                    self.first_error = Some(err);
                    event_loop.exit();
                }
            }
            LoopMessage::RequestRedraw(id) => {
                if let Some(wid) = self.id_map.get(&id).copied()
                    && let Some(w) = self.windows.get_mut(&wid)
                {
                    w.scheduler.needs_redraw = true;
                }
            }
            LoopMessage::Close(id) => {
                if let Some(wid) = self.id_map.get(&id).copied()
                    && let Some(w) = self.windows.get_mut(&wid)
                {
                    w.close_requested = true;
                }
                self.remove_closed_windows(event_loop);
            }
            #[cfg(windows)]
            LoopMessage::DataDrop { id, event } => {
                if let Some(&wid) = self.id_map.get(&id)
                    && let Some(w) = self.windows.get_mut(&wid)
                {
                    let res = w.content.handle(WindowEvent::DataDrop(event));
                    if res.redraw {
                        w.scheduler.needs_redraw = true;
                    }
                    w.apply_requests(&mut self.clipboard);
                }
            }
            #[cfg(any(windows, feature = "access"))]
            LoopMessage::Access(ev) => {
                if let Some(w) = self.windows.get_mut(&ev.window_id) {
                    let scale = w.window.scale_factor();
                    if w.access
                        .handle_event(ev.window_event, w.content.as_mut(), scale)
                    {
                        w.scheduler.needs_redraw = true;
                        w.apply_requests(&mut self.clipboard);
                    }
                } else if let Some(owner) = self.popups.owner_of(ev.window_id)
                    && let Some(w) = self.windows.get_mut(&owner)
                {
                    self.popups
                        .access_event(ev.window_id, w, ev.window_event, &mut self.clipboard);
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WinitWindowId,
        event: WinitEvent,
    ) {
        #[cfg(windows)]
        let _callback = crate::access_win::InCallback::enter();
        if let Some(owner) = self.popups.owner_of(window_id) {
            if let Some(w) = self.windows.get_mut(&owner) {
                self.popups
                    .window_event(window_id, w, event, &mut self.clipboard);
            }
            return;
        }
        let Some(w) = self.windows.get_mut(&window_id) else {
            return;
        };

        #[cfg(any(windows, feature = "access"))]
        w.access.process_event(&w.window, &event);

        #[cfg(windows)]
        if let Some(pointer) = w
            .win32_state
            .as_ref()
            .and_then(|state| state.take_caption_pointer())
        {
            match pointer {
                crate::win32::CaptionPointer::Move(point) => {
                    w.translator.cursor_position = point;
                    w.scheduler.queue_move(point);
                }
                crate::win32::CaptionPointer::Leave => {
                    w.scheduler.take_pending_move();
                    w.cursor_inside = false;
                    let event = w
                        .translator
                        .pointer_event(PointerEventKind::Leave, w.translator.cursor_position);
                    w.scheduler.needs_redraw |=
                        w.content.handle(WindowEvent::Pointer(event)).redraw;
                    w.apply_requests(&mut self.clipboard);
                }
            }
        }

        // A queued move belongs to the geometry and input state preceding the
        // next event. Touch handles the X11 mouse echo before flushing.
        if !matches!(
            event,
            WinitEvent::CursorMoved { .. } | WinitEvent::Touch(_) | WinitEvent::RedrawRequested
        ) && w.flush_pending_move()
        {
            w.apply_requests(&mut self.clipboard);
            w.scheduler.wakeup = w.content.next_wakeup();
        }

        match event {
            WinitEvent::CloseRequested => {
                let res = w.content.handle(WindowEvent::CloseRequested);
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
                if !res.prevent_close {
                    w.close_requested = true;
                }
                self.remove_closed_windows(event_loop);
            }
            WinitEvent::Resized(phys_size) => {
                let now = Instant::now();
                w.check_minimized_state();
                if phys_size.width == 0 || phys_size.height == 0 {
                    w.set_minimized(true);
                    return;
                }
                w.set_minimized(false);
                w.note_maximized(w.window.is_maximized());
                w.sync_fullscreen();
                let logical = w.translator.to_logical_size(phys_size);
                w.report_size = false;
                let immediate = w.scheduler.resize_event(
                    (phys_size.width, phys_size.height),
                    cfg!(windows),
                    now,
                );
                w.refresh_csd_cursor_override();
                let _ = w.content.handle(WindowEvent::Resized(logical));
                #[cfg(windows)]
                w.report_screen_keyboard();
                self.popups.refresh(w);
                w.apply_requests(&mut self.clipboard);
                w.report_bounds(&mut self.clipboard);
                #[cfg(feature = "dev")]
                crate::dev::moved(w.id, &w.window);
                // The Windows modal resize loop needs the new pixels here to
                // avoid stretched or flickering frames. On X11 and Wayland,
                // draw before waiting, after the queued resizes and exposes.
                if immediate {
                    w.render_and_present(Instant::now(), &mut self.clipboard, &mut self.popups);
                }
            }
            WinitEvent::Moved(_) => {
                w.update_refresh_rate();
                #[cfg(windows)]
                w.report_screen_keyboard();
                if w.desk_edge_reserve.is_some() {
                    w.refresh_edge_reserve();
                }
                #[cfg(all(windows, feature = "native-view"))]
                w.native_views.parent_moved();
                self.popups.refresh(w);
                w.report_bounds(&mut self.clipboard);
                #[cfg(feature = "dev")]
                crate::dev::moved(w.id, &w.window);
            }
            WinitEvent::ScaleFactorChanged {
                scale_factor,
                mut inner_size_writer,
            } => {
                if w.window.is_maximized() || w.window.fullscreen().is_some() {
                    // Its physical size may well stay, and then nothing else
                    // says that the logical one changed.
                    w.report_size = true;
                } else {
                    let size = rescaled_size(
                        w.window.inner_size(),
                        w.translator.scale_factor,
                        scale_factor,
                    );
                    let _ = inner_size_writer.request_inner_size(size);
                }
                let scale = w.translator.set_scale_factor(scale_factor);
                // A picture is drawn for the scale.
                w.cursor_due |= crate::cursor::picture_of(&w.cursor).is_some();
                w.refresh_csd_cursor_override();
                w.update_refresh_rate();
                if w.desk_edge_reserve.is_some() {
                    w.refresh_edge_reserve();
                }
                if w.desk_watching_monitors {
                    w.emit_monitors_if_changed(false);
                }
                let res = w.content.handle(WindowEvent::ScaleFactorChanged(scale));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                self.popups.refresh(w);
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::ThemeChanged(theme) => {
                let scheme = map_theme(theme);
                #[cfg(windows)]
                if let Some(state) = &w.win32_state {
                    state.set_dark_mode(scheme == ColorScheme::Dark);
                }
                let res = w.content.handle(WindowEvent::ColorSchemeChanged(scheme));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::Occluded(occluded) => {
                w.scheduler.occluded = occluded;
                let hidden = w.scheduler.is_hidden_from_compositor();
                #[cfg(all(windows, feature = "native-view"))]
                if hidden {
                    w.native_views.hide();
                }
                let res = w.content.handle(WindowEvent::Occluded(hidden));
                if !occluded || res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::Focused(focused) => {
                w.sync_fullscreen();
                let res = w.content.handle(WindowEvent::Focused(focused));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                if focused {
                    self.popups.refresh(w);
                    if std::mem::take(&mut w.wants_attention) {
                        w.window.request_user_attention(None);
                    }
                }
                w.apply_requests(&mut self.clipboard);
                // The user may come back from the settings.
                if focused {
                    self.reread_settings();
                }
            }
            WinitEvent::ModifiersChanged(mods) => {
                let mapped = map_modifiers(mods.state());
                w.translator.modifiers = mapped;
                let res = w.content.handle(WindowEvent::ModifiersChanged(mapped));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::CursorEntered { .. } => {
                w.cursor_inside = true;
                w.refresh_csd_cursor_override();
                let ev = w
                    .translator
                    .pointer_event(PointerEventKind::Enter, w.translator.cursor_position);
                let res = w.content.handle(WindowEvent::Pointer(ev));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::CursorLeft { .. } => {
                // winit still needs the real client leave to reset its own tracking.
                #[cfg(windows)]
                if w.win32_state
                    .as_ref()
                    .is_some_and(|state| state.caption_hovered())
                {
                    return;
                }
                w.cursor_inside = false;
                #[cfg(not(windows))]
                if w.csd_override_cursor.take().is_some() {
                    w.sync_cursor();
                }
                let ev = w
                    .translator
                    .pointer_event(PointerEventKind::Leave, w.translator.cursor_position);
                let res = w.content.handle(WindowEvent::Pointer(ev));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::CursorMoved { position, .. } => {
                w.cursor_inside = true;
                let logical = w.translator.to_logical_point(position);
                w.translator.cursor_position = logical;
                if w.dragging_files {
                    let res =
                        w.content
                            .handle(WindowEvent::FileDrop(mara_types::FileDropEvent::Over {
                                position: logical,
                            }));
                    if res.redraw {
                        w.scheduler.needs_redraw = true;
                    }
                    w.apply_requests(&mut self.clipboard);
                }
                // Coalesce rapid pointer moves; flushed before clicks, wheels, leaves, or frame().
                w.scheduler.queue_move(logical);
            }
            WinitEvent::MouseInput { state, button, .. } => {
                // Client-side resize/move handling for custom-decorated windows on Linux.
                #[cfg(not(windows))]
                if w.decorations == Decorations::Custom
                    && state == ElementState::Pressed
                    && button == MouseButton::Left
                {
                    let pos = w.translator.cursor_position;
                    let size = w.logical_size();
                    let can_resize = w.resizable && !w.maximized && !w.fullscreen;
                    if let Some(edge) =
                        hit_test_resize_edge(pos, size, CSD_RESIZE_BORDER, can_resize)
                    {
                        w.double_click.reset();
                        let _ = w.window.drag_resize_window(map_resize_edge(edge));
                        return;
                    }
                    // The titlebar hit regions come from layout. Resolve them
                    // for this press without submitting an intermediate frame.
                    if w.scheduler.resize_layout_pending {
                        w.scheduler.resize_layout_pending = false;
                        let _ = w.content.frame(Instant::now());
                        w.apply_requests(&mut self.clipboard);
                    }
                    if hit_test_titlebar(pos, &w.titlebar) == TitlebarHit::Drag {
                        if w.double_click.record(Instant::now(), pos) {
                            let next = !w.window.is_maximized();
                            w.window.set_maximized(next);
                            w.note_maximized(next);
                        } else {
                            let _ = w.window.drag_window();
                        }
                        return;
                    }
                }

                let ev = w.translator.mouse_input(state, button);
                let res = w.content.handle(WindowEvent::Pointer(ev));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::MouseWheel { delta, .. } => {
                let ev = w.translator.mouse_wheel(delta);
                let res = w.content.handle(WindowEvent::Pointer(ev));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::Touch(touch) => {
                let ev = w.translate_touch(touch);
                w.flush_pending_move();
                let res = w.content.handle(WindowEvent::Pointer(ev));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let mut mapped = map_key_event(&event, w.translator.modifiers);
                // A key that was already down when the window got the keyboard
                // was not pressed here, so it must neither click nor start an
                // Alt tap.
                mapped.repeat |= is_synthetic && event.state.is_pressed();
                let res = w.content.handle(WindowEvent::Key(mapped));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::Ime(ime) => {
                let mapped = map_ime_event(ime);
                let res = w.content.handle(WindowEvent::Ime(mapped));
                if res.redraw {
                    w.scheduler.needs_redraw = true;
                }
                w.apply_requests(&mut self.clipboard);
            }
            WinitEvent::HoveredFile(path) => {
                self.popups.point_at_drag(w);
                w.file_hovered(path, &mut self.clipboard);
            }
            WinitEvent::HoveredFileCancelled => w.file_left(&mut self.clipboard),
            WinitEvent::DroppedFile(path) => {
                self.popups.point_at_drag(w);
                w.file_dropped(path, &mut self.clipboard);
            }
            WinitEvent::RedrawRequested => {
                w.check_minimized_state();
                // The compositor may have discarded window contents.
                w.scheduler.restore();
                if cfg!(windows) {
                    w.render_and_present(Instant::now(), &mut self.clipboard, &mut self.popups);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        let _callback = crate::access_win::InCallback::enter();
        #[cfg(windows)]
        if crate::win32::SETTINGS_CHANGED.swap(false, Ordering::AcqRel) {
            self.reread_settings();
        }
        #[cfg(windows)]
        if crate::win32::MONITORS_CHANGED.swap(false, Ordering::AcqRel) {
            for w in self.windows.values_mut() {
                if w.desk_edge_reserve.is_some() {
                    w.refresh_edge_reserve();
                }
                if w.desk_watching_monitors {
                    w.emit_monitors_if_changed(false);
                }
            }
        }
        self.flush_local_opens(event_loop);
        self.popups.check_frame_press(self.windows.values_mut());
        let now = Instant::now();

        let ids: Vec<WinitWindowId> = self.windows.keys().copied().collect();
        for wid in ids {
            if let Some(w) = self.windows.get_mut(&wid) {
                w.check_minimized_state();
                #[cfg(windows)]
                if w.screen_keyboard.as_ref().is_some_and(|k| k.take_changed()) {
                    w.report_screen_keyboard();
                    w.apply_requests(&mut self.clipboard);
                }
                if std::mem::take(&mut w.report_size) {
                    let size = w.window.inner_size();
                    if size.width > 0 && size.height > 0 {
                        w.scheduler.resized((size.width, size.height), false);
                        w.refresh_csd_cursor_override();
                        let logical = w.translator.to_logical_size(size);
                        let _ = w.content.handle(WindowEvent::Resized(logical));
                        w.apply_requests(&mut self.clipboard);
                        self.popups.refresh(w);
                    }
                }
                let moved = w.flush_pending_move();
                if moved {
                    w.apply_requests(&mut self.clipboard);
                    w.scheduler.wakeup = w.content.next_wakeup();
                }
                if w.scheduler.due_this_turn(now) {
                    w.render_and_present(now, &mut self.clipboard, &mut self.popups);
                } else {
                    w.scheduler.update_idle_state(now);
                    if w.scheduler.take_due_trim(now) {
                        w.presenter.trim();
                    }
                }
                self.popups.sync(event_loop, w);
                w.show_cursor_picture(event_loop, &mut self.pictures);
                self.popups
                    .show_cursor_pictures(event_loop, w, &mut self.pictures);
            }
        }
        self.pictures.release();

        self.remove_closed_windows(event_loop);
        self.flush_pending_drag();
        if !self.windows.is_empty() {
            self.update_control_flow(event_loop, Instant::now());
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl App {
    fn flush_pending_drag(&mut self) {
        let pending = self
            .windows
            .iter_mut()
            .find_map(|(&wid, w)| w.pending_drag.take().map(|req| (wid, req)));
        let Some((src_wid, request)) = pending else {
            return;
        };
        let own_windows: Vec<crate::drag::LocalWindow> = self
            .windows
            .values()
            .map(|w| {
                let origin = w.window.inner_position().unwrap_or_default();
                let size = w.window.inner_size();
                crate::drag::LocalWindow {
                    id: w.id,
                    origin: (origin.x, origin.y),
                    size: (size.width, size.height),
                    scale: w.window.scale_factor(),
                    popups: self.popups.drag_targets(w.window.id()),
                }
            })
            .collect();
        let Some(src) = self.windows.get(&src_wid) else {
            return;
        };
        let outcome = crate::drag::start_drag(&src.window, &request, &own_windows);
        let result = match outcome {
            crate::drag::DragOutcome::Done(res) => res,
            crate::drag::DragOutcome::LocalDrop {
                target,
                position,
                data,
            } => {
                if let Some(&target_wid) = self.id_map.get(&target)
                    && let Some(tw) = self.windows.get_mut(&target_wid)
                {
                    let res = match &data {
                        mara_types::DragData::Files(paths) => tw.content.handle(
                            WindowEvent::FileDrop(mara_types::FileDropEvent::Drop {
                                position,
                                paths: paths.clone(),
                            }),
                        ),
                        _ => tw.content.handle(WindowEvent::DataDrop(
                            mara_types::DataDropEvent::Drop { position, data },
                        )),
                    };
                    if res.redraw {
                        tw.scheduler.needs_redraw = true;
                    }
                    tw.apply_requests(&mut self.clipboard);
                }
                mara_types::DragResult::Completed
            }
        };
        if let Some(src) = self.windows.get_mut(&src_wid) {
            let res = src.content.handle(WindowEvent::DragEnded(result));
            if res.redraw {
                src.scheduler.needs_redraw = true;
            }
            src.apply_requests(&mut self.clipboard);
        }
    }
}

/// Runs the native event loop with one or more initial windows.
///
/// Additional windows can be opened from the [`RunnerHandle`] passed to each factory
/// or from another thread via [`RunnerHandle::thread_handle`].
pub fn run_many<I>(windows: I) -> Result<(), PlatformError>
where
    I: IntoIterator<Item = WindowSpec>,
{
    run_many_with_after_present(windows.into_iter().map(|spec| (spec, None)))
}

/// Runs the native event loop with optional present callbacks for initial windows.
#[doc(hidden)]
pub fn run_many_with_after_present<I>(windows: I) -> Result<(), PlatformError>
where
    I: IntoIterator<Item = (WindowSpec, Option<AfterPresentCallback>)>,
{
    let mut initial_opens = VecDeque::new();
    for ((options, make_content), after_present) in windows {
        validate_render_mode(options.render_mode)?;
        initial_opens.push_back(PendingLocalOpen {
            id: allocate_window_id(),
            options,
            after_present,
            make_content,
        });
    }

    let event_loop = EventLoop::<LoopMessage>::with_user_event()
        .build()
        .map_err(|e| PlatformError::EventLoop(e.to_string()))?;

    let surfaces = Surfaces::new(event_loop.owned_display_handle())?;

    #[cfg(target_os = "linux")]
    {
        let settings = event_loop.create_proxy();
        crate::prefs::portal::watch(move |event| {
            let _ = settings.send_event(LoopMessage::Setting(event));
        });
    }

    let proxy = event_loop.create_proxy();
    let local_opens = Rc::new(RefCell::new(VecDeque::new()));
    let pending_send_opens = Arc::new(AtomicUsize::new(0));
    let runner_handle = RunnerHandle {
        proxy: proxy.clone(),
        local_opens,
        pending_send_opens,
    };

    let waker_queued = Arc::new(AtomicBool::new(false));
    let queued = Arc::clone(&waker_queued);
    let ui_waker: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if !queued.swap(true, Ordering::AcqRel) {
            let _ = proxy.send_event(LoopMessage::WakeAll);
        }
    });

    #[cfg(any(windows, feature = "access"))]
    let popups = Popups::new(runner_handle.proxy.clone());
    #[cfg(not(any(windows, feature = "access")))]
    let popups = Popups::default();

    let mut app = App {
        runner_handle,
        surfaces,
        initial_opens,
        windows: HashMap::new(),
        id_map: HashMap::new(),
        clipboard: None,
        waker_queued,
        ui_waker,
        first_error: None,
        exit_when_empty: true,
        popups,
        pictures: Default::default(),
        settings: Readable::now(),
        reported: Vec::new(),
    };

    event_loop
        .run_app(&mut app)
        .map_err(|e| PlatformError::EventLoop(e.to_string()))?;

    match app.first_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

/// Runs the native event loop with one initial window using the CPU renderer.
pub fn run<F>(options: WindowOptions, make_content: F) -> Result<(), PlatformError>
where
    F: FnOnce(WindowId, RunnerHandle) -> Box<dyn WindowContent> + 'static,
{
    run_many([(options, Box::new(make_content) as LocalWindowFactory)])
}

fn should_exit_when_empty(
    exit_when_empty: bool,
    open_windows: usize,
    initial_opens: usize,
    local_opens: usize,
    pending_send_opens: usize,
) -> bool {
    exit_when_empty
        && open_windows == 0
        && initial_opens == 0
        && local_opens == 0
        && pending_send_opens == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_window_exit_waits_for_queued_opens() {
        assert!(!should_exit_when_empty(false, 0, 0, 0, 0));
        assert!(!should_exit_when_empty(true, 1, 0, 0, 0));
        assert!(!should_exit_when_empty(true, 0, 1, 0, 0));
        assert!(!should_exit_when_empty(true, 0, 0, 1, 0));
        assert!(!should_exit_when_empty(true, 0, 0, 0, 1));
        assert!(should_exit_when_empty(true, 0, 0, 0, 0));
    }
}
