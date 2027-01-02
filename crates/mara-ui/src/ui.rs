//! [`Ui`]: the content of one window.

use crate::anim::{Hub, Motion};
use crate::element::{Element, IntoElement};
use crate::focus_restore::FocusMemory;
use crate::fonts::Registered;
use crate::input::InputState;
use crate::input::touch::TouchState;
use crate::overlay::OverlayPort;
use crate::overlay::popup::PopupState;
use crate::overlay::tooltip::TooltipState;
use crate::paint::{DisplayList, paint};
use crate::port::{Command, Port};
use crate::safe_area::Told;
use crate::selection::SelectionState;
use crate::style::Inherited;
use crate::text::{SharedText, TextStyle, TextSystem};
use crate::tree::{NodeId, NodeKind, Tree};
use crate::virtual_list::ViewReport;
use mara_reactive::{Clock, Runtime, Scope, batch, untrack, with_owner};
use mara_scene::Scene;
use mara_scene::host::{EventResult, Frame, HostRequest, PopupContent, Wakeup, WindowContent};
use mara_types::{
    Color, DataDropEvent, FileDropEvent, Modifiers, Point, PointerEventKind, PointerId, Rect,
    SharedStr, Size, WheelDelta, WindowEvent,
};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// The window a [`Ui`] starts with. The host updates size and scale with events.
///
/// ```
/// use mara_ui::{Color, Size, UiConfig};
/// let config = UiConfig {
///     size: Size::new(420.0, 640.0),
///     clear: Color::hex(0x0f172a),
///     text_color: Color::WHITE,
///     ..UiConfig::default()
/// };
/// ```
#[derive(Clone)]
pub struct UiConfig {
    /// Viewport in logical pixels.
    pub size: Size,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// Window background.
    pub clear: Color,
    /// Text color where nothing sets one.
    pub text_color: Color,
    /// Font size where nothing sets one.
    pub font_size: f32,
    /// Font files (TTF, OTF, collections) to make available besides the
    /// system's. Data that is not a font is ignored.
    pub fonts: Vec<Vec<u8>>,
    /// Whether installed fonts are used. Without them only `fonts` exist, which
    /// makes layout independent of the machine: what tests want.
    pub system_fonts: bool,
    /// The user asked for less motion: transitions, enter and exit styles and
    /// keyframes take effect at once.
    /// What the system asks for; see [`motion_override`](Self::motion_override).
    pub reduced_motion: bool,
    /// Set by an app to decide about motion itself, whatever the system says.
    pub motion_override: Option<bool>,
    /// Whether the system's high contrast mode is on.
    pub high_contrast: bool,
    /// Time source for timers and double clicks, which arrive between frames.
    /// Tests replace it. Animations run on the time given to `frame`.
    pub clock: Option<Rc<dyn Fn() -> Instant>>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            size: Size::new(800.0, 600.0),
            scale: 1.0,
            clear: Color::WHITE,
            text_color: Color::BLACK,
            font_size: 14.0,
            fonts: Vec::new(),
            system_fonts: true,
            reduced_motion: false,
            motion_override: None,
            high_contrast: false,
            clock: None,
        }
    }
}

impl std::fmt::Debug for UiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiConfig")
            .field("size", &self.size)
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

/// Work counters since the [`Ui`] was created, for tests and profiling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiStats {
    /// Live nodes, including the window itself and fragments.
    pub nodes: usize,
    pub nodes_restyled: u64,
    pub layout_passes: u64,
    pub paint_passes: u64,
    /// Nodes whose own draw operations were rebuilt.
    pub fragments_built: u64,
}

/// Rounds of effects, layout and paint one update may take to settle.
const ROUNDS: usize = 8;

/// How often containers may tell their size in one update. Only a program that
/// sets the size of a container from what the container told gets there.
const CONTAINER_ROUNDS: usize = 32;

/// A mounted element tree. It implements [`WindowContent`], which a window or a
/// test drives.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_scene::host::{Wakeup, WindowContent};
/// use mara_ui::prelude::*;
///
/// fn app(cx: Scope) -> Element {
///     let count = cx.signal(0);
///     column()
///         .child(text_rx(move || format!("Count: {}", count.get())))
///         .child(row().on_click(move || count.update(|c| *c += 1)).child("Add"))
/// }
///
/// let mut ui = Ui::new(app, UiConfig::default());
/// let frame = ui.frame(std::time::Instant::now());
/// assert!(!frame.scene.ops().is_empty());
/// assert_eq!(ui.next_wakeup(), Wakeup::Idle);
/// ```
pub struct Ui {
    pub(crate) tree: Tree,
    root_scope: Scope,
    pub(crate) text: SharedText,
    /// The names of the fonts given to this window.
    pub(crate) families: Vec<SharedStr>,
    scene: Scene,
    pub(crate) display: DisplayList,
    pub(crate) input: InputState,
    pub(crate) touch: TouchState,
    pub(crate) selection: SelectionState,
    pub(crate) requests: Vec<HostRequest>,
    pub(crate) port: Port,
    /// Focus asked for through the port, applied once styles are current.
    port_focus: Option<NodeId>,
    /// The focused element went in a rebuild; its successor is looked for.
    pub(crate) lost_focus: Option<FocusMemory>,
    /// The window as the host sees it; the viewport and scale are these with
    /// the zoom applied.
    window_size: Size,
    window_scale: f32,
    pub(crate) zoom: f32,
    /// What lies over the window, as the host said.
    pub(crate) told: Told,
    /// A keyboard came up, so the field it writes in has to be shown.
    pub(crate) reveal_field: bool,
    /// Whether the system asks for reduced motion.
    system_motion: bool,
    /// The input method area last sent to the host.
    pub(crate) ime_area: Option<Rect>,
    pub(crate) modifiers: Modifiers,
    pub(crate) clock: Rc<dyn Fn() -> Instant>,
    /// The timers of this window's scopes, on the same time as `clock`.
    timers: Clock,
    pub(crate) viewport: Size,
    scale: f32,
    clear: Color,
    base: Rc<Inherited>,
    force_restyle: bool,
    stats: UiStats,
    hub: Hub,
    /// The animation clock: what the host last passed to `frame`.
    last_frame: Instant,
    pub(crate) tooltip: TooltipState,
    pub(crate) popups: PopupState,
    /// The scroll container whose thumb a pointer holds.
    pub(crate) dragging: Option<(PointerId, NodeId)>,
    /// Containers whose scrollbar area the pointer is in.
    pub(crate) bar_hover: Vec<NodeId>,
    /// Allocated only while an assistive tool is listening.
    access_bridge: Option<Box<crate::access::AccessBridge>>,
}

impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ui")
            .field("viewport", &self.viewport)
            .field("stats", &self.stats())
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// Mounts the element `root` returns. `root` runs once.
    pub fn new<E: IntoElement>(root: impl FnOnce(Scope) -> E, config: UiConfig) -> Ui {
        // Only this line depends on the view's type. A generic body would be compiled again in
        // every app, together with the drop code of everything a window holds.
        Self::mount(Box::new(move |cx| root(cx).into_element()), config)
    }

    fn mount<'a>(root: Box<dyn FnOnce(Scope) -> Element + 'a>, config: UiConfig) -> Ui {
        let root_scope = Scope::new_root();
        let clock = config.clock.unwrap_or_else(|| Rc::new(Instant::now));
        let still = config.motion_override.unwrap_or(config.reduced_motion);
        let hub = Hub::new(still);
        // How `animated` and keyframes inside views find this window.
        root_scope.provide_context(hub.clone());
        let timers = Clock::new({
            let clock = clock.clone();
            move || clock()
        });
        root_scope.provide_context(timers.clone());
        let port = Port::new(
            root_scope,
            config.motion_override,
            still,
            config.high_contrast,
        );
        root_scope.provide_context(port.clone());
        let tree = Tree::new(root_scope);
        root_scope.provide_context(OverlayPort::new(tree.queue.clone(), tree.overlay_layer));
        let text = if config.system_fonts {
            let mut text = TextSystem::new();
            for font in config.fonts {
                text.register_font(font);
            }
            text
        } else {
            TextSystem::with_fonts_only(config.fonts)
        };
        let families = text.registered_families().to_vec();
        root_scope.provide_context(Registered(families.clone()));
        let text = SharedText::new(text, valid_scale(config.scale));
        root_scope.provide_context(text.clone());
        let base = Rc::new(Inherited {
            text: TextStyle {
                color: config.text_color,
                size: config.font_size,
                ..TextStyle::default()
            },
            ..Inherited::default()
        });
        let mut ui = Ui {
            tree,
            root_scope,
            text,
            families,
            scene: Scene::new((0, 0), config.clear),
            display: DisplayList::default(),
            input: InputState::default(),
            touch: TouchState::default(),
            selection: SelectionState::default(),
            requests: Vec::new(),
            port,
            port_focus: None,
            lost_focus: None,
            window_size: config.size,
            window_scale: valid_scale(config.scale),
            zoom: 1.0,
            told: Told::default(),
            reveal_field: false,
            system_motion: config.reduced_motion,
            ime_area: None,
            modifiers: Modifiers::NONE,
            clock,
            timers,
            hub,
            last_frame: Instant::now(),
            tooltip: TooltipState::default(),
            popups: PopupState::default(),
            dragging: None,
            bar_hover: Vec::new(),
            viewport: config.size,
            scale: valid_scale(config.scale),
            clear: config.clear,
            base,
            force_restyle: true,
            stats: UiStats::default(),
            access_bridge: None,
        };
        // The window must own its scope before invoking app code that can panic.
        let element: Element = with_owner(root_scope, || root(root_scope));
        ui.tree.scale = ui.scale;
        ui.tree.reduced_motion = still;
        ui.tree.leaf.reduced_motion = still;
        ui.tree.mount_root(element, root_scope);
        ui.update(None);
        ui
    }

    /// Runs pending effects and applies what they asked for.
    pub(crate) fn settle(&mut self) {
        Runtime::poll_tasks();
        Runtime::flush();
        // Mounting creates effects, which can queue more.
        for _ in 0..100 {
            let focus = self.focus_memory();
            if !self.tree.apply_updates() {
                break;
            }
            self.note_focus_loss(focus);
            Runtime::flush();
        }
        if std::mem::take(&mut self.tree.removed) {
            self.input.prune(&self.tree);
        }
        self.serve();
    }

    /// Does what code asked of the window through [`port`](crate::port).
    fn serve(&mut self) {
        let zoom = self.port.zoom();
        if zoom != self.zoom {
            self.touch.rescale(self.zoom / zoom);
            self.zoom = zoom;
            self.apply_zoom();
        }
        let direction = self.port.direction();
        if direction != self.base.text.direction {
            Rc::make_mut(&mut self.base).text.direction = direction;
            self.force_restyle = true;
        }
        self.apply_motion();
        let commands = std::mem::take(&mut *self.port.commands.borrow_mut());
        for command in commands {
            match command {
                Command::Copy(text) => self.requests.push(HostRequest::WriteClipboard(text)),
                Command::Focus(handle) => self.port_focus = handle.get(),
                Command::FollowLook => self.requests.push(HostRequest::FollowSystemLook),
            }
        }
    }

    /// Whether motion should be reduced: the app's word, or else the system's.
    fn wants_stillness(&self) -> bool {
        let fixed = untrack(|| self.port.motion_override.try_get()).flatten();
        fixed.unwrap_or(self.system_motion)
    }

    /// Whether code asked something of the window that no frame has done yet.
    fn port_waits(&self) -> bool {
        self.port.has_pending(self.zoom, self.base.text.direction)
            || self.wants_stillness() != self.tree.reduced_motion
    }

    /// Takes up a change of the system's or the app's mind about motion.
    fn apply_motion(&mut self) {
        let still = self.wants_stillness();
        if still == self.tree.reduced_motion {
            return;
        }
        self.tree.reduced_motion = still;
        self.tree.leaf.reduced_motion = still;
        self.hub.set_reduced(still);
        self.port.reduced_motion.set(still);
        if still {
            // No more frames come for them, so they arrive now.
            let now = self.tree.leaf.now.unwrap_or_else(|| (self.clock)());
            self.hub.tick(now);
        }
        // Transitions are set up again, and animated leaves paint anew.
        self.force_restyle = true;
        self.dirty_leaves();
        #[cfg(feature = "effects")]
        self.repaint_timed_effects();
    }

    /// Logical pixels of the window per logical pixel of the view.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    fn apply_zoom(&mut self) {
        let size = self.window_size;
        self.set_viewport(Size::new(size.width / self.zoom, size.height / self.zoom));
        self.set_scale(self.window_scale * self.zoom);
        self.apply_covered();
        self.ime_area = None;
        self.tree.access_changed.set(true);
        self.refresh_popup_areas();
    }

    /// Runs the effects of an event, then moves focus where a handler asked.
    pub(crate) fn finish_event(&mut self, from_keyboard: bool) {
        #[cfg(feature = "effects")]
        self.point_effects();
        self.settle();
        // The target may have been shown or enabled by this very event, so its
        // style has to be current before judging it.
        // A rebuilt element needs its style before it can take the focus back,
        // and the next key must find it there.
        let blur = std::mem::take(&mut self.input.requested_blur);
        if self.input.requested_focus.is_some() || self.lost_focus.is_some() || blur {
            self.update(None);
        }
        if blur {
            self.set_focus(None, false);
        }
        self.apply_requested_focus(from_keyboard);
        self.settle();
        if let Some(at) = self.input.requested_context.take() {
            self.context_at(at);
            self.settle();
        }
        if std::mem::take(&mut self.selection.copy_requested) {
            self.copy_selection();
        }
    }

    /// Brings everything up to date. With `frame`, animations advance to it.
    pub(crate) fn update(&mut self, frame: Option<Instant>) {
        self.hub.set_frame(frame);
        self.tree.leaf.now = Some(frame.unwrap_or_else(|| (self.clock)()));
        self.tree.leaf.framed = frame.is_some();
        if let Some(now) = frame {
            self.run_timers(now);
            self.wake_leaves(now);
            self.tree.tick(now);
            self.tree.tick_scroll(now);
            self.tick_scripts(now);
            self.tooltip_tick(now);
            self.touch_tick(now);
            self.select_autoscroll(now);
            let held = self.scroll_held();
            self.tree.tick_snap(now, held);
        }
        if self.text.fonts_changed() {
            self.redraw_canvas_texts();
        }
        let mut rounds = 0;
        let mut nested = 0;
        while rounds < ROUNDS {
            rounds += 1;
            self.settle();
            self.overlay_remember();
            if self.tree.style_dirty || self.force_restyle {
                let force = std::mem::take(&mut self.force_restyle);
                self.stats.nodes_restyled += self.tree.restyle(&self.base, force, frame);
                // Canvases with text draw again in the new style before they are painted.
                if Runtime::has_pending_work() {
                    continue;
                }
            }
            if self.tree.sweep_exits() {
                continue;
            }
            if self.tree.layout_dirty {
                self.stats.layout_passes += self.tree.compute_layout(
                    &mut self.text.lock(),
                    self.viewport,
                    self.scale,
                    frame,
                );
                // Canvases learn their size here and draw in the next round.
                if Runtime::has_pending_work() {
                    continue;
                }
            }
            // What depends on the size of a container is built for it before
            // anything is painted. One round per level of nesting.
            if nested < CONTAINER_ROUNDS && self.tree.report_containers(false) {
                nested += 1;
                rounds -= 1;
                continue;
            }
            // With styles and layout known: what was hidden or disabled cannot
            // keep the keyboard or the pointer, and cannot be given them.
            if self.revalidate_input() {
                continue;
            }
            if let Some(node) = self.tree.autofocus.take()
                && self.can_receive(node)
            {
                self.set_focus(Some(node), false);
                continue;
            }
            if let Some(node) = self.port_focus.take()
                && self.can_receive(node)
            {
                let node = self.focus_target(node);
                // A ring shows where keys went, as it does after Tab.
                self.set_focus(Some(node), self.input.keyboard_last);
                continue;
            }
            if self.overlay_focus() {
                continue;
            }
            // Handles asked before there were sizes to go by.
            if self.run_scroll_commands() {
                // The app moved the content, so momentum must not undo it.
                self.stop_fling();
                continue;
            }
            if self.reveal_field() {
                self.stop_fling();
                continue;
            }
            // Virtual lists mount what has come into view.
            // A list in a popup can be taller than the window.
            let tallest = self
                .tree
                .popup_areas
                .iter()
                .fold(self.viewport.height, |h, area| h.max(area.height));
            if self.tree.mount_rows(tallest, self.scale) {
                continue;
            }
            // Once everything that replaces a rebuilt element is mounted.
            if self.restore_focus() {
                continue;
            }
            // Rows and content come and go under a selection.
            if self.tree.paint_dirty && self.selection.is_active() {
                self.refresh_selection();
            }
            if self.tree.paint_dirty {
                // Anchors move with scrolling and transforms, so this is per paint.
                let limits = self.tree.place_overlays(self.viewport);
                if !limits.is_empty() {
                    self.tree.resize_overlays(
                        limits,
                        &mut self.text.lock(),
                        self.viewport,
                        self.scale,
                        frame,
                    );
                    self.tree.place_overlays(self.viewport);
                }
                if nested < CONTAINER_ROUNDS && self.tree.report_containers(true) {
                    nested += 1;
                    rounds -= 1;
                    continue;
                }
                // An overlay suppressed here must drop focus and captures before painting.
                if self.revalidate_input() {
                    continue;
                }
                self.tree
                    .start_shared(self.scene.ops(), self.viewport, frame);
                let put_back = self.tree.show_present(&self.text, self.scale);
                self.tree.paint_dirty = false;
                // The old scene lets go of the fragments it shares, so scrolling
                // can move them in place, and its list is filled again.
                let old = std::mem::replace(&mut self.scene, Scene::new((0, 0), self.clear));
                let mut ops = old.into_ops();
                ops.clear();
                let painted = paint(
                    &mut self.tree,
                    &mut self.text.lock(),
                    self.viewport,
                    self.scale,
                    self.clear,
                    &self.popups.layers,
                    ops,
                );
                if let Some(put_back) = put_back {
                    put_back(&mut self.tree);
                }
                self.scene = painted.scene;
                self.display = painted.display;
                self.popups.set_layers(painted.popups);
                self.stats.paint_passes += 1;
                self.tree.access_changed.set(true);
                self.stats.fragments_built += painted.fragments_built;
                self.refresh_hover();
                let moved = self.tree.changed_scroll_info();
                let seen = self.tree.changed_rows_in_view();
                if !moved.is_empty() || !seen.is_empty() {
                    let mistyped: Vec<_> = batch(|| {
                        for (handle, info) in moved {
                            handle.info.set(info);
                        }
                        seen.into_iter().filter_map(ViewReport::run).collect()
                    });
                    self.tree.report_key_types(mistyped);
                    continue;
                }
                // Scrolling moves other text under a drag.
                if self.selection.is_dragging() && self.extend_selection() {
                    continue;
                }
            }
            if !self.tree.is_dirty() && !Runtime::has_pending_work() {
                break;
            }
        }
        if nested == CONTAINER_ROUNDS {
            self.tree.stop_containers();
        }
        // Nothing took its place in time.
        self.lost_focus = None;
        self.sync_ime_area();
        self.report_unknown_families();
        self.hub.set_frame(None);
    }

    /// Advances scripts and followed values, and finds out which elements they move.
    fn tick_scripts(&mut self, now: Instant) {
        if self.hub.is_empty() {
            self.tree.drive(None);
            return;
        }
        // What waited from before is not their doing.
        Runtime::flush();
        let queued = self.tree.queue.borrow().len();
        self.hub.tick(now);
        // On the last step nothing comes after it, so it is drawn at rest.
        let moving = self.hub.motion(now) == Motion::Moving;
        self.tree.drive(moving.then_some(queued));
    }

    /// Runs timeouts and intervals of this window that are due, and those of
    /// scopes no window owns.
    fn run_timers(&mut self, now: Instant) {
        self.timers.run_due(now);
        Clock::default().run_due(now);
    }

    /// The next timer the host has to wake up for.
    fn timer_motion(&self) -> Motion {
        let next = [
            self.timers.next_deadline(),
            Clock::default().next_deadline(),
        ];
        next.into_iter()
            .flatten()
            .min()
            .map_or(Motion::Still, Motion::Waiting)
    }

    fn resize(&mut self, size: Size) {
        self.window_size = size;
        self.set_viewport(Size::new(size.width / self.zoom, size.height / self.zoom));
    }

    fn set_viewport(&mut self, size: Size) {
        if size != self.viewport {
            self.viewport = size;
            self.tree.invalidate_layout(self.tree.root);
            for root in self.tree.overlay_roots() {
                self.tree.invalidate_layout(root);
            }
            self.apply_covered();
        }
    }

    fn rescale(&mut self, scale: f32) {
        self.window_scale = valid_scale(scale);
        self.set_scale(self.window_scale * self.zoom);
    }

    fn set_scale(&mut self, scale: f32) {
        let scale = valid_scale(scale);
        if scale == self.scale {
            return;
        }
        self.scale = scale;
        // Line widths are snapped to device pixels in the style itself, and
        // text is shaped for them, so every style and measurement is stale.
        self.tree.scale = scale;
        self.text.set_scale(scale);
        self.redraw_canvas_texts();
        self.tree.style_dirty = true;
        for (_, node) in &mut self.tree.nodes {
            node.style_dirty = true;
            node.child_style_dirty = true;
            node.cache.clear();
            node.fragment = None;
            if let NodeKind::Text(text) = &mut node.kind {
                text.invalidate();
            }
        }
        self.tree.invalidate_layout(self.tree.root);
    }

    /// Has every canvas with text shape it again.
    fn redraw_canvas_texts(&self) {
        for (_, node) in &self.tree.nodes {
            node.redraw_canvas_text();
        }
    }

    /// Current counters.
    pub fn stats(&self) -> UiStats {
        UiStats {
            nodes: self.tree.nodes.len(),
            ..self.stats
        }
    }

    /// The last painted scene, in physical pixels.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Problems found while mounting, such as path data that does not parse.
    pub fn diagnostics(&self) -> &[SharedStr] {
        &self.tree.diagnostics
    }

    /// Logical viewport size and scale factor.
    pub fn viewport(&self) -> (Size, f32) {
        (self.viewport, self.scale)
    }
}

/// Turns window coordinates of an event into view coordinates.
fn unzoom(event: &mut WindowEvent, zoom: f32) {
    if zoom == 1.0 {
        return;
    }
    let shrink = |p: &mut Point| *p = Point::new(p.x / zoom, p.y / zoom);
    match event {
        WindowEvent::Pointer(pointer) => {
            shrink(&mut pointer.position);
            if let PointerEventKind::Wheel(WheelDelta::Pixels(x, y)) = &mut pointer.kind {
                *x /= zoom;
                *y /= zoom;
            }
        }
        WindowEvent::FileDrop(
            FileDropEvent::Enter { position, .. }
            | FileDropEvent::Over { position }
            | FileDropEvent::Drop { position, .. },
        ) => shrink(position),
        WindowEvent::DataDrop(
            DataDropEvent::Enter { position, .. }
            | DataDropEvent::Over { position }
            | DataDropEvent::Drop { position, .. },
        ) => shrink(position),
        _ => {}
    }
}

fn valid_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// For documents, which show one block after the other in the same tree.
#[cfg(feature = "pdf")]
impl Ui {
    pub(crate) fn root_scope(&self) -> Scope {
        self.root_scope
    }

    /// Takes the content away and mounts another one, which belongs to its own scope.
    pub(crate) fn replace_root(&mut self, next: Option<(Element, Scope)>) {
        let root = self.tree.root;
        let old = self.tree.nodes.get(root).map(|n| n.children.clone());
        for id in old.unwrap_or_default() {
            if id != self.tree.overlay_layer {
                self.tree.unmount(id);
            }
        }
        let layer = self.tree.overlay_layer;
        if let Some(node) = self.tree.nodes.get_mut(root) {
            node.children = vec![layer];
            node.layout_children.clear();
        }
        if let Some((element, scope)) = next {
            self.tree.mount_root(element, scope);
        }
        self.tree.invalidate_layout(root);
    }

    pub(crate) fn fit_window(&mut self, size: Size) {
        self.resize(size);
    }
}

impl Ui {
    /// The window's tree, or that of one popup, if anything is listening.
    pub(crate) fn access_update(
        &mut self,
        popup: Option<u64>,
        full: bool,
    ) -> Option<mara_scene::host::AccessTreeUpdate> {
        let mut bridge = self.access_bridge.take()?;
        let update = bridge.take_update(self, popup, self.popups.split_access, full);
        self.access_bridge = Some(bridge);
        update
    }
}

impl WindowContent for Ui {
    fn handle(&mut self, mut event: WindowEvent) -> EventResult {
        // Use the same zoom for the incoming position and the updated hit list.
        if matches!(
            event,
            WindowEvent::Pointer(_) | WindowEvent::FileDrop(_) | WindowEvent::DataDrop(_)
        ) {
            self.update(None);
        }
        unzoom(&mut event, self.zoom);
        let mut handled = false;
        let from_keyboard = matches!(event, WindowEvent::Key(_));
        match event {
            WindowEvent::Resized(size) => self.resize(size),
            WindowEvent::ScaleFactorChanged(scale) => self.rescale(scale),
            WindowEvent::Pointer(pointer) => {
                handled = self.pointer(pointer);
            }
            WindowEvent::Key(key) => {
                self.stop_fling();
                self.update(None);
                handled = self.key(key);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                if modifiers.control {
                    self.input.alt.disarm();
                }
                self.modifiers = modifiers;
            }
            WindowEvent::ReducedMotionChanged(still) => self.system_motion = still,
            WindowEvent::HighContrastChanged(on) => {
                if self.port.high_contrast.get_untracked() != on {
                    self.port.high_contrast.set(on);
                }
            }
            WindowEvent::SafeAreaChanged(insets) => {
                self.told.hardware = insets;
                self.apply_covered();
            }
            WindowEvent::KeyboardAreaChanged(area) => {
                self.told.keyboard = area;
                self.apply_covered();
            }
            WindowEvent::AccentColorChanged(accent) => {
                self.port.change_look(|look| look.accent = accent);
            }
            WindowEvent::TextScaleChanged(scale) => {
                // Zero or no number would make text vanish.
                let scale = if scale.is_finite() && scale > 0.0 {
                    scale.clamp(0.5, 4.0)
                } else {
                    1.0
                };
                self.port.change_look(|look| look.text_scale = scale);
            }
            WindowEvent::LessTransparencyChanged(less) => {
                self.port.change_look(|look| look.less_transparency = less);
            }
            #[cfg(feature = "3d")]
            WindowEvent::GraphicsCard(card) => {
                if self.port.card.get_untracked() != Some(card) {
                    self.port.card.set(Some(card));
                }
            }
            WindowEvent::Focused(false) => {
                self.input.alt.reset();
                self.cancel_touch();
                self.scrollbar_release(None);
                self.select_release(None);
                self.cancel_pointer(None);
                self.set_window_focused(false);
                self.popup_window_focused(false);
            }
            WindowEvent::Focused(true) => {
                self.set_window_focused(true);
                self.popup_window_focused(true);
            }
            WindowEvent::Occluded(occluded) => {
                self.set_window_occluded(occluded);
                self.popup_window_occluded(occluded);
            }
            WindowEvent::Ime(ime) => {
                if matches!(&ime, mara_types::ImeEvent::Commit(_))
                    || matches!(&ime, mara_types::ImeEvent::Preedit(text, _) if !text.is_empty())
                {
                    self.input.alt.disarm();
                }
                self.update(None);
                handled = self.ime(ime);
            }
            WindowEvent::ClipboardText(text) => {
                self.update(None);
                handled = self.paste(text);
            }
            WindowEvent::ClipboardImage(image) => {
                self.update(None);
                handled = self.paste_image(image);
            }
            WindowEvent::FileDrop(drop) => {
                handled = self.file_drop(drop);
            }
            WindowEvent::DataDrop(drop) => {
                handled = self.data_drop(drop);
            }
            WindowEvent::DragEnded(result) => {
                self.update(None);
                handled = self.drag_ended(result);
            }
            _ => {}
        }
        self.finish_event(from_keyboard);
        EventResult {
            handled,
            redraw: self.tree.is_dirty(),
            prevent_close: false,
        }
    }

    fn frame(&mut self, now: Instant) -> Frame<'_> {
        self.last_frame = now;
        #[cfg(feature = "native-view")]
        self.sync_native_focus();
        self.update(Some(now));
        // Layout is done; drawing only needs the fonts already found.
        self.text.lock().release_font_database();
        Frame {
            scene: &self.scene,
            glyphs: &mut self.text,
        }
    }

    #[cfg(feature = "native-view")]
    fn native_views(&self) -> Vec<mara_scene::host::native::MountedView> {
        self.mounted_native_views()
    }

    fn next_wakeup(&self) -> Wakeup {
        if self.tree.is_dirty() || self.port_waits() || Runtime::has_pending_work() {
            return Wakeup::NextFrame;
        }
        let now = self.last_frame;
        let motion = self
            .tree
            .motion(now)
            .and(self.tree.scroll_motion(now))
            .and(self.tree.snap_motion(now, self.scroll_held()))
            .and(self.hub.motion(now))
            .and(self.tooltip_motion(now))
            .and(self.touch_motion(now));
        let motion = motion.and(self.leaf_motion()).and(self.timer_motion());
        match motion.and(self.selection_motion()) {
            Motion::Still => Wakeup::Idle,
            Motion::Waiting(at) => Wakeup::At(at),
            Motion::Moving => Wakeup::NextFrame,
        }
    }

    fn take_requests(&mut self) -> Vec<HostRequest> {
        std::mem::take(&mut self.requests)
    }

    fn set_waker(&mut self, waker: Arc<dyn Fn() + Send + Sync>) {
        self.port.set_waker(Arc::clone(&waker));
        if self.port_waits() {
            waker();
        }
        Runtime::set_waker(waker);
    }

    fn set_access_active(&mut self, active: bool) {
        if active {
            if self.access_bridge.is_none() {
                self.access_bridge = Some(Box::default());
            }
            self.tree.access_changed.set(true);
        } else {
            // Drop cached snapshots so inactive windows hold zero access memory.
            self.access_bridge = None;
        }
    }

    fn take_access_update(&mut self, full: bool) -> Option<mara_scene::host::AccessTreeUpdate> {
        self.access_update(None, full)
    }

    fn perform_access_action(&mut self, request: mara_scene::host::AccessActionRequest) -> bool {
        crate::access::apply_request(self, request)
    }

    fn popup_content(&mut self) -> Option<&mut dyn PopupContent> {
        Some(self)
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // Cleanup can also panic. Preserve the panic that started unwinding.
            let _ = std::panic::catch_unwind(|| self.root_scope.dispose());
        } else {
            self.root_scope.dispose();
        }
    }
}
