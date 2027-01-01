//! Turning elements into nodes, applying updates, and unmounting.

use super::{
    CanvasBox, Interaction, MountCx, Node, NodeId, NodeKind, NodeUpdate, TextNode, Tree, VideoNode,
};
use crate::cells::Within;
use crate::element::{DrawFn, Element, Kind};
use crate::paint::Painter;
use crate::scroll::ScrollHandle;
use crate::style::{Computed, Setting, StyleParts};
use crate::text::RichText;
use crate::virtual_list::VirtualState;
use mara_reactive::Scope;
use mara_scene::Op;
use mara_types::{Point, Rect, SharedStr};
use rustc_hash::FxHashSet;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

impl Tree {
    pub fn new(root_scope: Scope) -> Self {
        let mut tree = Tree {
            nodes: Default::default(),
            root: NodeId::default(),
            queue: Default::default(),
            style_dirty: true,
            layout_dirty: true,
            paint_dirty: true,
            by_text: Default::default(),
            restructured: Vec::new(),
            access_changed: Cell::new(true),
            removed: false,
            autofocus: None,
            diagnostics: Vec::new(),
            leaf: Default::default(),
            scale: 1.0,
            reduced_motion: false,
            covered: Default::default(),
            animating: Default::default(),
            fits: Default::default(),
            shared: Default::default(),
            sized: Default::default(),
            ordered: Default::default(),
            gaps: Default::default(),
            parts: Default::default(),
            tables: Default::default(),
            containers: Default::default(),
            containers_stale: false,
            driven: Default::default(),
            leaving: Default::default(),
            sticky: false,
            scrolling: Default::default(),
            snapping: Default::default(),
            virtual_lists: Default::default(),
            bounded: Default::default(),
            videos: Default::default(),
            #[cfg(feature = "effects")]
            effects: Default::default(),
            span_fills: Default::default(),
            clip_cache: Default::default(),
            overlay_layer: NodeId::default(),
            overlay_slots: 0,
            popup_areas: Vec::new(),
            popup_square: false,
            popup_wanted: false,
            opened: Vec::new(),
            closed: Vec::new(),
        };
        tree.root = tree.insert(None, root_scope, NodeKind::Root);
        let layer = NodeKind::Fragment { slots: Vec::new() };
        tree.overlay_layer = tree.insert(Some(tree.root), root_scope, layer);
        tree
    }

    /// Puts the app's element into the window node.
    pub fn mount_root(&mut self, element: Element, scope: Scope) {
        let root = self.root;
        let child = self.mount(element, root, scope);
        let layer = self.overlay_layer;
        if let Some(node) = self.nodes.get_mut(root) {
            node.children = vec![child, layer];
        }
        self.restructured.push(root);
    }

    fn insert(&mut self, parent: Option<NodeId>, scope: Scope, kind: NodeKind) -> NodeId {
        self.nodes.insert(Node {
            parent,
            children: Vec::new(),
            layout_children: Vec::new(),
            kind,
            scope,
            base: Vec::new(),
            states: Vec::new(),
            computed: Computed::default(),
            inherited: Rc::default(),
            interaction: Interaction::default(),
            handlers: Vec::new(),
            bounds: Vec::new(),
            layout: taffy::Layout::new(),
            cache: taffy::Cache::new(),
            hoisted: Vec::new(),
            scroll: Point::ZERO,
            scroll_max: Point::ZERO,
            fragment: None,
            reach: None,
            suppressed: false,
            anim: None,
            driven: false,
            tooltip: None,
            scroller: None,
            styled: false,
            exiting: false,
            no_enter: false,
            listed: false,
            resumed: false,
            placed: None,
            style_dirty: true,
            child_style_dirty: false,
            uses_parent_size: false,
            sized: false,
            paint_dirty: true,
            selected: None,
        })
    }

    /// Creates the nodes for `element` under `parent`. `scope` owns their effects.
    pub fn mount(&mut self, element: Element, parent: NodeId, scope: Scope) -> NodeId {
        let Element {
            kind,
            style,
            states,
            children,
            handlers,
            inits,
            autofocus,
            diagnostic,
            #[cfg(debug_assertions)]
            warnings,
            node_ref,
            bounds,
            tooltip,
            scroll_handle,
            part,
        } = element;

        let mut canvas: Option<DrawFn> = None;
        let mut video_tick = None;
        let kind = match kind {
            Kind::Box(layout) => NodeKind::Box(layout),
            Kind::Text(content) => NodeKind::Text(TextNode::new(content)),
            Kind::Image { image, fit } => NodeKind::Image { image, fit },
            Kind::Path(data) => NodeKind::Path(Box::new(data)),
            Kind::Video(data) => {
                let tick = scope.signal(());
                let wake = tick.sender();
                video_tick = Some(tick);
                NodeKind::Video(Box::new(VideoNode {
                    watch: VideoNode::watch(&data.source, &wake),
                    wake,
                    source: data.source,
                    fit: data.fit,
                    mirror: data.mirror,
                    painted: 0,
                }))
            }
            Kind::Canvas(draw) => {
                canvas = draw;
                NodeKind::Canvas {
                    canvas: scope.signal(CanvasBox::default()),
                    ops: Arc::default(),
                    area: Rect::ZERO,
                    text: false,
                }
            }
            Kind::Leaf(view) => NodeKind::Leaf(view),
            Kind::Spacer => NodeKind::Spacer,
            Kind::Divider => NodeKind::Divider,
            Kind::Fragment => NodeKind::Fragment { slots: Vec::new() },
            Kind::Overlay(state) => NodeKind::Overlay(state),
            Kind::VirtualList(spec) => NodeKind::VirtualList(Box::new(VirtualState::new(&spec))),
        };
        // Text children stand in its inline boxes, one each.
        let allowed = match &kind {
            NodeKind::Text(text) => text.content.boxes.len(),
            kind if kind.is_leaf() => 0,
            _ => usize::MAX,
        };
        let mut children = children;
        if children.len() > allowed {
            children.truncate(allowed);
            self.diagnostics.push(SharedStr::from_static(
                "text, image, path and canvas elements cannot take children; use rich_text and inline",
            ));
        }
        self.diagnostics.extend(diagnostic);
        #[cfg(debug_assertions)]
        self.diagnostics.extend(warnings);

        #[cfg(feature = "native-view")]
        let native = match &kind {
            NodeKind::Leaf(view) => view.native_view(),
            _ => None,
        };
        let id = self.insert(Some(parent), scope, kind);
        if let Some(part) = part {
            self.parts.note(parent, id, part);
        }
        #[cfg(feature = "native-view")]
        if let Some(view) = native {
            self.leaf.native.insert(id, view);
        }
        if autofocus {
            self.autofocus = Some(id);
        }

        let mut state_props = Vec::with_capacity(states.len());
        let base = self.start_bindings(id, scope, 0, style);
        for (index, (kind, parts)) in states.into_iter().enumerate() {
            state_props.push((kind, self.start_bindings(id, scope, index + 1, parts)));
        }
        if let Some(node) = self.nodes.get_mut(id) {
            node.base = base;
            node.states = state_props;
            node.handlers = handlers;
            node.tooltip = tooltip;
        }
        self.track_bounds(id, bounds);
        if let Some(reference) = node_ref {
            reference.node.set(Some(id));
        }
        if let Some(handle) = scroll_handle {
            self.attach_scroll_handle(id, scope, handle);
        }

        let cx = MountCx {
            scope,
            node: id,
            queue: &self.queue,
        };
        for init in inits {
            init(&cx);
        }
        if let Some(tick) = video_tick {
            let sink = cx.sink();
            scope.effect(move || {
                tick.get();
                sink.send(NodeUpdate::VideoFrame);
            });
            self.videos.insert(id);
        }
        if let Some(draw) = canvas {
            self.start_canvas(id, scope, draw);
        }

        let children: Vec<NodeId> = children
            .into_iter()
            .map(|child| self.mount(child, id, scope))
            .collect();
        if let Some(node) = self.nodes.get_mut(id) {
            node.children = children;
        }
        self.restructured.push(id);
        self.mark_style(id);
        id
    }

    fn start_bindings(
        &mut self,
        node: NodeId,
        scope: Scope,
        layer: usize,
        parts: StyleParts,
    ) -> Vec<Setting> {
        for (index, binding) in parts.bindings {
            let cx = MountCx {
                scope,
                node,
                queue: &self.queue,
            };
            let sink = cx.sink();
            binding(
                scope,
                Box::new(move |prop| sink.send(NodeUpdate::Setting { layer, index, prop })),
            );
        }
        parts.props
    }

    fn attach_scroll_handle(&mut self, node: NodeId, scope: Scope, handle: ScrollHandle) {
        if let Some(scroller) = self.scroller(node) {
            scroller.handle = Some(handle);
        }
        let cx = MountCx {
            scope,
            node,
            queue: &self.queue,
        };
        let sink = cx.sink();
        scope.effect(move || {
            let waiting = handle.commands.try_with(Vec::clone).unwrap_or_default();
            if !waiting.is_empty() {
                handle.commands.update(Vec::clear);
                for command in waiting {
                    sink.send(NodeUpdate::Scroll(command));
                }
            }
        });
    }

    fn start_canvas(&mut self, node: NodeId, scope: Scope, mut draw: DrawFn) {
        let Some(NodeKind::Canvas { canvas, .. }) = self.nodes.get(node).map(|n| &n.kind) else {
            return;
        };
        let canvas = *canvas;
        let cx = MountCx {
            scope,
            node,
            queue: &self.queue,
        };
        let sink = cx.sink();
        scope.effect(move || {
            let size = canvas.with(|canvas| canvas.size);
            let mut painter = Painter::new(canvas);
            // With no area there is nothing to draw, and old output must go.
            if size.width > 0.0 && size.height > 0.0 {
                draw(&mut painter, size);
            }
            sink.send(NodeUpdate::Canvas(painter.finish()));
        });
    }

    /// Applies everything effects have queued. Returns `false` when there was nothing.
    pub fn apply_updates(&mut self) -> bool {
        let updates = std::mem::take(&mut *self.queue.borrow_mut());
        let any = !updates.is_empty();
        for (id, update) in updates {
            self.apply(id, update);
        }
        self.refresh_layout_children();
        if any && !self.by_text.is_empty() {
            self.read_directions();
        }
        any
    }

    fn apply(&mut self, id: NodeId, update: NodeUpdate) {
        // The node may have been unmounted after the effect ran.
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        match update {
            NodeUpdate::Setting { layer, index, prop } => {
                let list = match layer {
                    0 => Some(&mut node.base),
                    n => node.states.get_mut(n - 1).map(|(_, props)| props),
                };
                if let Some(slot) = list.and_then(|l| l.get_mut(index))
                    && *slot != prop
                {
                    *slot = prop;
                    self.mark_style(id);
                }
            }
            NodeUpdate::Text(content) => {
                if let NodeKind::Text(text) = &mut node.kind
                    && (text.content.text != content || !text.content.spans.is_empty())
                {
                    text.content = content.into();
                    text.invalidate();
                    node.paint_dirty = true;
                    self.invalidate_layout(id);
                }
            }
            NodeUpdate::Rich {
                content,
                elements,
                scope,
            } => self.apply_rich(id, content, elements, scope),
            NodeUpdate::SpanColor {
                span,
                color,
                background,
            } => {
                if let NodeKind::Text(text) = &mut node.kind
                    && let Some(span) = text.content.spans.get_mut(span)
                    && let slot = if background {
                        &mut span.style.background
                    } else {
                        &mut span.style.color
                    }
                    && *slot != Some(color)
                {
                    *slot = Some(color);
                    text.invalidate();
                    // A color is part of a shaped layout but not of its size.
                    self.mark_paint(id);
                }
            }
            NodeUpdate::SpanFills(fills) => {
                let changed = if fills.is_empty() {
                    self.span_fills.remove(&id).is_some()
                } else {
                    self.span_fills.insert(id, fills.clone()) != Some(fills)
                };
                if changed {
                    self.mark_paint(id);
                }
            }
            NodeUpdate::Image(new) => {
                if let NodeKind::Image { image, .. } = &mut node.kind
                    && *image != new
                {
                    let resized = image.size != new.size;
                    *image = new;
                    if resized {
                        node.paint_dirty = true;
                        self.invalidate_layout(id);
                    } else {
                        self.mark_paint(id);
                    }
                }
            }
            NodeUpdate::VideoFrame => {
                if let NodeKind::Video(video) = &node.kind {
                    // Before painting reads the source, so no push is missed.
                    video.watch.rearm();
                    // Its box never depends on the picture: nothing to lay out.
                    self.mark_paint(id);
                }
            }
            NodeUpdate::VideoSource(source) => {
                if let NodeKind::Video(video) = &mut node.kind
                    && video.source != source
                {
                    video.watch = VideoNode::watch(&source, &video.wake);
                    video.source = source;
                    video.painted = u64::MAX;
                    self.mark_paint(id);
                }
            }
            NodeUpdate::Invalidate => {
                node.paint_dirty = true;
                // Out of view nothing paints it again, and the old drawing
                // would keep what it holds, the pixels of a picture say.
                node.fragment = None;
                self.invalidate_layout(id);
            }
            NodeUpdate::Repaint => {
                // As above.
                node.fragment = None;
                self.mark_paint(id);
            }
            NodeUpdate::Canvas(new) => {
                let NodeKind::Canvas {
                    canvas,
                    ops,
                    area,
                    text,
                } = &mut node.kind
                else {
                    return;
                };
                *text = new.text;
                // Its style is only kept up to date while there is text.
                let old_style = new.text
                    && canvas
                        .try_with(|canvas| {
                            canvas
                                .inherited
                                .as_ref()
                                .is_some_and(|had| !Rc::ptr_eq(had, &node.inherited))
                        })
                        .unwrap_or(false);
                let nothing = ops.is_empty() && new.ops.is_empty();
                if !nothing {
                    *ops = Arc::<[Op]>::from(new.ops);
                    *area = new.area;
                }
                if new.starved || old_style {
                    node.redraw_canvas(None);
                }
                if !nothing {
                    self.mark_paint(id);
                }
            }
            NodeUpdate::Slots(slots) => self.apply_slots(id, slots),
            NodeUpdate::Container(size) => self.add_container(id, size),
            NodeUpdate::Overlay(update) => self.apply_overlay(update),
            NodeUpdate::Virtual(update) => self.apply_virtual(id, update),
            NodeUpdate::Share(apply, wish) => apply(self, id, wish),
            NodeUpdate::Scroll(command) => {
                if let Some(scroller) = self.scroller(id) {
                    scroller.commands.push(command);
                    self.paint_dirty = true;
                }
            }
        }
    }

    /// Puts new content into a reactive rich text, replacing its inline
    /// elements.
    fn apply_rich(&mut self, id: NodeId, content: RichText, elements: Vec<Element>, scope: Scope) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let NodeKind::Text(text) = &mut node.kind else {
            return;
        };
        let same = text.content.text == content.text
            && text.content.spans == content.spans
            && text
                .content
                .boxes
                .iter()
                .map(|b| b.index)
                .eq(content.boxes.iter().map(|b| b.index));
        if same && node.children.is_empty() && elements.is_empty() {
            return;
        }
        text.content = content;
        text.invalidate();
        for child in std::mem::take(&mut node.children) {
            self.unmount(child);
        }
        let children: Vec<NodeId> = elements
            .into_iter()
            .map(|element| self.mount(element, id, scope))
            .collect();
        if let Some(node) = self.nodes.get_mut(id) {
            node.children = children;
        }
        self.restructure(id);
    }

    pub fn unmount(&mut self, id: NodeId) {
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            if self.nodes.get(id).is_some_and(|n| n.listed) {
                self.keep_picture(id);
            }
            let Some(node) = self.nodes.remove(id) else {
                continue;
            };
            self.leaf.forget(id);
            #[cfg(feature = "native-view")]
            self.leaf.native.remove(&id);
            if let NodeKind::Fragment { slots } = node.kind {
                for slot in slots {
                    slot.scope.dispose();
                }
            }
            self.animating.remove(&id);
            self.scrolling.remove(&id);
            self.snapping.remove(&id);
            self.virtual_lists.remove(&id);
            self.videos.remove(&id);
            #[cfg(feature = "effects")]
            self.effects.forget(id);
            self.span_fills.remove(&id);
            self.clip_cache.remove(&id);
            self.sized.remove(&crate::layout::sized_key(id));
            self.bounded.remove(&id);
            self.containers.remove(&id);
            self.tables.remove(id);
            self.parts.forget(id);
            node.bounds.iter().for_each(|b| b.set(None));
            stack.extend(node.children);
        }
        self.removed = true;
    }

    /// A fragment's child list changed.
    pub(super) fn restructure(&mut self, id: NodeId) {
        self.restructured.push(id);
        self.mark_layout(id);
        self.mark_paint(id);
    }

    pub(super) fn refresh_layout_children(&mut self) {
        let dirty = std::mem::take(&mut self.restructured);
        // Many fragments can share one box, which is flattened once.
        let mut done = FxHashSet::default();
        for mut id in dirty {
            // A fragment's contents belong to the nearest box above it.
            while let Some(node) = self.nodes.get(id) {
                if !matches!(node.kind, NodeKind::Fragment { .. }) {
                    break;
                }
                match node.parent {
                    Some(parent) => id = parent,
                    None => break,
                }
            }
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if matches!(node.kind, NodeKind::Fragment { .. }) || !done.insert(id) {
                continue;
            }
            let mut flat = Vec::new();
            if !node.kind.is_leaf() {
                self.flatten(&node.children, &mut flat);
            }
            if let Some(node) = self.nodes.get_mut(id)
                && node.layout_children != flat
            {
                node.layout_children = flat;
                if Within::of(&node.kind) == Within::Cells {
                    self.tables.stale = true;
                    self.style_dirty = true;
                }
                self.mark_layout(id);
            }
        }
    }

    /// Replaces fragments by their contents.
    pub fn flatten(&self, children: &[NodeId], out: &mut Vec<NodeId>) {
        for &child in children {
            // Overlays are laid out and painted on their own.
            if child == self.overlay_layer {
                continue;
            }
            match self.nodes.get(child) {
                Some(node) if matches!(node.kind, NodeKind::Fragment { .. }) => {
                    self.flatten(&node.children, out);
                }
                Some(_) => out.push(child),
                None => {}
            }
        }
    }
}
