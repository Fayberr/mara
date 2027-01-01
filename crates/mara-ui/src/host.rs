//! What a [`Ui`] does for text input and timed repaints: input method and
//! clipboard events, the input method area, and waking up for leaves.

use crate::anim::Motion;
use crate::events::{Event, EventKind};
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;
use mara_scene::host::HostRequest;
use mara_types::{ClipboardImage, ImeEvent, Point, Rect, SharedStr};
use std::time::Instant;

impl Ui {
    /// Returns whether a handler used the event.
    pub(crate) fn ime(&mut self, ime: ImeEvent) -> bool {
        let focus = self.input.focus;
        match &ime {
            ImeEvent::Preedit(text, _) if !text.is_empty() => self.input.composing = focus,
            // An emptied composition ends here, unless focus has moved: then
            // the commit that may follow still belongs to the old place.
            ImeEvent::Preedit(..) if self.input.composing == focus => self.input.composing = None,
            ImeEvent::Commit(_) => {
                if let Some(owner) = self.input.composing.take()
                    && Some(owner) != focus
                {
                    return false;
                }
            }
            ImeEvent::Disabled => self.input.composing = None,
            _ => {}
        }
        let Some(focus) = focus else {
            return false;
        };
        let mut event = Event {
            ime: Some(ime),
            ..Event::default()
        };
        self.dispatch(focus, EventKind::Ime, &mut event).ran
    }

    /// Delivers the clipboard to whoever asked for it, or to the focused
    /// element when nobody did. An answer for a requester that can no longer
    /// take it is dropped.
    pub(crate) fn paste(&mut self, text: Option<SharedStr>) -> bool {
        let target = match self.input.paste_requests.pop_front() {
            Some(requester) => Some(requester).filter(|&r| self.can_receive(r)),
            None => self.input.focus,
        };
        let (Some(target), Some(text)) = (target, text) else {
            return false;
        };
        let mut event = Event {
            pasted: Some(text),
            ..Event::default()
        };
        self.dispatch(target, EventKind::Paste, &mut event).ran
    }

    /// Delivers a clipboard picture to whoever asked for it.
    pub(crate) fn paste_image(&mut self, image: Option<ClipboardImage>) -> bool {
        let target = self
            .input
            .image_requests
            .pop_front()
            .filter(|&r| self.can_receive(r));
        let (Some(target), Some(image)) = (target, image) else {
            return false;
        };
        let mut event = Event {
            pasted_image: Some(image),
            ..Event::default()
        };
        self.dispatch(target, EventKind::PasteImage, &mut event).ran
    }

    /// Moves focus where a handler asked to.
    pub(crate) fn apply_requested_focus(&mut self, from_keyboard: bool) {
        if let Some(mut node) = self.input.requested_focus.take()
            && self.can_receive(node)
        {
            node = self.focus_target(node);
            self.set_focus(Some(node), from_keyboard);
            // Arrow keys may move focus out of view, as Tab does.
            if from_keyboard {
                self.reveal(node, None, true);
            }
        }
    }

    /// What takes the keyboard when a box is asked to: itself if it can, else
    /// the first control inside it.
    pub(crate) fn focus_target(&self, id: NodeId) -> NodeId {
        if self.focusable(id) {
            id
        } else {
            self.first_focusable(id).unwrap_or(id)
        }
    }

    fn first_focusable(&self, id: NodeId) -> Option<NodeId> {
        let children = &self.tree.nodes.get(id)?.layout_children;
        children.iter().find_map(|&child| {
            if self.focusable(child) {
                Some(child)
            } else {
                self.first_focusable(child)
            }
        })
    }

    /// Leaves stop blinking and animating while the window is in the background,
    /// so they are painted again when that changes.
    pub(crate) fn set_window_focused(&mut self, focused: bool) {
        if self.tree.leaf.window_blurred != focused {
            return;
        }
        self.tree.leaf.window_blurred = !focused;
        self.dirty_leaves();
    }

    /// Leaves pause animations while no part of the window is visible, and
    /// resume when it becomes visible again.
    pub(crate) fn set_window_occluded(&mut self, occluded: bool) {
        if self.tree.leaf.window_occluded == occluded {
            return;
        }
        self.tree.leaf.window_occluded = occluded;
        self.dirty_leaves();
        #[cfg(feature = "effects")]
        self.repaint_timed_effects();
        // Painting does not run while nothing is seen, so sources are told
        // now; the repaint afterwards shows their newest pictures.
        let videos: Vec<NodeId> = self.tree.videos.iter().copied().collect();
        for id in videos {
            match self.tree.nodes.get(id).map(|n| &n.kind) {
                Some(NodeKind::Video(video)) if occluded => video.watch.set_visible(false),
                _ => self.tree.mark_paint(id),
            }
        }
    }

    pub(crate) fn dirty_leaves(&mut self) {
        let leaves: Vec<NodeId> = self
            .tree
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.kind, NodeKind::Leaf(_)))
            .map(|(id, _)| id)
            .collect();
        for id in leaves {
            self.tree.mark_paint(id);
        }
    }

    /// Marks leaves whose time has come to be painted again.
    pub(crate) fn wake_leaves(&mut self, now: Instant) {
        let mut due: Vec<NodeId> = self.tree.leaf.frames.drain().collect();
        due.extend(
            self.tree
                .leaf
                .wakes
                .iter()
                .filter(|&(_, &at)| at <= now)
                .map(|(&id, _)| id),
        );
        for id in due {
            self.tree.leaf.wakes.remove(&id);
            self.tree.mark_paint(id);
        }
    }

    pub(crate) fn leaf_motion(&self) -> Motion {
        if !self.tree.leaf.frames.is_empty() {
            return Motion::Moving;
        }
        // Reported as a time even when already past: the host draws at once
        // then, and `now` here may run ahead of the frames that set the wake.
        self.tree
            .leaf
            .wakes
            .values()
            .min()
            .map_or(Motion::Still, |&at| Motion::Waiting(at))
    }

    /// The focused element if it is written in, and where in the view its caret is.
    pub(crate) fn field_with_caret(&self) -> Option<(NodeId, Rect)> {
        self.input.focus.and_then(|focus| {
            let (&id, &inside) = self
                .tree
                .leaf
                .ime
                .iter()
                .find(|(id, _)| self.tree.path_to(**id).contains(&focus))?;
            let layout = self.tree.nodes.get(id)?.layout;
            let bounds = self.bounds(id)?;
            let origin = Point::new(
                bounds.x + layout.border.left + layout.padding.left,
                bounds.y + layout.border.top + layout.padding.top,
            );
            let caret = Rect::new(
                origin.x + inside.x,
                origin.y + inside.y,
                inside.width,
                inside.height,
            );
            Some((focus, caret))
        })
    }

    /// Tells the host where the input method window belongs, when that changes.
    pub(crate) fn sync_ime_area(&mut self) {
        let area = self.field_with_caret().map(|(_, caret)| caret);
        if area != self.ime_area {
            self.ime_area = area;
            let zoom = self.zoom;
            let area =
                area.map(|a| Rect::new(a.x * zoom, a.y * zoom, a.width * zoom, a.height * zoom));
            self.requests.push(HostRequest::SetImeArea(area));
        }
    }
}
