//! Elements whose content depends on the size they got (container queries).
//!
//! The size of such an element never comes from its content, so what is built
//! for a size cannot change that size, and layout cannot go in circles. The
//! content is built once the size is known, in the same update, before anything
//! is painted.

use crate::element::{BoxLayout, Element, IntoElement, Kind};
use crate::layout::{LayoutTree, content_size};
use crate::tree::{MountCx, NodeId, NodeKind, NodeUpdate, Slot, Tree};
use crate::views::fragment;
use mara_reactive::{Memo, Scope, Signal, with_owner};
use mara_types::{SharedStr, Size};
use taffy::{LayoutInput, LayoutPartialTree, SizingMode};

/// A column whose content depends on the width it got.
///
/// The closure runs once, with the width inside the padding in logical pixels.
/// Read it in styles, [`show`](crate::show) or [`dynamic`](crate::dynamic):
/// they follow it before a frame shows, so the old state is never seen at the
/// new width.
///
/// The content may depend on the width, and the width never depends on the
/// content. It comes from the parent, as in a column that stretches its
/// children, or from [`width`](crate::Styled::width) and
/// [`grow`](crate::Styled::grow). Without any of these it is zero. The height
/// is that of the content, as usual.
///
/// ```
/// use mara_ui::prelude::*;
/// let card = by_width(|width| {
///     row()
///         .wrap(true)
///         .gap(8.0)
///         .child(text("Title"))
///         .child(show(move || width.get() >= 300.0, |_| text("Details")))
/// });
/// ```
pub fn by_width<E: IntoElement>(view: impl FnOnce(Memo<f32>) -> E + 'static) -> Element {
    build(BoxLayout::ByWidth, |scope, size| {
        view(scope.memo(move || size.get().unwrap_or_default().width))
    })
}

/// Like [`by_width`], for content that depends on the height too. Neither side
/// comes from the content, so the height has to be given as well: by the
/// parent, with [`height`](crate::Styled::height) or with
/// [`grow`](crate::Styled::grow).
///
/// ```
/// use mara_ui::prelude::*;
/// let pane = by_size(|size| {
///     dynamic(move |_| match size.get() {
///         size if size.width > size.height => row().child("Beside"),
///         _ => column().child("Below"),
///     })
/// })
/// .grow(1.0);
/// ```
pub fn by_size<E: IntoElement>(view: impl FnOnce(Memo<Size>) -> E + 'static) -> Element {
    build(BoxLayout::BySize, |scope, size| {
        view(scope.memo(move || size.get().unwrap_or_default()))
    })
}

fn build<E: IntoElement>(
    layout: BoxLayout,
    view: impl FnOnce(Scope, Signal<Option<Size>>) -> E + 'static,
) -> Element {
    Element::new(Kind::Box(layout)).child(fragment(move |cx: &MountCx| {
        let sink = cx.sink();
        let owner = cx.scope;
        let size = owner.signal(None);
        sink.send(NodeUpdate::Container(size));
        let mut view = Some(view);
        owner.effect(move || {
            if size.with(Option::is_none) {
                return;
            }
            let Some(view) = view.take() else {
                return;
            };
            let scope = owner.child_scope();
            let slot = Slot::new(1, 1, scope, move || {
                with_owner(scope, || view(scope, size).into_element())
            });
            sink.send(NodeUpdate::Slots(vec![slot]));
        });
    }))
}

impl BoxLayout {
    /// Whether the width, and the height, are kept apart from the content.
    fn held(self) -> (bool, bool) {
        match self {
            Self::ByWidth => (true, false),
            Self::BySize => (true, true),
            _ => (false, false),
        }
    }
}

impl LayoutTree<'_> {
    /// Settles the sides that must not come from the content, where neither
    /// the parent nor the style says how long they are.
    pub(crate) fn hold_container(&self, id: taffy::NodeId, inputs: &mut LayoutInput) {
        use taffy::{MaybeResolve, ResolveOrZero};
        let NodeKind::Box(layout) = self.tree.nodes[NodeId::from_taffy(id)].kind else {
            return;
        };
        let held = layout.held();
        let known = inputs.known_dimensions;
        if !(held.0 && known.width.is_none() || held.1 && known.height.is_none()) {
            return;
        }
        let style = self.style(id);
        let parent = inputs.parent_size;
        let calc = |handle, basis| self.resolve_calc_value(handle, basis);
        let edges = style.padding.resolve_or_zero(parent.width, calc)
            + style.border.resolve_or_zero(parent.width, calc);
        let edges = edges.sum_axes();
        // The parent asks for the size of the content alone: there is none.
        let styled = inputs.sizing_mode == SizingMode::InherentSize;
        let size = match styled {
            true => style.size.maybe_resolve(parent, calc),
            false => taffy::Size::NONE,
        };
        let min = style.min_size.maybe_resolve(parent, calc);
        let max = style.max_size.maybe_resolve(parent, calc);
        let bounded = |length: f32, min: Option<f32>, max: Option<f32>, edge: f32| {
            if !styled {
                return length.max(edge);
            }
            let length = max.map_or(length, |max| length.min(max));
            min.map_or(length, |min| length.max(min)).max(edge)
        };
        let ratio = style.aspect_ratio.filter(|_| styled);
        let height = known.height.or(size.height);
        let width = known.width.or(size.width);
        if held.0 && known.width.is_none() {
            let length = size.width.or(height.zip(ratio).map(|(h, ratio)| h * ratio));
            let length = bounded(length.unwrap_or(0.0), min.width, max.width, edges.width);
            inputs.known_dimensions.width = Some(length);
        }
        if held.1 && known.height.is_none() {
            let length = size.height.or(width.zip(ratio).map(|(w, ratio)| w / ratio));
            let length = bounded(length.unwrap_or(0.0), min.height, max.height, edges.height);
            inputs.known_dimensions.height = Some(length);
        }
    }

    /// Whether the content of a container is still to be built.
    pub(crate) fn container_pending(&self, id: NodeId) -> bool {
        let waits = |size: &Signal<Option<Size>>| size.try_with(Option::is_none) == Some(true);
        self.tree.containers.get(&id).is_some_and(waits)
    }
}

impl Tree {
    /// `id` is the fragment inside the container.
    pub(crate) fn add_container(&mut self, id: NodeId, size: Signal<Option<Size>>) {
        if let Some(parent) = self.nodes.get(id).and_then(|node| node.parent) {
            self.containers.insert(parent, size);
            self.containers_stale = true;
        }
    }

    /// Tells containers the size they got. Returns whether any of them changed,
    /// and with it possibly the content and the layout.
    ///
    /// Overlays are laid out twice, freely and then in the room they have, so
    /// containers in them wait for the second one (`overlays`).
    ///
    /// A container inside one that changed waits too: its own size is about to
    /// change, and what it shows would be built for a size that never lasts.
    pub(crate) fn report_containers(&mut self, overlays: bool) -> bool {
        if !self.containers_stale {
            return false;
        }
        let mut changed = Vec::new();
        for (&id, seen) in &self.containers {
            let node = &self.nodes[id];
            let NodeKind::Box(kind) = node.kind else {
                continue;
            };
            let (_, height) = kind.held();
            let size = Size::new(
                content_size(&node.layout).width,
                match height {
                    true => content_size(&node.layout).height,
                    false => 0.0,
                },
            );
            if seen.try_with(|seen| *seen != Some(size)) == Some(true) {
                changed.push((id, *seen, size));
            }
        }
        let mut waiting = false;
        let mut now = Vec::new();
        for &(id, seen, size) in &changed {
            match self.container_place(id, |above| changed.iter().any(|c| c.0 == above)) {
                Place::Inside => waiting = true,
                Place::Overlay if !overlays => waiting = true,
                Place::Window | Place::Overlay => now.push((seen, size)),
            }
        }
        self.containers_stale = waiting || !now.is_empty();
        for &(seen, size) in &now {
            seen.set(Some(size));
        }
        !now.is_empty()
    }

    /// Leaves containers with what they told last, so that the window rests.
    pub(crate) fn stop_containers(&mut self) {
        self.containers_stale = false;
        let message = SharedStr::from(
            "by_width or by_size: the size of the element follows from what it told its content, \
             so it never settles",
        );
        if !self.diagnostics.contains(&message) {
            self.diagnostics.push(message);
        }
    }

    fn container_place(&self, id: NodeId, changed: impl Fn(NodeId) -> bool) -> Place {
        let mut place = Place::Window;
        let mut next = Some(id);
        while let Some((at, node)) = next.and_then(|id| Some((id, self.nodes.get(id)?))) {
            if at != id && changed(at) {
                place = Place::Inside;
            }
            if matches!(node.kind, NodeKind::Overlay(_)) && place == Place::Window {
                place = Place::Overlay;
            }
            next = node.parent;
        }
        place
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Window,
    Overlay,
    /// In a container that changes as well.
    Inside,
}
