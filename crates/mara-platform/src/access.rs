//! Lazy OS accessibility adapter backed directly by `accesskit_windows` on
//! Windows and `accesskit_unix` (gated by `access_status::StatusWatcher`) on Linux.
//!
//! At rest (no assistive tool active):
//! - Windows: `SubclassingAdapter` only hooks `WM_GETOBJECT` with zero threads
//!   and no tree allocated until a UI Automation client connects.
//! - Linux: `accesskit_unix` is not created (zero `zbus`/`async-io` threads,
//!   zero extra MiB) until the session bus `org.a11y.Status` reports
//!   `IsEnabled` or `ScreenReaderEnabled` as `true`.

use accesskit::{
    Action, ActionData, ActionRequest, Invalid, Live, Node, NodeId, Rect, Role, SortDirection,
    TextDirection, TextPosition, TextSelection, TreeId, TreeInfo, TreeUpdate,
};
#[cfg(target_os = "linux")]
use accesskit::{ActionHandler, ActivationHandler, DeactivationHandler};
use mara_scene::host::{
    AccessActionRequest, AccessDetail, AccessNodeAction, AccessNodeData, AccessNodeId,
    AccessNodeRole, AccessSort, AccessTreeUpdate, WindowContent,
};
use std::collections::{HashMap, HashSet};
use winit::event::WindowEvent as WinitEvent;
use winit::event_loop::EventLoopProxy;
use winit::window::{Window, WindowId as WinitWindowId};

/// High bit reserved for synthetic `TextRun` children representing editable text.
const TEXT_RUN_BIT: u64 = 1 << 63;
/// Starting range for extra `TextRun` segments when a field has spelling errors.
const TEXT_RUN_EXTRA_BASE: u64 = 1 << 62;

pub(crate) enum AccessWindowEvent {
    InitialTreeRequested,
    ActionRequested(ActionRequest),
    #[cfg_attr(windows, allow(dead_code))]
    AccessibilityDeactivated,
}

pub(crate) struct AccessEvent {
    pub(crate) window_id: WinitWindowId,
    pub(crate) window_event: AccessWindowEvent,
}

#[cfg(target_os = "linux")]
struct ProxyActivation<T: 'static> {
    window_id: WinitWindowId,
    proxy: EventLoopProxy<T>,
}

#[cfg(target_os = "linux")]
impl<T: From<AccessEvent> + Send + 'static> ActivationHandler for ProxyActivation<T> {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _ = self.proxy.send_event(
            AccessEvent {
                window_id: self.window_id,
                window_event: AccessWindowEvent::InitialTreeRequested,
            }
            .into(),
        );
        None
    }
}

#[cfg(target_os = "linux")]
struct ProxyAction<T: 'static> {
    window_id: WinitWindowId,
    proxy: EventLoopProxy<T>,
}

#[cfg(target_os = "linux")]
impl<T: From<AccessEvent> + Send + 'static> ActionHandler for ProxyAction<T> {
    fn do_action(&mut self, request: ActionRequest) {
        let _ = self.proxy.send_event(
            AccessEvent {
                window_id: self.window_id,
                window_event: AccessWindowEvent::ActionRequested(request),
            }
            .into(),
        );
    }
}

#[cfg(target_os = "linux")]
struct ProxyDeactivation<T: 'static> {
    window_id: WinitWindowId,
    proxy: EventLoopProxy<T>,
}

#[cfg(target_os = "linux")]
impl<T: From<AccessEvent> + Send + 'static> DeactivationHandler for ProxyDeactivation<T> {
    fn deactivate_accessibility(&mut self) {
        let _ = self.proxy.send_event(
            AccessEvent {
                window_id: self.window_id,
                window_event: AccessWindowEvent::AccessibilityDeactivated,
            }
            .into(),
        );
    }
}

fn ak_id(id: AccessNodeId) -> NodeId {
    NodeId(id.0 & !TEXT_RUN_BIT)
}

fn text_run_id(id: AccessNodeId) -> NodeId {
    NodeId(id.0 | TEXT_RUN_BIT)
}

fn mara_id(id: NodeId) -> AccessNodeId {
    AccessNodeId(id.0 & !TEXT_RUN_BIT)
}

#[derive(Default)]
pub(super) struct RunIdPool {
    text_runs: HashSet<AccessNodeId>,
    extra_ids: HashMap<(AccessNodeId, usize), NodeId>,
    /// Maps each emitted `TextRun` node id back to `(owner_input, char_start_in_owner)`.
    run_origins: HashMap<NodeId, (AccessNodeId, usize)>,
    next_id: u64,
}

impl RunIdPool {
    pub(super) fn clear(&mut self) {
        self.text_runs.clear();
        self.extra_ids.clear();
        self.run_origins.clear();
        self.next_id = TEXT_RUN_EXTRA_BASE;
    }

    pub(super) fn shrink_to_fit(&mut self) {
        self.text_runs.shrink_to_fit();
        self.extra_ids.shrink_to_fit();
        self.run_origins.shrink_to_fit();
    }

    fn remove_node(&mut self, id: AccessNodeId) {
        self.text_runs.remove(&id);
        self.extra_ids.retain(|(owner, _), _| *owner != id);
        self.run_origins.retain(|_, (owner, _)| *owner != id);
    }

    fn id_for(&mut self, owner: AccessNodeId, segment: usize) -> NodeId {
        if segment == 0 {
            return text_run_id(owner);
        }
        if self.next_id < TEXT_RUN_EXTRA_BASE {
            self.next_id = TEXT_RUN_EXTRA_BASE;
        }
        *self.extra_ids.entry((owner, segment)).or_insert_with(|| {
            let id = NodeId(self.next_id);
            self.next_id = self.next_id.saturating_add(1);
            id
        })
    }
}

#[cfg(target_os = "linux")]
enum LinuxBackend {
    Watching(crate::access_status::StatusWatcher),
    Active(accesskit_unix::Adapter),
}

/// Which tree of a window's content an adapter shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Source {
    #[default]
    Window,
    /// The popup with this id, whose window is at this offset from the
    /// window's content, in physical pixels.
    Popup(u64, (i32, i32)),
}

impl Source {
    pub(super) fn take(
        self,
        content: &mut dyn WindowContent,
        full: bool,
    ) -> Option<AccessTreeUpdate> {
        match self {
            Source::Window => content.take_access_update(full),
            Source::Popup(id, _) => content.popup_content()?.take_popup_access_update(id, full),
        }
    }

    pub(super) fn offset(self) -> (i32, i32) {
        match self {
            Source::Window => (0, 0),
            Source::Popup(_, offset) => offset,
        }
    }
}

pub(crate) struct AccessBridge {
    #[cfg(not(windows))]
    source: Source,
    /// Whether the window has the keyboard focus, and whether the focused
    /// element is in another tree all the same.
    #[cfg(target_os = "linux")]
    focus: (bool, bool),
    #[cfg(target_os = "linux")]
    backend: LinuxBackend,
    #[cfg(target_os = "linux")]
    pending_factory: Option<Box<dyn FnOnce() -> accesskit_unix::Adapter>>,
    #[cfg(windows)]
    win: crate::access_win::WinAccess,
    #[cfg(not(windows))]
    window_title: String,
    #[cfg(not(windows))]
    active: bool,
    #[cfg(not(windows))]
    needs_full: bool,
    #[cfg(not(windows))]
    runs: RunIdPool,
}

impl AccessBridge {
    pub(crate) fn new<T: From<AccessEvent> + Send + 'static>(
        window: &Window,
        proxy: EventLoopProxy<T>,
        title: String,
    ) -> Self {
        #[cfg(target_os = "linux")]
        let window_id = window.id();

        #[cfg(target_os = "linux")]
        {
            let make_adapter = move || {
                accesskit_unix::Adapter::new(
                    ProxyActivation {
                        window_id,
                        proxy: proxy.clone(),
                    },
                    ProxyAction {
                        window_id,
                        proxy: proxy.clone(),
                    },
                    ProxyDeactivation { window_id, proxy },
                )
            };
            let watcher = crate::access_status::StatusWatcher::connect();
            let (backend, pending_factory) = if watcher.is_enabled() {
                (LinuxBackend::Active(make_adapter()), None)
            } else {
                (
                    LinuxBackend::Watching(watcher),
                    Some(Box::new(make_adapter) as Box<dyn FnOnce() -> accesskit_unix::Adapter>),
                )
            };
            Self {
                source: Source::Window,
                focus: (false, false),
                backend,
                pending_factory,
                window_title: title,
                active: false,
                needs_full: false,
                runs: RunIdPool::default(),
            }
        }

        #[cfg(windows)]
        {
            Self {
                win: crate::access_win::WinAccess::new(window, proxy, title),
            }
        }

        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (window, proxy);
            Self {
                source: Source::Window,
                window_title: title,
                active: false,
                needs_full: false,
                runs: RunIdPool::default(),
            }
        }
    }

    /// The adapter of a popup window, made only once the window's own is
    /// listening on Linux. On Windows it waits to be asked like any other.
    pub(crate) fn popup<T: From<AccessEvent> + Send + 'static>(
        window: &Window,
        proxy: EventLoopProxy<T>,
        id: u64,
    ) -> Self {
        #[cfg(windows)]
        {
            let _ = id;
            Self {
                win: crate::access_win::WinAccess::popup(window, proxy),
            }
        }
        #[cfg(target_os = "linux")]
        {
            let window_id = window.id();
            let adapter = accesskit_unix::Adapter::new(
                ProxyActivation {
                    window_id,
                    proxy: proxy.clone(),
                },
                ProxyAction {
                    window_id,
                    proxy: proxy.clone(),
                },
                ProxyDeactivation { window_id, proxy },
            );
            Self {
                source: Source::Popup(id, (0, 0)),
                focus: (false, false),
                backend: LinuxBackend::Active(adapter),
                pending_factory: None,
                window_title: String::new(),
                active: false,
                needs_full: false,
                runs: RunIdPool::default(),
            }
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (window, proxy);
            Self {
                source: Source::Popup(id, (0, 0)),
                window_title: String::new(),
                active: false,
                needs_full: false,
                runs: RunIdPool::default(),
            }
        }
    }

    /// Whether something is listening.
    pub(crate) fn is_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.win.is_active()
        }
        #[cfg(not(windows))]
        {
            self.active
        }
    }

    /// Where a popup window is: its place among the window's content, and on
    /// the screen.
    pub(crate) fn place_popup(
        &mut self,
        id: u64,
        offset: (i32, i32),
        at: (i32, i32),
        size: (u32, u32),
    ) {
        #[cfg(windows)]
        {
            let _ = (at, size);
            self.win.set_source(Source::Popup(id, offset));
        }
        #[cfg(not(windows))]
        {
            let source = Source::Popup(id, offset);
            if self.source != source {
                self.source = source;
                self.needs_full = self.active;
            }
            #[cfg(target_os = "linux")]
            if let LinuxBackend::Active(adapter) = &mut self.backend {
                let rect = Rect::from_origin_size(
                    (f64::from(at.0), f64::from(at.1)),
                    (f64::from(size.0), f64::from(size.1)),
                );
                adapter.set_root_window_bounds(rect, rect);
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (at, size);
            }
        }
    }

    /// Makes a popup's adapter show its tree, once the window's own is
    /// listening.
    pub(crate) fn activate_popup(&mut self, content: &mut dyn WindowContent, scale: f64) {
        #[cfg(windows)]
        {
            self.win.activate_popup(content, scale);
        }
        #[cfg(not(windows))]
        {
            // Linux asks by itself, through the activation handler.
            let _ = (content, scale);
        }
    }

    /// Tells a popup's adapter whether the window it belongs to has the focus.
    pub(crate) fn set_owner_focus(&mut self, focused: bool) {
        #[cfg(windows)]
        {
            self.win.set_focused(focused);
        }
        #[cfg(target_os = "linux")]
        {
            self.focus.0 = focused;
            self.apply_focus();
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = focused;
        }
    }

    #[cfg(target_os = "linux")]
    fn apply_focus(&mut self) {
        let (window, elsewhere) = self.focus;
        if let LinuxBackend::Active(adapter) = &mut self.backend {
            adapter.update_window_focus_state(window && !elsewhere);
        }
    }

    #[cfg(windows)]
    pub(crate) fn bind_content(&mut self, content: &mut dyn WindowContent) {
        self.win.bind_content(content);
    }

    #[cfg(windows)]
    pub(crate) fn clear_content(&mut self) {
        self.win.clear_content();
    }

    pub(crate) fn process_event(&mut self, window: &Window, event: &WinitEvent) {
        #[cfg(target_os = "linux")]
        {
            if let WinitEvent::Focused(f) = event {
                self.focus.0 = *f;
            }
            if let LinuxBackend::Watching(watcher) = &mut self.backend {
                if watcher.poll_enabled()
                    && let Some(factory) = self.pending_factory.take()
                {
                    let mut adapter = factory();
                    push_linux_bounds(&mut adapter, window, window.inner_size());
                    adapter.update_window_focus_state(self.focus.0);
                    self.backend = LinuxBackend::Active(adapter);
                }
                return;
            }
            if let LinuxBackend::Active(adapter) = &mut self.backend {
                match event {
                    WinitEvent::Moved(_) => {
                        push_linux_bounds(adapter, window, window.inner_size());
                    }
                    WinitEvent::Resized(inner_size) => {
                        push_linux_bounds(adapter, window, *inner_size);
                    }
                    WinitEvent::Focused(is_focused) => {
                        adapter.update_window_focus_state(*is_focused && !self.focus.1);
                    }
                    _ => {}
                }
            }
        }
        #[cfg(windows)]
        {
            if matches!(
                event,
                WinitEvent::ScaleFactorChanged { .. } | WinitEvent::Resized(_)
            ) {
                self.win.set_scale(window.scale_factor());
            }
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (window, event);
        }
    }

    pub(crate) fn set_title(&mut self, title: String) {
        #[cfg(windows)]
        {
            self.win.set_title(title);
        }
        #[cfg(not(windows))]
        if self.window_title != title {
            self.window_title = title;
            if self.active {
                self.needs_full = true;
            }
        }
    }

    /// Handles an AccessKit lifecycle or action event delivered on the UI thread.
    pub(crate) fn handle_event(
        &mut self,
        event: AccessWindowEvent,
        content: &mut dyn WindowContent,
        scale: f64,
    ) -> bool {
        #[cfg(windows)]
        {
            match event {
                AccessWindowEvent::InitialTreeRequested => {
                    self.win.activate(content, scale);
                    false
                }
                AccessWindowEvent::AccessibilityDeactivated => {
                    self.win.deactivate(content);
                    false
                }
                AccessWindowEvent::ActionRequested(req) => {
                    self.win.handle_action(req, content, scale)
                }
            }
        }
        #[cfg(not(windows))]
        match event {
            AccessWindowEvent::InitialTreeRequested => {
                self.active = true;
                self.needs_full = true;
                content.set_access_active(true);
                self.push_update(content, scale);
                false
            }
            AccessWindowEvent::AccessibilityDeactivated => {
                self.active = false;
                self.needs_full = false;
                self.runs.clear();
                self.runs.shrink_to_fit();
                // A popup going quiet says nothing about the window.
                if self.source == Source::Window {
                    content.set_access_active(false);
                }
                false
            }
            AccessWindowEvent::ActionRequested(req) => {
                if let Some(mapped) = map_action_request(req, &self.runs) {
                    let ran = content.perform_access_action(mapped);
                    self.push_update(content, scale);
                    return ran;
                }
                false
            }
        }
    }

    /// Sends changed nodes (or a full tree after activation) if an assistive tool is listening.
    pub(crate) fn push_update(&mut self, content: &mut dyn WindowContent, scale: f64) {
        #[cfg(windows)]
        {
            if !self.win.is_active() {
                return;
            }
            self.win.push_update(content, scale);
            return;
        }
        #[cfg(not(windows))]
        {
            if !self.active {
                return;
            }
            let full = self.needs_full;
            let Some(update) = self.source.take(content, full) else {
                return;
            };
            self.needs_full = false;
            #[cfg(target_os = "linux")]
            if self.focus.1 != update.focus_elsewhere {
                self.focus.1 = update.focus_elsewhere;
                self.apply_focus();
            }
            let title = self.window_title.clone();
            let offset = self.source.offset();
            let runs = &mut self.runs;
            #[cfg(target_os = "linux")]
            if let LinuxBackend::Active(adapter) = &mut self.backend {
                adapter.update_if_active(|| {
                    build_tree_update(update, &title, scale, offset, full, runs)
                });
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (update, title, scale, offset, full, runs);
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn push_linux_bounds(
    adapter: &mut accesskit_unix::Adapter,
    window: &Window,
    inner_size: winit::dpi::PhysicalSize<u32>,
) {
    let outer_pos: (f64, f64) = window
        .outer_position()
        .unwrap_or_default()
        .cast::<f64>()
        .into();
    let outer_size: (f64, f64) = window.outer_size().cast::<f64>().into();
    let inner_pos: (f64, f64) = window
        .inner_position()
        .unwrap_or_default()
        .cast::<f64>()
        .into();
    let inner_size: (f64, f64) = inner_size.cast::<f64>().into();
    adapter.set_root_window_bounds(
        Rect::from_origin_size(outer_pos, outer_size),
        Rect::from_origin_size(inner_pos, inner_size),
    );
}

pub(super) fn build_tree_update(
    update: AccessTreeUpdate,
    window_title: &str,
    scale: f64,
    // Of the window shown in, from the content's top left, in physical pixels.
    offset: (i32, i32),
    full: bool,
    runs: &mut RunIdPool,
) -> TreeUpdate {
    if full {
        runs.clear();
    }
    for removed in &update.removed {
        runs.remove_node(*removed);
    }

    let mut nodes = Vec::with_capacity(update.nodes.len());
    for data in &update.nodes {
        let mut node = Node::new(map_role(data));
        let (left, top) = (f64::from(offset.0), f64::from(offset.1));
        let bounds = Rect::new(
            f64::from(data.bounds.x) * scale - left,
            f64::from(data.bounds.y) * scale - top,
            f64::from(data.bounds.right()) * scale - left,
            f64::from(data.bounds.bottom()) * scale - top,
        );
        node.set_bounds(bounds);

        if data.id == update.root && !window_title.is_empty() {
            node.set_label(window_title);
        } else if data.role == AccessNodeRole::Text && data.value.is_none() {
            // AccessKit reads `Role::Label`'s exposed name from `value`.
            if !data.name.is_empty() {
                node.set_value(data.name.as_str());
            }
        } else if !data.name.is_empty() {
            node.set_label(data.name.as_str());
        }

        if matches!(data.role, AccessNodeRole::Status | AccessNodeRole::Log) {
            node.set_live(Live::Polite);
        }

        if data.state.disabled {
            node.set_disabled();
        }
        if data.state.hidden {
            node.set_hidden();
        }
        if data.state.modal {
            node.set_modal();
        }
        // Items that can be selected say that they are not, too.
        if data.role == AccessNodeRole::ListOption
            || data.role == AccessNodeRole::TreeItem
            || (data.role == AccessNodeRole::Row && data.position_in_set.is_some())
            || data.state.selected
        {
            node.set_selected(data.state.selected);
        }
        if let Some(ctrl) = data.controls {
            node.set_controls(vec![ak_id(ctrl)]);
        }
        if let Some(ad) = data.active_descendant {
            node.set_active_descendant(ak_id(ad));
        }

        set_detail(&mut node, &data.detail);

        if let Some(pos) = data.position_in_set {
            node.set_position_in_set(pos);
        }
        if let Some(size) = data.size_of_set {
            node.set_size_of_set(size);
        }

        if let Some(offset) = data.scroll_offset {
            node.set_scroll_x(f64::from(offset.x));
            node.set_scroll_y(f64::from(offset.y));
            node.set_scroll_x_min(0.0);
            node.set_scroll_y_min(0.0);
        }
        if let Some(max) = data.scroll_max {
            node.set_scroll_x_max(f64::from(max.x));
            node.set_scroll_y_max(f64::from(max.y));
        }

        for action in &data.actions {
            if let Some(ak) = map_action(*action) {
                node.add_action(ak);
            }
        }

        let mut children: Vec<NodeId> = data.children.iter().copied().map(ak_id).collect();
        // A spin button that is typed into has a caret like any text.
        let is_text_input = matches!(
            data.role,
            AccessNodeRole::TextInput | AccessNodeRole::MultilineTextInput
        ) || (data.role == AccessNodeRole::SpinButton
            && data.text_selection.is_some());
        // Password values, selection, and text runs must never leave the process.
        if !data.state.protected {
            if let Some(value) = &data.value {
                node.set_value(value.as_str());
            }
            if is_text_input {
                let text = data.value.as_deref().unwrap_or("");
                let segments = split_spelling_segments(text, &data.invalid_ranges);
                let mut emitted = Vec::with_capacity(segments.len());
                runs.run_origins.retain(|_, (owner, _)| *owner != data.id);
                let mut char_cursor = 0usize;
                for (idx, (range, is_error)) in segments.into_iter().enumerate() {
                    let slice = &text[range.clone()];
                    let run_id = runs.id_for(data.id, idx);
                    let mut run = Node::new(Role::TextRun);
                    run.set_value(slice);
                    run.set_bounds(bounds);
                    run.set_text_direction(TextDirection::LeftToRight);
                    let lengths: Vec<u8> = slice.chars().map(|c| c.len_utf8() as u8).collect();
                    let char_len = lengths.len();
                    run.set_character_lengths(lengths);
                    if is_error {
                        run.set_invalid(Invalid::Spelling);
                        run.set_is_spelling_error();
                    }
                    runs.run_origins.insert(run_id, (data.id, char_cursor));
                    char_cursor += char_len;
                    children.push(run_id);
                    emitted.push((run_id, range));
                    nodes.push((run_id, run));
                }
                if let Some(sel) = data.text_selection
                    && let (Some(anchor), Some(focus)) = (
                        map_text_position(text, &emitted, sel.anchor, sel.anchor > sel.focus),
                        map_text_position(text, &emitted, sel.focus, sel.focus > sel.anchor),
                    )
                {
                    node.set_text_selection(TextSelection { anchor, focus });
                }
                runs.text_runs.insert(data.id);
            } else {
                runs.remove_node(data.id);
            }
        } else {
            runs.remove_node(data.id);
        }

        node.set_children(children);
        nodes.push((ak_id(data.id), node));
    }

    let root_id = ak_id(update.root);
    let focus_id = ak_id(update.focus);
    let tree = full.then(|| TreeInfo::new(root_id));
    TreeUpdate {
        nodes,
        tree,
        tree_id: TreeId::ROOT,
        focus: focus_id,
    }
}

fn byte_to_char_index(text: &str, byte_offset: usize) -> usize {
    let clamped = byte_offset.min(text.len());
    text.char_indices()
        .take_while(|(i, _)| *i < clamped)
        .count()
}

fn split_spelling_segments(
    text: &str,
    invalid: &[(usize, usize)],
) -> Vec<(std::ops::Range<usize>, bool)> {
    if invalid.is_empty() || text.is_empty() {
        return vec![(0..text.len(), false)];
    }
    let mut ranges: Vec<(usize, usize)> = invalid
        .iter()
        .filter_map(|&(s, e)| {
            let s = text.floor_char_boundary(s.min(text.len()));
            let e = text.ceil_char_boundary(e.min(text.len()));
            (s < e).then_some((s, e))
        })
        .collect();
    if ranges.is_empty() {
        return vec![(0..text.len(), false)];
    }
    ranges.sort_unstable();
    let mut out = Vec::new();
    let mut cursor = 0usize;
    for (s, e) in ranges {
        let s = s.max(cursor);
        if s >= e {
            continue;
        }
        if cursor < s {
            out.push((cursor..s, false));
        }
        out.push((s..e, true));
        cursor = e;
    }
    if cursor < text.len() {
        out.push((cursor..text.len(), false));
    }
    out
}

fn map_text_position(
    text: &str,
    runs: &[(NodeId, std::ops::Range<usize>)],
    byte_offset: usize,
    prefer_end: bool,
) -> Option<TextPosition> {
    let offset = byte_offset.min(text.len());
    for (idx, (id, range)) in runs.iter().enumerate() {
        let is_last = idx + 1 == runs.len();
        let in_run = if prefer_end {
            offset > range.start && offset <= range.end
        } else {
            offset >= range.start && offset < range.end
        };
        if in_run || (is_last && offset == range.end) || (idx == 0 && offset == range.start) {
            return Some(TextPosition {
                node: *id,
                character_index: byte_to_char_index(&text[range.clone()], offset - range.start),
            });
        }
    }
    None
}

fn set_detail(node: &mut Node, detail: &AccessDetail) {
    if let Some(count) = detail.row_count {
        node.set_row_count(count);
    }
    if let Some(count) = detail.column_count {
        node.set_column_count(count);
    }
    if let Some(index) = detail.row_index {
        node.set_row_index(index);
    }
    if let Some(index) = detail.column_index {
        node.set_column_index(index);
    }
    match detail.sort {
        Some(AccessSort::Ascending) => node.set_sort_direction(SortDirection::Ascending),
        Some(AccessSort::Descending) => node.set_sort_direction(SortDirection::Descending),
        None => {}
    }
    if let Some(min) = detail.min {
        node.set_min_numeric_value(min);
    }
    if let Some(max) = detail.max {
        node.set_max_numeric_value(max);
    }
    if let Some(now) = detail.now {
        node.set_numeric_value(now);
    }
    if let Some(level) = detail.level {
        node.set_level(level);
    }
    if let Some(expanded) = detail.expanded {
        node.set_expanded(expanded);
    }
}

fn map_role(data: &AccessNodeData) -> Role {
    if data.state.protected {
        return Role::PasswordInput;
    }
    match data.role {
        AccessNodeRole::Window => Role::Window,
        AccessNodeRole::Text => Role::Label,
        AccessNodeRole::ScrollArea => Role::ScrollView,
        AccessNodeRole::Container => Role::GenericContainer,
        AccessNodeRole::Button => Role::Button,
        AccessNodeRole::Checkbox => Role::CheckBox,
        AccessNodeRole::Switch => Role::Switch,
        AccessNodeRole::Slider => Role::Slider,
        AccessNodeRole::TextInput if data.state.multiline => Role::MultilineTextInput,
        AccessNodeRole::TextInput => Role::TextInput,
        AccessNodeRole::MultilineTextInput => Role::MultilineTextInput,
        AccessNodeRole::Link => Role::Link,
        AccessNodeRole::List => Role::List,
        AccessNodeRole::ListItem => Role::ListItem,
        AccessNodeRole::Image => Role::Image,
        AccessNodeRole::Heading => Role::Heading,
        AccessNodeRole::Dialog => Role::Dialog,
        AccessNodeRole::Menu => Role::Menu,
        AccessNodeRole::MenuBar => Role::MenuBar,
        AccessNodeRole::MenuItem => Role::MenuItem,
        AccessNodeRole::Tab => Role::Tab,
        AccessNodeRole::TabList => Role::TabList,
        AccessNodeRole::Group => Role::Group,
        AccessNodeRole::Radio => Role::RadioButton,
        AccessNodeRole::RadioGroup => Role::RadioGroup,
        AccessNodeRole::ProgressBar => Role::ProgressIndicator,
        AccessNodeRole::ComboBox => Role::ComboBox,
        AccessNodeRole::ListBox => Role::ListBox,
        AccessNodeRole::ListOption => Role::ListBoxOption,
        AccessNodeRole::AlertDialog => Role::AlertDialog,
        AccessNodeRole::Status => Role::Status,
        AccessNodeRole::Navigation => Role::Navigation,
        AccessNodeRole::Main => Role::Main,
        AccessNodeRole::Search => Role::Search,
        AccessNodeRole::Tree => Role::Tree,
        AccessNodeRole::TreeItem => Role::TreeItem,
        AccessNodeRole::Log => Role::Log,
        AccessNodeRole::Table => Role::Table,
        AccessNodeRole::Row => Role::Row,
        AccessNodeRole::Cell => Role::Cell,
        AccessNodeRole::ColumnHeader => Role::ColumnHeader,
        AccessNodeRole::Separator => Role::Splitter,
        AccessNodeRole::SpinButton => Role::SpinButton,
        _ => Role::Unknown,
    }
}

fn map_action(action: AccessNodeAction) -> Option<Action> {
    Some(match action {
        AccessNodeAction::Click => Action::Click,
        AccessNodeAction::Focus => Action::Focus,
        AccessNodeAction::ScrollIntoView => Action::ScrollIntoView,
        AccessNodeAction::ScrollUp => Action::ScrollUp,
        AccessNodeAction::ScrollDown => Action::ScrollDown,
        AccessNodeAction::ScrollLeft => Action::ScrollLeft,
        AccessNodeAction::ScrollRight => Action::ScrollRight,
        AccessNodeAction::Increment => Action::Increment,
        AccessNodeAction::Decrement => Action::Decrement,
        AccessNodeAction::SetValue => Action::SetValue,
        AccessNodeAction::SetTextSelection => Action::SetTextSelection,
        AccessNodeAction::ScrollToIndex => return None,
        _ => return None,
    })
}

pub(super) fn map_action_request(
    req: ActionRequest,
    runs: &RunIdPool,
) -> Option<AccessActionRequest> {
    let target = mara_id(req.target_node);
    Some(match req.action {
        Action::Click => AccessActionRequest::Click(target),
        Action::Focus => AccessActionRequest::Focus(target),
        Action::ScrollIntoView => AccessActionRequest::ScrollIntoView(target),
        Action::ScrollUp => AccessActionRequest::ScrollUp(target),
        Action::ScrollDown => AccessActionRequest::ScrollDown(target),
        Action::ScrollLeft => AccessActionRequest::ScrollLeft(target),
        Action::ScrollRight => AccessActionRequest::ScrollRight(target),
        Action::Increment => AccessActionRequest::Increment(target),
        Action::Decrement => AccessActionRequest::Decrement(target),
        Action::SetValue => {
            let value = match req.data {
                Some(ActionData::Value(s)) => s.into_string(),
                Some(ActionData::NumericValue(n)) => n.to_string(),
                _ => return None,
            };
            AccessActionRequest::SetValue { target, value }
        }
        Action::SetTextSelection => {
            let Some(ActionData::SetTextSelection(sel)) = req.data else {
                return None;
            };
            let resolve = |pos: TextPosition| -> (Option<AccessNodeId>, usize) {
                match runs.run_origins.get(&pos.node) {
                    Some(&(owner, char_start)) => (Some(owner), char_start + pos.character_index),
                    None => (None, pos.character_index),
                }
            };
            let (owner_a, anchor) = resolve(sel.anchor);
            let (_, focus) = resolve(sel.focus);
            AccessActionRequest::SetTextSelection {
                target: owner_a.unwrap_or(target),
                anchor,
                focus,
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::host::AccessNodeState;
    use mara_types::{Rect as MRect, SharedStr};

    #[test]
    fn table_and_range_roles_reach_the_system_with_their_numbers() {
        for (role, expected) in [
            (AccessNodeRole::Table, Role::Table),
            (AccessNodeRole::Row, Role::Row),
            (AccessNodeRole::Cell, Role::Cell),
            (AccessNodeRole::ColumnHeader, Role::ColumnHeader),
            (AccessNodeRole::Separator, Role::Splitter),
            (AccessNodeRole::SpinButton, Role::SpinButton),
            (AccessNodeRole::MenuBar, Role::MenuBar),
        ] {
            let mut detail = AccessDetail::default();
            detail.row_count = Some(10);
            detail.column_count = Some(3);
            detail.row_index = Some(4);
            detail.column_index = Some(2);
            detail.sort = Some(AccessSort::Descending);
            (detail.min, detail.max, detail.now) = (Some(1.0), Some(9.0), Some(5.0));
            (detail.level, detail.expanded) = (Some(3), Some(false));
            let data = AccessNodeData {
                id: AccessNodeId(1),
                parent: None,
                children: Vec::new(),
                role,
                name: SharedStr::default(),
                value: None,
                state: AccessNodeState::default(),
                bounds: MRect::default(),
                actions: Vec::new(),
                scroll_offset: None,
                scroll_max: None,
                position_in_set: None,
                size_of_set: None,
                detail,
                text_selection: None,
                controls: None,
                active_descendant: None,
                invalid_ranges: Vec::new(),
            };
            assert_eq!(map_role(&data), expected);
            let mut node = Node::new(expected);
            set_detail(&mut node, &data.detail);
            assert_eq!(node.row_count(), Some(10));
            assert_eq!(node.column_count(), Some(3));
            assert_eq!(node.row_index(), Some(4));
            assert_eq!(node.column_index(), Some(2));
            assert_eq!(node.sort_direction(), Some(SortDirection::Descending));
            assert_eq!(node.min_numeric_value(), Some(1.0));
            assert_eq!(node.max_numeric_value(), Some(9.0));
            assert_eq!(node.numeric_value(), Some(5.0));
            assert_eq!(node.level(), Some(3));
            assert_eq!(node.is_expanded(), Some(false));
        }
    }

    #[test]
    fn password_node_never_emits_value_or_text_run() {
        let mut runs = RunIdPool::default();
        let node = AccessNodeData {
            id: AccessNodeId(42),
            parent: Some(AccessNodeId(1)),
            children: Vec::new(),
            role: AccessNodeRole::TextInput,
            name: SharedStr::from("Password"),
            value: Some(SharedStr::from("hunter2")),
            state: AccessNodeState {
                protected: true,
                ..AccessNodeState::default()
            },
            bounds: MRect::new(0.0, 0.0, 200.0, 32.0),
            actions: vec![AccessNodeAction::Focus],
            scroll_offset: None,
            scroll_max: None,
            position_in_set: None,
            size_of_set: None,
            detail: Default::default(),
            text_selection: Some(mara_scene::host::AccessTextSelection {
                anchor: 1,
                focus: 5,
            }),
            controls: None,
            active_descendant: None,
            invalid_ranges: vec![(0, 3)],
        };
        let update = AccessTreeUpdate {
            nodes: vec![node],
            removed: Vec::new(),
            root: AccessNodeId(1),
            focus: AccessNodeId(42),
            focus_elsewhere: false,
        };
        let built = build_tree_update(update, "Login", 1.0, (0, 0), true, &mut runs);
        assert!(runs.text_runs.is_empty());
        assert_eq!(built.nodes.len(), 1);
        let (_, ak_node) = &built.nodes[0];
        assert_eq!(ak_node.role(), Role::PasswordInput);
        assert_eq!(ak_node.value(), None);
        assert!(ak_node.text_selection().is_none());
        assert!(ak_node.children().is_empty());
    }

    #[test]
    fn composer_spelling_runs_and_selection_map_cleanly() {
        let mut runs = RunIdPool::default();
        let node = AccessNodeData {
            id: AccessNodeId(10),
            parent: Some(AccessNodeId(1)),
            children: Vec::new(),
            role: AccessNodeRole::MultilineTextInput,
            name: SharedStr::from("Message"),
            value: Some(SharedStr::from("Hi teh @Sam")),
            state: AccessNodeState {
                multiline: true,
                ..AccessNodeState::default()
            },
            bounds: MRect::new(0.0, 0.0, 300.0, 48.0),
            actions: vec![AccessNodeAction::Focus, AccessNodeAction::SetValue],
            scroll_offset: None,
            scroll_max: None,
            position_in_set: None,
            size_of_set: None,
            detail: Default::default(),
            text_selection: Some(mara_scene::host::AccessTextSelection {
                anchor: 4,
                focus: 6,
            }),
            controls: Some(AccessNodeId(20)),
            active_descendant: Some(AccessNodeId(21)),
            invalid_ranges: vec![(3, 6)],
        };
        let update = AccessTreeUpdate {
            nodes: vec![node],
            removed: Vec::new(),
            root: AccessNodeId(1),
            focus: AccessNodeId(10),
            focus_elsewhere: false,
        };
        let built = build_tree_update(update, "Chat", 1.0, (0, 0), true, &mut runs);
        assert_eq!(built.nodes.len(), 4);
        assert_eq!(built.nodes[0].1.value(), Some("Hi "));
        assert_eq!(built.nodes[0].1.invalid(), None);
        assert_eq!(built.nodes[1].1.value(), Some("teh"));
        assert_eq!(built.nodes[1].1.invalid(), Some(Invalid::Spelling));
        assert!(built.nodes[1].1.is_spelling_error());
        assert_eq!(built.nodes[2].1.value(), Some(" @Sam"));
        let input = &built.nodes[3].1;
        assert_eq!(input.controls(), &[NodeId(20)]);
        assert_eq!(input.active_descendant(), Some(NodeId(21)));
        let sel = input.text_selection().expect("selection mapped");
        assert_eq!(sel.anchor.node, built.nodes[1].0);
        assert_eq!(sel.anchor.character_index, 1);
        assert_eq!(sel.focus.node, built.nodes[1].0);
        assert_eq!(sel.focus.character_index, 3);
    }

    #[test]
    fn landmarks_trees_and_logs_reach_accesskit_and_a_log_is_read_as_it_grows() {
        let roles = [
            (AccessNodeRole::Navigation, Role::Navigation, None),
            (AccessNodeRole::Main, Role::Main, None),
            (AccessNodeRole::Search, Role::Search, None),
            (AccessNodeRole::Tree, Role::Tree, None),
            (AccessNodeRole::TreeItem, Role::TreeItem, None),
            (AccessNodeRole::Log, Role::Log, Some(Live::Polite)),
        ];
        for (ours, theirs, live) in roles {
            let node = AccessNodeData {
                id: AccessNodeId(7),
                parent: None,
                children: Vec::new(),
                role: ours,
                name: SharedStr::from("Part"),
                value: None,
                state: AccessNodeState::default(),
                bounds: MRect::new(0.0, 0.0, 40.0, 30.0),
                actions: Vec::new(),
                scroll_offset: None,
                scroll_max: None,
                position_in_set: None,
                size_of_set: None,
                detail: Default::default(),
                text_selection: None,
                controls: None,
                active_descendant: None,
                invalid_ranges: Vec::new(),
            };
            let update = AccessTreeUpdate {
                nodes: vec![node],
                removed: Vec::new(),
                root: AccessNodeId(7),
                focus: AccessNodeId(7),
                focus_elsewhere: false,
            };
            let mut runs = RunIdPool::default();
            let built = build_tree_update(update, "App", 1.0, (0, 0), true, &mut runs);
            assert_eq!(built.nodes[0].1.role(), theirs);
            assert_eq!(built.nodes[0].1.live(), live, "{theirs:?}");
        }
    }

    #[test]
    fn a_popups_bounds_are_relative_to_its_own_window() {
        let mut runs = RunIdPool::default();
        let node = AccessNodeData {
            id: AccessNodeId(7),
            parent: None,
            children: Vec::new(),
            role: AccessNodeRole::Window,
            name: SharedStr::default(),
            value: None,
            state: AccessNodeState::default(),
            bounds: MRect::new(20.0, 100.0, 40.0, 30.0),
            actions: Vec::new(),
            scroll_offset: None,
            scroll_max: None,
            position_in_set: None,
            size_of_set: None,
            detail: Default::default(),
            text_selection: None,
            controls: None,
            active_descendant: None,
            invalid_ranges: Vec::new(),
        };
        let update = AccessTreeUpdate {
            nodes: vec![node],
            removed: Vec::new(),
            root: AccessNodeId(7),
            focus: AccessNodeId(7),
            focus_elsewhere: true,
        };
        // The popup window starts 16 pixels right of the content and 150 down.
        let built = build_tree_update(update, "", 2.0, (16, 150), true, &mut runs);
        let bounds = built.nodes[0].1.bounds().expect("bounds");
        assert_eq!(bounds, Rect::new(24.0, 50.0, 104.0, 110.0));
    }
}
