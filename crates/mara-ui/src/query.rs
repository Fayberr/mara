//! Looking things up in a mounted tree, for test drivers and tools.

use crate::style::Role;
use crate::text::without_soft_hyphens;
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;
use mara_types::{Point, Rect, SharedStr};

impl Ui {
    /// Every node in tree order.
    fn walk(&self) -> impl Iterator<Item = NodeId> + '_ {
        let mut stack = vec![self.tree.root];
        std::iter::from_fn(move || {
            let id = stack.pop()?;
            if let Some(node) = self.tree.nodes.get(id) {
                stack.extend(node.children.iter().rev());
            }
            Some(id)
        })
    }

    /// The first element with this `test_id`.
    pub fn find(&self, test_id: &str) -> Option<NodeId> {
        self.find_all(test_id).next()
    }

    /// Every element with this `test_id`, in tree order.
    pub fn find_all<'a>(&'a self, test_id: &'a str) -> impl Iterator<Item = NodeId> + 'a {
        self.walk().filter(move |&id| {
            self.tree
                .nodes
                .get(id)
                .is_some_and(|n| n.computed.meta.test_id.as_deref() == Some(test_id))
        })
    }

    /// The first text element showing exactly `text`. Soft hyphens do not count.
    pub fn find_text(&self, text: &str) -> Option<NodeId> {
        self.walk().find(|&id| {
            matches!(
                self.tree.nodes.get(id).map(|n| &n.kind),
                Some(NodeKind::Text(node)) if without_soft_hyphens(&node.content.text) == text
            )
        })
    }

    /// All text inside an element, concatenated.
    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            if let Some(node) = self.tree.nodes.get(id) {
                if let NodeKind::Text(text) = &node.kind {
                    out.push_str(&text.content.text);
                }
                stack.extend(node.children.iter().rev());
            }
        }
        out
    }

    /// The window-space bounding box in logical pixels, after transforms and
    /// scrolling, as of the last frame. `None` for unknown ids.
    pub fn bounds(&self, id: NodeId) -> Option<Rect> {
        let node = self.tree.nodes.get(id)?;
        if let Some(item) = self.display.items.iter().find(|i| i.node == id) {
            return Some(crate::paint::project_rect(
                item.forward,
                item.shape.rect,
                item.shape.rect,
            ));
        }
        // Not hittable (invisible or off screen): place it as painting would.
        let size = node.layout.size;
        self.tree
            .window_rect(id)
            .or(Some(Rect::new(0.0, 0.0, size.width, size.height)))
    }

    pub fn role(&self, id: NodeId) -> Option<Role> {
        self.tree.nodes.get(id)?.computed.meta.role
    }

    pub fn aria_label(&self, id: NodeId) -> Option<SharedStr> {
        self.tree.nodes.get(id)?.computed.meta.label.clone()
    }

    pub fn aria_value(&self, id: NodeId) -> Option<SharedStr> {
        self.tree.nodes.get(id)?.computed.meta.value.clone()
    }

    pub fn is_disabled(&self, id: NodeId) -> bool {
        self.tree
            .nodes
            .get(id)
            .is_some_and(|n| n.inherited.disabled)
    }

    /// The element with keyboard focus.
    pub fn focused(&self) -> Option<NodeId> {
        self.input.focus
    }

    /// Whether the pointer is over the element or one of its children.
    pub fn is_hovered(&self, id: NodeId) -> bool {
        self.input.hover.contains(&id)
    }

    /// How far a scroll container is scrolled from the start of its content.
    pub fn scroll_offset(&self, id: NodeId) -> Option<Point> {
        self.tree
            .nodes
            .get(id)
            .map(|n| n.reflect_scroll_x(n.scroll))
    }

    /// The largest offset the container's content allows.
    pub fn scroll_max(&self, id: NodeId) -> Option<Point> {
        self.tree.nodes.get(id).map(|n| n.scroll_max)
    }

    /// Scrolls a container, clamped to its content. Takes effect on the next frame.
    pub fn set_scroll_offset(&mut self, id: NodeId, offset: Point) {
        let offset = (self.tree.nodes.get(id)).map_or(offset, |n| n.reflect_scroll_x(offset));
        self.tree.scroll_to(id, offset, false);
    }

    /// Paints again with every cache thrown away. Tests compare the result with
    /// the incremental one.
    #[doc(hidden)]
    pub fn repaint_from_scratch(&mut self, now: std::time::Instant) {
        for (_, node) in &mut self.tree.nodes {
            node.fragment = None;
            node.reach = None;
        }
        self.tree.paint_dirty = true;
        mara_scene::host::WindowContent::frame(self, now);
    }

    /// Forgets the last click, so that the next one does not count as its
    /// second. For test drivers, whose gestures may follow each other at once.
    #[doc(hidden)]
    pub fn reset_click_count(&mut self) {
        self.input.reset_clicks();
    }

    /// The root node of the mounted tree.
    pub fn root(&self) -> NodeId {
        self.tree.root
    }

    /// Direct children of a node in tree order.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.tree
            .nodes
            .get(id)
            .map_or(&[], |n| n.children.as_slice())
    }

    /// The parent of a node, if any.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.tree.nodes.get(id)?.parent
    }

    /// The `test_id` set on a node, if any.
    pub fn test_id(&self, id: NodeId) -> Option<SharedStr> {
        self.tree.nodes.get(id)?.computed.meta.test_id.clone()
    }

    /// The text owned directly by a text node (not descendants).
    pub fn node_text(&self, id: NodeId) -> Option<&str> {
        match &self.tree.nodes.get(id)?.kind {
            NodeKind::Text(text) => Some(text.content.text.as_str()),
            _ => None,
        }
    }

    /// Whether a node is visible (not hidden by `visible(false)` or cut off inline).
    pub fn is_visible(&self, id: NodeId) -> bool {
        self.tree
            .nodes
            .get(id)
            .is_some_and(|n| n.inherited.visible && !n.suppressed)
    }

    /// Whether a node has keyboard-visible focus.
    pub fn is_focus_visible(&self, id: NodeId) -> bool {
        self.tree
            .nodes
            .get(id)
            .is_some_and(|n| n.interaction.focus_visible)
    }

    /// Whether a node is a fragment (a virtual container with no box of its own).
    pub fn is_fragment(&self, id: NodeId) -> bool {
        matches!(
            self.tree.nodes.get(id).map(|n| &n.kind),
            Some(NodeKind::Fragment { .. })
        )
    }

    /// Whether a node can receive focus.
    pub fn is_focusable(&self, id: NodeId) -> bool {
        self.focusable(id)
    }

    /// Whether a node scrolls on either axis.
    pub fn is_scrollable(&self, id: NodeId) -> bool {
        self.tree.nodes.get(id).is_some_and(|n| {
            let overflow = n.computed.layout.overflow;
            overflow.x == taffy::style::Overflow::Scroll
                || overflow.y == taffy::style::Overflow::Scroll
        })
    }

    /// Whether a node was drawn in the last frame's hit-test display list.
    pub fn is_rendered(&self, id: NodeId) -> bool {
        self.display.items.iter().any(|i| i.node == id)
    }
}
