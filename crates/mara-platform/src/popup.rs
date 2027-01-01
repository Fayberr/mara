//! The small windows of overlays that leave their window. The content decides
//! what goes where; here the windows are made, painted and removed, and their
//! input is handed to the owning window in its own coordinates.

#[cfg(windows)]
#[path = "popup_win32.rs"]
mod os;
#[cfg(all(unix, not(target_os = "macos")))]
#[path = "popup_x11.rs"]
mod os;
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
#[path = "popup_none.rs"]
mod os;

#[cfg(any(windows, feature = "access"))]
use crate::access::{AccessBridge, AccessWindowEvent};
use crate::cursor::{Pictures, picture_of, show_icon};
use crate::drag::LocalPopup;
use crate::events::physical_to_logical_point;
use crate::managed_window::ManagedWindow;
#[cfg(any(windows, feature = "access"))]
use crate::runner::LoopMessage;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::host::Popup;
#[cfg(windows)]
use mara_scene::host::PopupKind;
use mara_scene::{Cursor, Damage, DamageTracker};
use mara_types::{IntRect, PointerEventKind, Rect, WindowEvent};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent as WinitEvent;
use winit::event_loop::ActiveEventLoop;
#[cfg(any(windows, feature = "access"))]
use winit::event_loop::EventLoopProxy;
use winit::window::{Window, WindowAttributes, WindowId as WinitWindowId};

/// Where a popup's pixels go on screen, for [`os::Surface::present`].
pub(crate) struct Frame<'a> {
    /// Premultiplied `0xAARRGGBB`, `width * height` of them.
    pub pixels: &'a [u32],
    pub width: u32,
    pub height: u32,
    /// Top left corner on the screen, in physical pixels.
    pub at: (i32, i32),
    /// The part that takes the pointer, relative to `at`.
    pub input: IntRect,
    /// The popup without its shadow, relative to `at`.
    #[cfg_attr(windows, allow(dead_code))]
    pub content: IntRect,
    /// What changed since the last call.
    pub damage: &'a Damage,
}

struct PopupWindow {
    owner: WinitWindowId,
    id: u64,
    // All dropped before the window they belong to.
    /// Takes drags from other programs, as the owner's drops.
    #[cfg(windows)]
    _drop_target: Option<crate::drag::win32_target::DropTargetGuard>,
    #[cfg(any(windows, feature = "access"))]
    access: Option<AccessBridge>,
    surface: os::Surface,
    window: Arc<Window>,
    renderer: CpuRenderer,
    tracker: DamageTracker,
    pixels: Vec<u32>,
    popup: Popup,
    at: (i32, i32),
    cursor: Cursor,
    /// It is a picture, which only the event loop can show.
    cursor_due: bool,
    /// The system dropped what was shown.
    stale: bool,
}

/// Every popup window of the application.
#[derive(Default)]
pub(crate) struct Popups {
    /// Probed on first use. `None` inside: this system has no popups.
    backend: Option<Option<os::Backend>>,
    /// Bottom first within one owner.
    windows: Vec<PopupWindow>,
    /// Where each window was last seen, to notice moves.
    positions: HashMap<WinitWindowId, PhysicalPosition<i32>>,
    /// Windows whose content has asked where popups may go.
    asked: HashSet<WinitWindowId>,
    /// For the accessibility adapters of popup windows to reach the loop.
    #[cfg(any(windows, feature = "access"))]
    proxy: Option<EventLoopProxy<LoopMessage>>,
}

impl Popups {
    #[cfg(any(windows, feature = "access"))]
    pub fn new(proxy: EventLoopProxy<LoopMessage>) -> Self {
        Self {
            proxy: Some(proxy),
            ..Self::default()
        }
    }

    fn backend(&mut self, window: &Window) -> Option<&mut os::Backend> {
        self.backend
            .get_or_insert_with(|| os::Backend::new(window))
            .as_mut()
    }

    /// The window a popup belongs to, if `id` is a popup window.
    pub fn owner_of(&self, id: WinitWindowId) -> Option<WinitWindowId> {
        self.windows
            .iter()
            .find(|p| p.window.id() == id)
            .map(|p| p.owner)
    }

    /// Answers content that needs to know where popups may go, the first time
    /// one of its overlays does. Nothing about popups happens before that: on
    /// X11 it takes a second connection to the display.
    pub fn provide_if_needed(&mut self, w: &mut ManagedWindow, now: Instant) {
        if w.content
            .popup_content()
            .is_some_and(|c| c.needs_popup_areas(now))
        {
            self.asked.insert(w.window.id());
            self.refresh(w);
            // Where there are none to give, say so once.
            if let Some(content) = w.content.popup_content()
                && content.needs_popup_areas(now)
            {
                content.set_popup_areas(&[]);
            }
        }
    }

    /// Tells the content where its popups may go, after the window or the
    /// monitors may have changed. A moved window closes its popups.
    pub fn refresh(&mut self, w: &mut ManagedWindow) {
        if !self.asked.contains(&w.window.id()) || w.content.popup_content().is_none() {
            return;
        }
        // Wayland tells nobody where a window is, so it never gets popups.
        let Ok(inner) = w.window.inner_position() else {
            return;
        };
        let owner = w.window.id();
        let moved = self
            .positions
            .insert(owner, inner)
            .is_some_and(|last| last != inner);
        let has_popups = self.windows.iter().any(|p| p.owner == owner);
        let Some(backend) = self.backend(&w.window) else {
            return;
        };
        let scale = w.translator.scale_factor;
        let translucent = backend.translucent();
        let areas: Vec<Rect> = backend
            .work_areas(&w.window)
            .into_iter()
            .map(|area| {
                let x = f64::from(area.x - inner.x) / scale;
                let y = f64::from(area.y - inner.y) / scale;
                let width = f64::from(area.width) / scale;
                let height = f64::from(area.height) / scale;
                Rect::new(x as f32, y as f32, width as f32, height as f32)
            })
            .collect();
        if let Some(content) = w.content.popup_content() {
            #[cfg(any(windows, feature = "access"))]
            content.split_access();
            if moved && has_popups {
                content.dismiss_popups();
            }
            content.set_popup_translucency(translucent);
            content.set_popup_areas(&areas);
        }
        if w.content.next_wakeup() == mara_scene::host::Wakeup::NextFrame {
            w.scheduler.needs_redraw = true;
        }
    }

    /// Makes the popup windows match what the content painted last. Costs one
    /// call while there are none.
    pub fn sync(&mut self, event_loop: &ActiveEventLoop, w: &mut ManagedWindow) {
        let owner = w.window.id();
        let hidden = w.scheduler.is_hidden_from_compositor();
        let Some(content) = w.content.popup_content() else {
            return;
        };
        let open = self.windows.iter().any(|p| p.owner == owner);
        if content.popups().is_empty() && !open {
            return;
        }
        // A hidden window paints nothing, so the content's list stays as it
        // was. Dismiss once, and draw again when the window comes back.
        if hidden {
            if open {
                content.dismiss_popups();
                self.close(|p| p.owner == owner);
            }
            return;
        }
        let list: Vec<Popup> = content.popups().to_vec();
        self.close(|p| p.owner == owner && !list.iter().any(|l| l.id == p.id));
        let Ok(inner) = w.window.inner_position() else {
            return;
        };
        let cursor = w.cursor.clone();
        for (index, popup) in list.iter().enumerate() {
            let at = (inner.x + popup.area.x, inner.y + popup.area.y);
            let found = self
                .windows
                .iter()
                .position(|p| p.owner == owner && p.id == popup.id);
            let (slot, created) = match found {
                Some(slot) => (slot, false),
                None => {
                    let Some(made) = self.create(event_loop, w, popup, at) else {
                        continue;
                    };
                    self.windows.push(made);
                    (self.windows.len() - 1, true)
                }
            };
            self.draw(slot, w, *popup, at, created);
            #[cfg(any(windows, feature = "access"))]
            self.sync_access(slot, w, *popup, at);
            let Some(p) = self.windows.get_mut(slot) else {
                continue;
            };
            if p.cursor != cursor {
                p.set_cursor(&cursor);
            }
            // Those above it in the list were stacked before it existed.
            if created {
                for above in &list[index + 1..] {
                    if let Some(p) = self
                        .windows
                        .iter_mut()
                        .find(|p| p.owner == owner && p.id == above.id)
                        && let Some(Some(backend)) = &mut self.backend
                    {
                        p.surface.raise(backend);
                    }
                }
            }
        }
    }

    fn create(
        &mut self,
        event_loop: &ActiveEventLoop,
        w: &ManagedWindow,
        popup: &Popup,
        at: (i32, i32),
    ) -> Option<PopupWindow> {
        let owner: &Window = &w.window;
        let backend = self.backend(owner)?;
        let attrs = WindowAttributes::default()
            .with_title("")
            .with_visible(false)
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_position(PhysicalPosition::new(at.0, at.1))
            .with_inner_size(size_of(popup.area));
        let attrs = os::attributes(attrs, owner, popup.kind)?;
        let window = Arc::new(event_loop.create_window(attrs).ok()?);
        let surface = os::Surface::new(backend, &window, owner, popup.kind)?;
        // The pointer passes through a tooltip, drags included.
        #[cfg(windows)]
        let drop_target = match (&self.proxy, popup.kind) {
            (Some(proxy), PopupKind::Menu) => {
                crate::drag::win32_target::attach(&window, owner, w.id, proxy.clone())
            }
            _ => None,
        };
        Some(PopupWindow {
            owner: owner.id(),
            id: popup.id,
            #[cfg(windows)]
            _drop_target: drop_target,
            #[cfg(any(windows, feature = "access"))]
            access: None,
            surface,
            window,
            renderer: CpuRenderer::default(),
            tracker: DamageTracker::new(),
            pixels: Vec::new(),
            popup: *popup,
            at,
            cursor: Cursor::default(),
            cursor_due: false,
            stale: true,
        })
    }

    /// Paints one popup if anything about it changed, and puts it on screen.
    fn draw(
        &mut self,
        slot: usize,
        w: &mut ManagedWindow,
        popup: Popup,
        at: (i32, i32),
        created: bool,
    ) {
        let (Some(p), Some(Some(backend))) = (self.windows.get_mut(slot), &mut self.backend) else {
            return;
        };
        let Some(frame) = w
            .content
            .popup_content()
            .and_then(|c| c.popup_frame(popup.id))
        else {
            return;
        };
        let (width, height) = frame.scene.size;
        if width == 0 || height == 0 {
            return;
        }
        let mut damage = p.tracker.update(frame.scene);
        let len = width as usize * height as usize;
        if p.pixels.len() != len || p.popup.area.width != popup.area.width {
            p.pixels.clear();
            p.pixels.resize(len, 0);
            damage = Damage::Full;
        }
        let moved = p.at != at || (p.popup.input, p.popup.content) != (popup.input, popup.content);
        if damage.is_none() && !moved && !p.stale && !created {
            return;
        }
        if !damage.is_none() {
            p.renderer.render(
                frame.scene,
                &damage,
                frame.glyphs,
                &mut Target::new(&mut p.pixels, width, height),
            );
        }
        if p.stale {
            damage = Damage::Full;
        }
        let shown = p.surface.present(
            backend,
            &p.window,
            Frame {
                pixels: &p.pixels,
                width,
                height,
                at,
                input: popup.input,
                content: popup.content,
                damage: &damage,
            },
        );
        p.stale = !shown;
        p.popup = popup;
        p.at = at;
    }

    /// Gives one popup window its accessibility tree while the window it
    /// belongs to is being listened to.
    #[cfg(any(windows, feature = "access"))]
    fn sync_access(&mut self, slot: usize, w: &mut ManagedWindow, popup: Popup, at: (i32, i32)) {
        let listening = w.access.is_active();
        let scale = w.window.scale_factor();
        let Some(p) = self.windows.get_mut(slot) else {
            return;
        };
        // On Windows the provider waits to be asked like any other; on Linux
        // an adapter is a connection to the bus, made only for a listener.
        if cfg!(windows) || listening {
            if p.access.is_none()
                && let Some(proxy) = &self.proxy
            {
                p.access = Some(AccessBridge::popup(&p.window, proxy.clone(), popup.id));
            }
        } else {
            p.access = None;
        }
        let Some(bridge) = &mut p.access else {
            return;
        };
        let size = (popup.area.width.max(1), popup.area.height.max(1));
        bridge.place_popup(
            popup.id,
            (popup.area.x, popup.area.y),
            at,
            (size.0 as u32, size.1 as u32),
        );
        bridge.set_owner_focus(w.window.has_focus());
        if listening {
            bridge.activate_popup(w.content.as_mut(), scale);
        }
        bridge.push_update(w.content.as_mut(), scale);
    }

    /// Handles a request of the adapter of popup window `id`, whose owner is
    /// `w`.
    #[cfg(any(windows, feature = "access"))]
    pub fn access_event(
        &mut self,
        id: WinitWindowId,
        w: &mut ManagedWindow,
        event: AccessWindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        let scale = w.window.scale_factor();
        let bridge = self
            .windows
            .iter_mut()
            .find(|p| p.window.id() == id)
            .and_then(|p| p.access.as_mut());
        if let Some(bridge) = bridge
            && bridge.handle_event(event, w.content.as_mut(), scale)
        {
            w.scheduler.needs_redraw = true;
            w.apply_requests(clipboard);
        }
    }

    /// Closes popups if the user pressed on a window frame, which no event
    /// reports.
    pub fn check_frame_press<'a>(&mut self, windows: impl Iterator<Item = &'a mut ManagedWindow>) {
        let pressed = match &mut self.backend {
            Some(Some(backend)) => backend.take_frame_press(),
            _ => false,
        };
        if !pressed {
            return;
        }
        for w in windows {
            if let Some(content) = w.content.popup_content() {
                content.dismiss_popups();
                w.scheduler.needs_redraw = true;
            }
        }
    }

    /// Closes the popups of a window that is about to go, top first.
    pub fn remove_owner(&mut self, owner: WinitWindowId) {
        self.close(|p| p.owner == owner);
        self.positions.remove(&owner);
        self.asked.remove(&owner);
    }

    /// Removes the popup windows `gone` picks, a submenu before its menu.
    fn close(&mut self, gone: impl Fn(&PopupWindow) -> bool) {
        for i in (0..self.windows.len()).rev() {
            if gone(&self.windows[i]) {
                self.windows.remove(i);
            }
        }
    }

    /// Where the popups of `owner` take the pointer, for drops on them.
    pub fn drag_targets(&self, owner: WinitWindowId) -> Vec<LocalPopup> {
        self.windows
            .iter()
            .filter(|p| p.owner == owner)
            .filter_map(|p| {
                let input = p.popup.input;
                let at = (p.at.0 + input.x, p.at.1 + input.y);
                Some(LocalPopup {
                    native: os::native_id(&p.window)?,
                    input: IntRect::new(at.0, at.1, input.width, input.height),
                })
            })
            .collect()
    }

    /// Moves the window's idea of the pointer to where it is now, for a file
    /// drag over it or one of its popups. X11 reports no position with the
    /// files, and the last pointer position is from before the drag. Windows'
    /// drop target notes it itself.
    pub fn point_at_drag(&mut self, w: &mut ManagedWindow) {
        if let Some(backend) = self.backend(&w.window)
            && let Some((x, y)) = backend.pointer(&w.window)
        {
            let at = PhysicalPosition::new(f64::from(x), f64::from(y));
            w.translator.cursor_position = w.translator.to_logical_point(at);
        }
    }

    /// Handles an event of popup window `id`, whose owner is `w`.
    pub fn window_event(
        &mut self,
        id: WinitWindowId,
        w: &mut ManagedWindow,
        event: WinitEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        let Some(p) = self.windows.iter_mut().find(|p| p.window.id() == id) else {
            return;
        };
        let (x, y) = (f64::from(p.popup.area.x), f64::from(p.popup.area.y));
        let in_owner = |at: PhysicalPosition<f64>| PhysicalPosition::new(at.x + x, at.y + y);
        let pointer = match event {
            WinitEvent::CursorMoved { position, .. } => {
                let logical =
                    physical_to_logical_point(in_owner(position), w.translator.scale_factor);
                w.translator.cursor_position = logical;
                w.scheduler.queue_move(logical);
                return;
            }
            WinitEvent::CursorEntered { .. } => {
                p.set_cursor(&w.cursor);
                // The position of the move that follows is not known yet.
                return;
            }
            WinitEvent::CursorLeft { .. } => {
                w.flush_pending_move();
                w.translator
                    .pointer_event(PointerEventKind::Leave, w.translator.cursor_position)
            }
            WinitEvent::MouseInput { state, button, .. } => {
                w.flush_pending_move();
                w.translator.mouse_input(state, button)
            }
            WinitEvent::MouseWheel { delta, .. } => {
                w.flush_pending_move();
                w.translator.mouse_wheel(delta)
            }
            WinitEvent::HoveredFile(path) => {
                self.point_at_drag(w);
                w.file_hovered(path, clipboard);
                return;
            }
            WinitEvent::HoveredFileCancelled => {
                w.file_left(clipboard);
                return;
            }
            WinitEvent::DroppedFile(path) => {
                self.point_at_drag(w);
                w.file_dropped(path, clipboard);
                return;
            }
            WinitEvent::Touch(mut touch) => {
                touch.location = in_owner(touch.location);
                w.translate_touch(touch)
            }
            WinitEvent::ScaleFactorChanged {
                mut inner_size_writer,
                ..
            } => {
                // Popups are drawn at their window's scale, on any monitor.
                let _ = inner_size_writer.request_inner_size(size_of(p.popup.area));
                p.stale = true;
                return;
            }
            WinitEvent::RedrawRequested => {
                p.stale = true;
                return;
            }
            _ => return,
        };
        let result = w.content.handle(WindowEvent::Pointer(pointer));
        if result.redraw {
            w.scheduler.needs_redraw = true;
        }
        w.apply_requests(clipboard);
        if p.cursor != w.cursor {
            p.set_cursor(&w.cursor);
        }
    }

    /// Shows pictures as pointers in the popups of `w`.
    pub fn show_cursor_pictures(
        &mut self,
        event_loop: &ActiveEventLoop,
        w: &ManagedWindow,
        pictures: &mut Pictures,
    ) {
        let owner = w.window.id();
        for p in self.windows.iter_mut().filter(|p| p.owner == owner) {
            if std::mem::take(&mut p.cursor_due)
                && let Some(picture) = picture_of(&p.cursor)
            {
                pictures.show(event_loop, &p.window, w.backend, picture);
            }
        }
    }
}

impl PopupWindow {
    fn set_cursor(&mut self, cursor: &Cursor) {
        self.cursor = cursor.clone();
        self.cursor_due = picture_of(cursor).is_some();
        if let Cursor::Icon(icon) = cursor {
            show_icon(&self.window, *icon);
        }
    }
}

fn size_of(area: IntRect) -> PhysicalSize<u32> {
    PhysicalSize::new(area.width.max(1) as u32, area.height.max(1) as u32)
}
