//! Tooltips: an overlay that opens after the pointer or keyboard focus has
//! rested on an element.

use super::{Anchor, NodeRef, Overlay, OverlayPort, start};
use crate::anim::Motion;
use crate::element::{Element, IntoElement};
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_reactive::{Scope, Signal, with_owner};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The delay before a tooltip appears, unless another is given.
pub(crate) const DELAY: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub(crate) struct Tooltip {
    pub view: Rc<dyn Fn(Scope) -> Element>,
    pub delay: Duration,
}

impl Tooltip {
    pub fn new<E: IntoElement + 'static>(
        delay: Duration,
        view: impl Fn(Scope) -> E + 'static,
    ) -> Self {
        Self {
            view: Rc::new(move |cx| view(cx).into_element()),
            delay,
        }
    }
}

/// The tooltip that is waiting or showing.
#[derive(Default)]
pub(crate) struct TooltipState {
    node: Option<NodeId>,
    /// The delay counts from the first frame after pointing at the node.
    waiting: Option<Duration>,
    due: Option<Instant>,
    open: Option<Signal<bool>>,
}

impl Ui {
    /// Called with the nodes under the pointer, or the keyboard focus.
    pub(crate) fn tooltip_over(&mut self, path: &[NodeId]) {
        let found = self.tooltip_host(path);
        if found == self.tooltip.node {
            return;
        }
        self.tooltip_close();
        self.tooltip.node = found;
        self.tooltip.waiting = found.and_then(|n| {
            let tooltip = self.tree.nodes.get(n)?.tooltip.as_ref()?;
            Some(tooltip.delay)
        });
    }

    /// Whether a long press on `node` has a tooltip to show.
    pub(crate) fn has_tooltip(&self, node: NodeId) -> bool {
        self.tooltip_host(&self.tree.path_to(node)).is_some()
    }

    /// Shows the tooltip of `node` without waiting.
    pub(crate) fn tooltip_now(&mut self, node: NodeId) {
        self.tooltip_close();
        self.tooltip.node = self.tooltip_host(&self.tree.path_to(node));
        let now = (self.clock)();
        self.tooltip.due = Some(now);
        self.tooltip_tick(now);
    }

    /// The innermost of `path` with a tooltip.
    fn tooltip_host(&self, path: &[NodeId]) -> Option<NodeId> {
        path.iter().rev().copied().find(|&n| {
            self.tree
                .nodes
                .get(n)
                .is_some_and(|n| n.tooltip.is_some() && !n.exiting)
        })
    }

    /// Hides the tooltip, and keeps it hidden until something else is pointed at.
    pub(crate) fn tooltip_close(&mut self) {
        self.tooltip.waiting = None;
        self.tooltip.due = None;
        // The overlay disposes what this opening created once it is closing.
        if let Some(open) = self.tooltip.open.take() {
            open.set(false);
        }
    }

    /// What the host has to wake up for.
    pub(crate) fn tooltip_motion(&self, now: Instant) -> Motion {
        match (self.tooltip.waiting, self.tooltip.due) {
            (Some(_), _) => Motion::Moving,
            (None, Some(due)) => Motion::at(due, now),
            (None, None) => Motion::Still,
        }
    }

    /// Opens the tooltip once its delay has passed.
    pub(crate) fn tooltip_tick(&mut self, now: Instant) {
        if let Some(delay) = self.tooltip.waiting.take() {
            // A delay too long to add up never ends.
            self.tooltip.due = now.checked_add(delay);
        }
        if self.tooltip.due.is_none_or(|due| now < due) {
            return;
        }
        self.tooltip.due = None;
        let Some(id) = self.tooltip.node else {
            return;
        };
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        let (Some(tooltip), true) = (node.tooltip.clone(), node.scope.is_alive()) else {
            return;
        };
        let record = node.scope.child_scope();
        let open = record.signal(true);
        let anchor = record.signal(Some(id));
        let mut options = Overlay::tooltip();
        options.anchor = Anchor::Node(NodeRef { node: anchor });
        if let Some(port) = with_owner(record, mara_reactive::use_context::<OverlayPort>) {
            start(
                &port,
                record,
                Some(record),
                open,
                options,
                None,
                tooltip.view.clone(),
            );
            self.tooltip.open = Some(open);
        }
    }
}
