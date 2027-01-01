//! Hit testing, event dispatch, focus and scrolling.

mod alt;
mod guard;
mod keyboard;
mod pointer;
pub(crate) mod touch;

use crate::events::{Callback, Event, EventKind};
use crate::paint::DisplayList;
use crate::scroll::bar::BarPart;
use crate::tree::{NodeId, NodeKind, Tree};
use crate::ui::Ui;
use mara_reactive::{batch, with_owner};
use mara_scene::Cursor;
use mara_scene::host::HostRequest;
use mara_types::{Point, PointerButton, PointerId, PointerType, Size};
use std::collections::VecDeque;
use std::time::Instant;

#[derive(Clone, Copy)]
pub(crate) struct LastClick {
    node: NodeId,
    at: Instant,
    position: Point,
    count: u32,
}

/// A primary button held down. Only its release can click.
#[derive(Clone, Copy)]
pub(crate) struct Press {
    pub pointer: PointerId,
    pub node: NodeId,
    /// The link under the pointer then.
    pub link: Option<u64>,
}

/// A node that holds a pointer until the button it took it with goes up.
#[derive(Clone, Copy)]
pub(crate) struct Capture {
    pub pointer: PointerId,
    pub node: NodeId,
    pub button: PointerButton,
}

#[derive(Default)]
pub(crate) struct InputState {
    /// Where the mouse or pen is while it is over the window.
    pointer: Option<Point>,
    /// From the root to the node under the pointer.
    pub(crate) hover: Vec<NodeId>,
    /// From the root to the node under a dragged OS file.
    pub(crate) file_hover: Vec<NodeId>,
    /// From the root to the node under a dragged data payload.
    pub(crate) data_hover: Vec<NodeId>,
    /// Element that initiated the active outgoing drag.
    pub(crate) drag_source: Option<NodeId>,
    pub(crate) active: Vec<NodeId>,
    pub(crate) press: Option<Press>,
    pub(crate) capture: Option<Capture>,
    pub(crate) focus: Option<NodeId>,
    /// The last input was a key, so focus that moves should show.
    pub(crate) keyboard_last: bool,
    last_click: Option<LastClick>,
    cursor: Cursor,
    pointer_type: PointerType,
    /// For the click count of pointer downs.
    pub(crate) last_press: Option<LastClick>,
    /// Who asked for the clipboard, oldest first: each request gets one
    /// answer. Unmounted nodes stay listed so that their answer is dropped
    /// instead of going to someone else.
    pub(crate) paste_requests: VecDeque<NodeId>,
    pub(crate) image_requests: VecDeque<NodeId>,
    /// Where an input method composition is being typed.
    pub(crate) composing: Option<NodeId>,
    /// Focus asked for by a handler, applied after the event.
    pub(crate) requested_focus: Option<NodeId>,
    /// A handler asked for no element to have the keyboard.
    pub(crate) requested_blur: bool,
    pub(crate) alt: alt::AltTap,
    /// Where a handler asked for the context menu.
    pub(crate) requested_context: Option<mara_types::Point>,
}

impl InputState {
    /// Forgets nodes that were unmounted.
    pub(crate) fn prune(&mut self, tree: &Tree) {
        let alive = |id: &NodeId| tree.nodes.contains_key(*id);
        self.hover.retain(alive);
        self.file_hover.retain(alive);
        self.data_hover.retain(alive);
        self.drag_source = self.drag_source.filter(alive);
        self.active.retain(alive);
        self.press = self.press.filter(|p| alive(&p.node));
        self.capture = self.capture.filter(|c| alive(&c.node));
        self.focus = self.focus.filter(alive);
        self.last_click = self.last_click.filter(|c| alive(&c.node));
        self.last_press = self.last_press.filter(|c| alive(&c.node));
        self.requested_focus = self.requested_focus.filter(alive);
    }

    pub(crate) fn reset_clicks(&mut self) {
        self.last_click = None;
        self.last_press = None;
    }
}

impl DisplayList {
    /// The topmost node at `point`, in window coordinates.
    pub(crate) fn hit(&self, point: Point) -> Option<NodeId> {
        self.items.iter().rev().find_map(|item| {
            let local = item.inverse.transform_point(point)?;
            if !item.shape.contains(local) {
                return None;
            }
            let mut clip = item.clip;
            while let Some(c) = clip.and_then(|i| self.clips.get(i as usize)) {
                if !c.contains(c.inverse.transform_point(point)?) {
                    return None;
                }
                clip = c.parent;
            }
            Some(item.node)
        })
    }

    /// The scrollbar part at `point`, if a scrollbar is the topmost thing there.
    pub(crate) fn part_at(&self, point: Point) -> Option<(NodeId, BarPart)> {
        self.items.iter().rev().find_map(|item| {
            let local = item.inverse.transform_point(point)?;
            item.shape
                .contains(local)
                .then(|| item.part.map(|part| (item.node, part)))
        })?
    }

    /// `point` relative to the node's top left corner, undoing transforms.
    pub(crate) fn local(&self, node: NodeId, point: Point) -> Option<Point> {
        let item = self.items.iter().find(|i| i.node == node)?;
        let p = item.inverse.transform_point(point)?;
        Some(Point::new(p.x - item.shape.rect.x, p.y - item.shape.rect.y))
    }
}

impl Ui {
    /// The link under `point` if `node` is a text element with links.
    pub(crate) fn link_under(&self, node: NodeId, point: Point) -> Option<u64> {
        let data = self.tree.nodes.get(node)?;
        let NodeKind::Text(text) = &data.kind else {
            return None;
        };
        let ending = data.inherited.text.options.as_ref();
        let ends_in_link = ending.is_some_and(
            |o| matches!(&o.ending, Some(mara_text::TextEnding::Text(_, s)) if s.link.is_some()),
        );
        let linked = ends_in_link || text.content.spans.iter().any(|s| s.style.link.is_some());
        if data.inherited.disabled || !linked {
            return None;
        }
        let local = self.display.local(node, point)?;
        let inset = data.layout;
        text.shown()?.link_at(Point::new(
            local.x - inset.border.left - inset.padding.left,
            local.y - inset.border.top - inset.padding.top,
        ))
    }
}

/// What a dispatch did.
#[derive(Default)]
pub(crate) struct Dispatched {
    /// At least one handler ran.
    pub ran: bool,
    /// The node whose handler asked for the pointer.
    pub capture: Option<NodeId>,
}

impl Ui {
    /// Blur, leave and cancel also run on disabled elements: they undo state
    /// from before the element was disabled.
    fn run_handler(
        &mut self,
        node: NodeId,
        run: &Callback,
        event: &mut Event,
        kind: EventKind,
    ) -> bool {
        let cleanup = matches!(
            kind,
            EventKind::Blur | EventKind::PointerLeave | EventKind::PointerCancel
        );
        let Some(data) = self.tree.nodes.get(node) else {
            return false;
        };
        let scope = data.scope;
        if (data.inherited.disabled && !cleanup) || !scope.is_alive() {
            return false;
        }
        event.local = self
            .display
            .local(node, event.position)
            .unwrap_or(event.position);
        event.size = Size::new(data.layout.size.width, data.layout.size.height);
        event.rtl = data.is_rtl();
        event.time = Some((self.clock)());
        // A handler that dispatches into itself is not possible, but a panic
        // inside one must not poison the next event.
        let Ok(mut run) = run.try_borrow_mut() else {
            return false;
        };
        with_owner(scope, || batch(|| (*run)(event)));
        drop(run);
        if let Some(text) = event.copy.take() {
            self.requests.push(HostRequest::WriteClipboard(text));
        }
        if std::mem::take(&mut event.paste_requested) {
            self.input.paste_requests.push_back(node);
            self.requests.push(HostRequest::ReadClipboard);
        }
        if std::mem::take(&mut event.image_requested) {
            self.input.image_requests.push_back(node);
            self.requests.push(HostRequest::ReadClipboardImage);
        }
        if std::mem::take(&mut event.copy_selection) {
            self.selection.copy_requested = true;
        }
        if std::mem::take(&mut event.context_requested) {
            self.input.requested_context = Some(event.position);
        }
        if let Some(handle) = event.focus_kept.take() {
            handle.0.set(self.input.focus);
        }
        if let Some(target) = event.focus_requested.take() {
            self.input.requested_focus = Some(target);
            self.input.requested_blur = false;
        }
        if std::mem::take(&mut event.blur_requested) {
            self.input.requested_focus = None;
            self.input.requested_blur = true;
        }
        if let Some(drag) = event.drag_request.take() {
            self.input.drag_source = Some(node);
            self.requests.push(HostRequest::StartDrag(drag));
        }
        true
    }

    /// Capture handlers from the root down, then the others from `target` up.
    pub(crate) fn dispatch(
        &mut self,
        target: NodeId,
        kind: EventKind,
        event: &mut Event,
    ) -> Dispatched {
        let path = self.tree.path_to(target);
        let mut calls: Vec<(NodeId, Callback)> = Vec::new();
        let down = path.iter().map(|&id| (id, true));
        let up = path.iter().rev().map(|&id| (id, false));
        for (id, capture) in down.chain(up) {
            if let Some(node) = self.tree.nodes.get(id) {
                calls.extend(
                    node.handlers
                        .iter()
                        .filter(|h| h.kind == kind && h.capture == capture)
                        .map(|h| (id, h.run.clone())),
                );
            }
        }
        let mut done = Dispatched::default();
        let mut stopped_at = None;
        for (node, run) in calls {
            // Other handlers on the stopping node still run.
            if stopped_at.is_some_and(|at| at != node) {
                break;
            }
            done.ran |= self.run_handler(node, &run, event, kind);
            if event.stopped {
                stopped_at = Some(node);
            }
            if event.capture_requested && done.capture.is_none() {
                done.capture = Some(node);
            }
        }
        done
    }

    /// For events that do not travel: enter, leave, focus and blur.
    pub(crate) fn notify(&mut self, node: NodeId, kind: EventKind, event: &mut Event) {
        let Some(data) = self.tree.nodes.get(node) else {
            return;
        };
        let calls: Vec<Callback> = data
            .handlers
            .iter()
            .filter(|h| h.kind == kind)
            .map(|h| h.run.clone())
            .collect();
        for run in calls {
            self.run_handler(node, &run, event, kind);
        }
    }

    /// Updates a state flag and restyles only if the node styles that state.
    pub(crate) fn set_flag(&mut self, id: NodeId, set: impl FnOnce(&mut crate::tree::Interaction)) {
        let Some(node) = self.tree.nodes.get_mut(id) else {
            return;
        };
        set(&mut node.interaction);
        if !node.states.is_empty() {
            self.tree.mark_style(id);
        }
    }
}
