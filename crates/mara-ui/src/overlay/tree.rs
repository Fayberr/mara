//! The overlay layer of the node tree: opening, closing, sizing and placing.

use super::measure::TOOLTIP_WIDTH;
use super::place::{place, place_in};
use super::popup::area_for;
use super::{Anchor, NodeRef, Overlay};
use crate::element::{Element, Kind};
use crate::sticky;
use crate::style::{StateKind, StateStyle, Styled};
use crate::tree::{Node, NodeId, NodeKind, Slot, Tree};
use mara_reactive::{Scope, Signal};
use mara_types::{Affine, Homography, Point, Rect, Size};

pub(crate) struct OpenOverlay {
    /// The same for every opening of one overlay, so reopening turns its exit around.
    pub key: u64,
    pub options: Overlay,
    pub open: Signal<bool>,
    /// A scope made for this opening only, disposed when it closes.
    pub record: Option<Scope>,
    /// The node holding the declarative overlay, whose element is the anchor.
    pub containing: Option<NodeId>,
    pub scope: Scope,
    pub build: Box<dyn FnOnce() -> Element>,
}

pub(crate) enum OverlayUpdate {
    Open(Box<OpenOverlay>),
    Close(u64),
}

/// An overlay that just closed, until focus has been dealt with.
pub(crate) struct ClosedOverlay {
    pub root: NodeId,
    /// Where focus was when it opened.
    pub previous_focus: Option<NodeId>,
    /// Whether to go back there if nothing has focus. An overlay that never
    /// had it must not pull it away from where the user left it.
    pub held_focus: bool,
}

/// What the root node of one overlay knows.
#[derive(Clone)]
pub(crate) struct OverlayState {
    pub key: u64,
    pub options: Overlay,
    pub open: Signal<bool>,
    pub record: Option<Scope>,
    /// The anchor element, for anchors that are elements.
    pub anchor: Option<NodeId>,
    /// The element it was declared in, or its anchor: what it takes its direction from.
    pub opener: Option<NodeId>,
    /// Top left corner of the overlay in the window.
    pub position: Point,
    /// The content's size when only the window limits it.
    pub natural: Size,
    /// Focus to give back on closing.
    pub previous_focus: Option<NodeId>,
    /// Focus has not been moved inside yet.
    pub wants_focus: bool,
    /// Shown in a window of its own, within `area`. Kept once set, so that
    /// content shrinking does not move it back and forth.
    pub popup: bool,
    /// The screen area it is placed within while a popup.
    pub area: Rect,
    /// Dismissed because its window moved or lost focus: no longer painted,
    /// without an exit animation.
    pub vanished: bool,
}

impl Tree {
    pub fn apply_overlay(&mut self, update: OverlayUpdate) {
        let layer = self.overlay_layer;
        let Some(NodeKind::Fragment { slots }) = self.nodes.get(layer).map(|n| &n.kind) else {
            return;
        };
        let live: Vec<(u64, u64)> = slots
            .iter()
            .filter(|s| !s.leaving)
            .filter_map(|s| Some((s.id, s.identity.serial()?)))
            .collect();
        match update {
            OverlayUpdate::Open(open) => {
                let mut next: Vec<Slot> = live.iter().map(|&(id, _)| Slot::keep(id)).collect();
                self.overlay_slots += 1;
                let id = self.overlay_slots;
                let (key, scope) = (open.key, open.scope);
                let anchor = match open.options.anchor {
                    Anchor::Node(node) => node.get(),
                    Anchor::Parent => open.containing.and_then(|n| self.box_above(n)),
                    Anchor::Point(_) | Anchor::Window => None,
                };
                let state = OverlayState {
                    key,
                    options: open.options,
                    open: open.open,
                    record: open.record,
                    anchor,
                    opener: anchor.or(open.containing),
                    position: Point::ZERO,
                    natural: Size::ZERO,
                    previous_focus: None,
                    wants_focus: open.options.take_focus,
                    popup: false,
                    area: Rect::ZERO,
                    vanished: false,
                };
                let build = open.build;
                next.push(Slot::new(id, key, scope, move || {
                    root_element(state, build())
                }));
                self.apply_slots(layer, next);
                // Where focus was before anything inside can grab it.
                self.opened.push(key);
            }
            OverlayUpdate::Close(key) => {
                let Some(root) = self.overlay_roots().into_iter().find(|&r| {
                    self.overlay_state(r)
                        .is_some_and(|s| s.key == key && !self.nodes[r].exiting)
                }) else {
                    return;
                };
                if let Some(state) = self.overlay_state(root) {
                    let record = state.record;
                    self.closed.push(ClosedOverlay {
                        root,
                        previous_focus: state.previous_focus,
                        held_focus: state.options.take_focus,
                    });
                    // Frees what one imperative opening created.
                    if let Some(record) = record {
                        record.dispose();
                    }
                }
                let next: Vec<Slot> = live
                    .iter()
                    .filter(|&&(_, identity)| identity != key)
                    .map(|&(id, _)| Slot::keep(id))
                    .collect();
                self.apply_slots(layer, next);
            }
        }
    }

    /// The nearest node at or above `id` that is a box.
    fn box_above(&self, id: NodeId) -> Option<NodeId> {
        let mut next = Some(id);
        while let Some(node) = next.and_then(|n| self.nodes.get(n)) {
            if !matches!(node.kind, NodeKind::Fragment { .. }) {
                return next;
            }
            next = node.parent;
        }
        None
    }

    /// The root nodes of all overlays, bottom first, including leaving ones.
    pub fn overlay_roots(&self) -> Vec<NodeId> {
        self.nodes
            .get(self.overlay_layer)
            .map_or_else(Vec::new, |layer| layer.children.clone())
    }

    pub fn overlay_state(&self, root: NodeId) -> Option<&OverlayState> {
        match self.nodes.get(root).map(|n| &n.kind) {
            Some(NodeKind::Overlay(state)) => Some(state),
            _ => None,
        }
    }

    pub fn overlay_state_mut(&mut self, root: NodeId) -> Option<&mut OverlayState> {
        match self.nodes.get_mut(root).map(|n| &mut n.kind) {
            Some(NodeKind::Overlay(state)) => Some(state),
            _ => None,
        }
    }

    /// The window rectangle of a node's border box, as painting places it.
    pub fn window_rect(&self, id: NodeId) -> Option<Rect> {
        self.nodes.get(id)?;
        let mut placing = Placing::default();
        let mut rect = None;
        for step in self.path_to(id) {
            let node = self.nodes.get(step)?;
            if !matches!(node.kind, NodeKind::Fragment { .. }) {
                rect = Some(placing.enter(node));
            }
        }
        rect.map(|r| placing.to_window(r))
    }

    /// The anchor rectangle of an overlay, if it is anchored to something.
    fn anchor_visibility(&mut self, root: NodeId, window: Size) -> AnchorVisibility {
        let Some(state) = self.overlay_state(root) else {
            return AnchorVisibility::Unbounded;
        };
        let (anchor_kind, cached) = (state.options.anchor, state.anchor);
        let id = match anchor_kind {
            Anchor::Point(p) => return AnchorVisibility::Visible(Rect::new(p.x, p.y, 0.0, 0.0)),
            Anchor::Window => return AnchorVisibility::Unbounded,
            Anchor::Parent => match cached {
                Some(id) => id,
                None => return AnchorVisibility::Unmounted,
            },
            // The reference may have been attached after the overlay opened.
            Anchor::Node(node) => match cached.or_else(|| node.get()) {
                Some(id) => {
                    if cached.is_none()
                        && let Some(state) = self.overlay_state_mut(root)
                    {
                        state.anchor = Some(id);
                    }
                    id
                }
                None => return AnchorVisibility::Unbounded,
            },
        };
        if !self.nodes.contains_key(id) {
            return AnchorVisibility::Unmounted;
        }
        if !self.is_present(id) {
            return AnchorVisibility::Hidden;
        }
        let path = self.path_to(id);
        let mut placing = Placing::default();
        let mut clip_min_x = 0.0_f32;
        let mut clip_min_y = 0.0_f32;
        let mut clip_max_x = window.width;
        let mut clip_max_y = window.height;
        let mut anchor_rect = None;
        for (idx, step) in path.iter().copied().enumerate() {
            let Some(node) = self.nodes.get(step) else {
                return AnchorVisibility::Unmounted;
            };
            if matches!(node.kind, NodeKind::Fragment { .. }) {
                continue;
            }
            if let NodeKind::Overlay(state) = &node.kind {
                let area = match state.popup {
                    true => state.area,
                    false => Rect::new(0.0, 0.0, window.width, window.height),
                };
                clip_min_x = area.x;
                clip_min_y = area.y;
                clip_max_x = area.right();
                clip_max_y = area.bottom();
            }
            let here = placing.enter(node);
            if idx + 1 == path.len() {
                anchor_rect = Some(placing.to_window(here));
                break;
            }
            let overflow = node.computed.layout.overflow;
            if overflow.x != taffy::style::Overflow::Visible
                || overflow.y != taffy::style::Overflow::Visible
            {
                let border = crate::layout::frame(&node.layout);
                let inner = Rect::new(
                    here.x + border.left,
                    here.y + border.top,
                    (here.width - border.left - border.right).max(0.0),
                    (here.height - border.top - border.bottom).max(0.0),
                );
                let clipped = placing.to_window(inner);
                if overflow.x != taffy::style::Overflow::Visible {
                    clip_min_x = clip_min_x.max(clipped.x);
                    clip_max_x = clip_max_x.min(clipped.right());
                }
                if overflow.y != taffy::style::Overflow::Visible {
                    clip_min_y = clip_min_y.max(clipped.y);
                    clip_max_y = clip_max_y.min(clipped.bottom());
                }
            }
        }
        let Some(rect) = anchor_rect else {
            return AnchorVisibility::Unmounted;
        };
        if clip_max_x <= clip_min_x || clip_max_y <= clip_min_y {
            return AnchorVisibility::Hidden;
        }
        let x_visible = if rect.width > 0.0 {
            rect.right() > clip_min_x && rect.x < clip_max_x
        } else {
            rect.x >= clip_min_x && rect.x <= clip_max_x
        };
        let y_visible = if rect.height > 0.0 {
            rect.bottom() > clip_min_y && rect.y < clip_max_y
        } else {
            rect.y >= clip_min_y && rect.y <= clip_max_y
        };
        if x_visible && y_visible {
            AnchorVisibility::Visible(rect)
        } else {
            AnchorVisibility::Hidden
        }
    }

    /// Moves each anchored overlay beside its anchor and matches its visibility
    /// to its opener. One that does not fit into the window becomes a popup in
    /// `areas`, if there are any. Returns roots whose size limits changed and
    /// need another layout.
    pub fn place_overlays(&mut self, window: Size) -> Vec<Resize> {
        let mut resize = Vec::new();
        let roots = self.overlay_roots();
        // Popups lie above the window, so nothing under a dialog can be one.
        let covered = roots.iter().rposition(|&r| {
            self.nodes.get(r).is_some_and(|n| !n.exiting)
                && self.overlay_state(r).is_some_and(|s| {
                    s.options.anchor == Anchor::Window && s.options.modal && !s.vanished
                })
        });
        let bounds = Rect::new(0.0, 0.0, window.width, window.height);
        let mut popups: Vec<Rect> = Vec::new();
        for (index, root) in roots.into_iter().enumerate() {
            let Some(state) = self.overlay_state(root) else {
                continue;
            };
            let mut options = state.options;
            options.placement = options.placement.resolve(self.nodes[root].is_rtl());
            if options.anchor == Anchor::Window || state.vanished {
                continue;
            }
            let (natural, open, was_popup) = (state.natural, state.open, state.popup);
            let mut anchor = match self.anchor_visibility(root, window) {
                AnchorVisibility::Visible(rect) => {
                    self.set_suppressed(root, false);
                    rect
                }
                AnchorVisibility::Unbounded => {
                    self.set_suppressed(root, false);
                    Rect::new(options.margin, options.margin, 0.0, 0.0)
                }
                AnchorVisibility::Hidden => {
                    self.set_suppressed(root, true);
                    continue;
                }
                AnchorVisibility::Unmounted => {
                    self.set_suppressed(root, true);
                    open.set(false);
                    continue;
                }
            };
            if let Some(vrect) = options
                .vertical_anchor
                .and_then(NodeRef::get)
                .and_then(|id| self.window_rect(id))
            {
                anchor.y = vrect.y;
                anchor.height = vrect.height;
            }
            let inside = place(
                anchor,
                natural,
                window,
                options.placement,
                options.gap,
                options.margin,
            );
            let size = self.nodes[root].layout.size;
            let shown = Size::new(size.width, size.height);
            // Without areas the window is all there is to measure against:
            // note what it squeezes or cannot hold.
            let room = |side: f32| side - 2.0 * options.margin - 0.5;
            self.popup_wanted |= self.popup_areas.is_empty()
                && !options.inside
                && covered.is_none_or(|covered| index > covered)
                && (!inside.fits
                    || !within(bounds, anchor)
                    || natural.width >= room(window.width)
                    || natural.height >= room(window.height)
                    || (options.passive && room(window.width) < TOOLTIP_WIDTH));
            let may_leave = !self.popup_areas.is_empty()
                && !options.inside
                && covered.is_none_or(|covered| index > covered);
            let popup = may_leave
                && (was_popup
                    || !inside.fits
                    || !within(bounds, anchor)
                    || self.anchored_in_popup(root)
                    || {
                        let spot = Rect::new(inside.position.x, inside.position.y, 0.0, 0.0);
                        let own = Rect::new(spot.x, spot.y, natural.width, natural.height);
                        popups.iter().any(|p| p.intersect(own).is_some())
                    });
            let within_area = match popup {
                true => area_for(&self.popup_areas, anchor),
                false => bounds,
            };
            let placed = place_in(
                anchor,
                natural,
                within_area,
                options.placement,
                options.gap,
                options.margin,
            );
            // The position for the size it has now.
            let now = place_in(
                anchor,
                shown,
                within_area,
                options.placement,
                options.gap,
                options.margin,
            );
            if popup {
                popups.push(Rect::new(
                    now.position.x,
                    now.position.y,
                    shown.width,
                    shown.height,
                ));
            }
            let min_width = if options.match_width {
                anchor.width
            } else {
                0.0
            };
            // A popup has the screen's width to use, but keeps the width it
            // was measured at, or wrapped text would spread across it.
            let max = match popup {
                true => Size::new(natural.width.min(placed.max.width), placed.max.height),
                false => placed.max,
            };
            let layout = &self.nodes[root].computed.layout;
            let wanted_max = taffy::geometry::Size {
                width: taffy::style::LengthPercentageAuto::length(max.width),
                height: taffy::style::LengthPercentageAuto::length(max.height),
            };
            let wanted_min = if options.match_width {
                taffy::style::LengthPercentageAuto::length(min_width)
            } else {
                layout.min_size.width
            };
            if layout.max_size != wanted_max || layout.min_size.width != wanted_min {
                resize.push(Resize {
                    root,
                    max,
                    min_width,
                    popup,
                });
            }
            if let Some(state) = self.overlay_state_mut(root)
                && (state.position != now.position
                    || state.popup != popup
                    || state.area != within_area)
            {
                state.position = now.position;
                state.popup = popup;
                state.area = within_area;
                self.paint_dirty = true;
            }
        }
        resize
    }

    /// Hides or shows an overlay whose anchor left or came back into view.
    fn set_suppressed(&mut self, root: NodeId, suppressed: bool) {
        if let Some(node) = self.nodes.get_mut(root)
            && node.suppressed != suppressed
        {
            node.suppressed = suppressed;
            self.paint_dirty = true;
            self.access_changed.set(true);
        }
    }

    /// Whether the anchor of an overlay is itself inside a popup.
    fn anchored_in_popup(&self, root: NodeId) -> bool {
        let Some(anchor) = self.overlay_state(root).and_then(|s| s.anchor) else {
            return false;
        };
        self.path_to(anchor)
            .into_iter()
            .any(|n| self.overlay_state(n).is_some_and(|s| s.popup))
    }
}

/// An overlay whose size limits changed.
pub(crate) struct Resize {
    pub root: NodeId,
    pub max: Size,
    pub min_width: f32,
    pub popup: bool,
}

fn within(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.right() <= outer.right() + 0.5
        && inner.bottom() <= outer.bottom() + 0.5
}

/// Whether an overlay's anchor is currently visible on screen.
enum AnchorVisibility {
    /// Not anchored to a specific element (or an unattached `NodeRef`).
    Unbounded,
    Visible(Rect),
    Hidden,
    Unmounted,
}

/// The overlay's own box around the content.
fn root_element(state: OverlayState, content: Element) -> Element {
    let options = state.options;
    let mut root = Element::new(Kind::Overlay(Box::new(state)));
    if let Some(scrim) = options.scrim {
        root = root.bg(scrim);
    }
    if options.anchor == Anchor::Window {
        // The content is centered in what a keyboard on the screen leaves free.
        root = root.padding_bottom_rx(crate::safe_area::docked_keyboard);
    }
    // A covering overlay fades as a whole.
    if options.scrim.is_some() {
        for kind in [StateKind::Enter, StateKind::Exit] {
            let style = StateStyle::default().opacity(0.0);
            root.states.push((kind, style.parts));
        }
    }
    if options.passive {
        root = root.pointer_events(false);
    }
    root.children.push(content);
    root
}

/// How far a walk from the root has got in turning layout into window
/// coordinates.
#[derive(Clone, Copy)]
pub(crate) struct Placing {
    origin: Point,
    matrix: Homography,
    /// The view of the nearest scroll container above, inside its border.
    view: Option<Rect>,
    /// Where the children of the node last entered may stick. `None` for the
    /// rows of a virtual list, which stay where they are.
    content: Option<Rect>,
}

impl Default for Placing {
    fn default() -> Self {
        Self {
            origin: Point::ZERO,
            matrix: Homography::IDENTITY,
            view: None,
            content: None,
        }
    }
}

impl Placing {
    /// How far `node`, which layout put at `rect`, is moved to stay in view.
    fn held(&self, node: &Node, rect: Rect) -> Point {
        match (self.view, self.content, node.computed.paint.sticky()) {
            (Some(view), Some(content), Some(insets)) => {
                let within = content.inset(sticky::margins(node));
                sticky::offset(rect, within, view, insets)
            }
            _ => Point::ZERO,
        }
    }

    /// The same for the next node to [`enter`](Self::enter).
    pub fn holds(&self, node: &Node) -> Point {
        let at = Point::new(
            self.origin.x + node.layout.location.x,
            self.origin.y + node.layout.location.y,
        );
        let size = node.layout.size;
        self.held(node, Rect::new(at.x, at.y, size.width, size.height))
    }

    /// As if the node last entered were scrolled `by` further.
    pub fn scrolled(mut self, by: Point) -> Self {
        let back = Point::new(-by.x, -by.y);
        self.origin = Point::new(self.origin.x + back.x, self.origin.y + back.y);
        self.content = self.content.map(|content| content.translate(back));
        self
    }

    /// Steps down into `node`, which is not a fragment, and returns its border
    /// box before transforms.
    pub fn enter(&mut self, node: &Node) -> Rect {
        if let NodeKind::Overlay(state) = &node.kind {
            *self = Self::default();
            self.origin = state.position;
        }
        let mut here = Rect::new(
            self.origin.x + node.layout.location.x,
            self.origin.y + node.layout.location.y,
            node.layout.size.width,
            node.layout.size.height,
        );
        let by = self.held(node, here);
        here = here.translate(by);
        if let Some(anim) = &node.anim {
            let shift = anim.offset();
            self.matrix = self.matrix * Affine::translate(shift.x, shift.y).into();
        }
        if node.computed.paint.has_transform() {
            self.matrix = self.matrix * crate::paint::local_transform(&node.computed.paint, here);
        }
        let pulled = node.pulled();
        self.origin = Point::new(
            here.x - node.scroll.x - pulled.x,
            here.y - node.scroll.y - pulled.y,
        );
        if sticky::scrolls(node) {
            self.view = Some(here.inset(crate::layout::frame(&node.layout)));
        }
        self.content = (self.view.is_some() && !matches!(node.kind, NodeKind::VirtualList(_)))
            .then(|| sticky::content_box(node, self.origin));
        here
    }

    /// Where the box [`enter`](Self::enter) returned ends up in the window.
    pub fn to_window(self, rect: Rect) -> Rect {
        crate::paint::project_rect(self.matrix, rect, rect)
    }
}
