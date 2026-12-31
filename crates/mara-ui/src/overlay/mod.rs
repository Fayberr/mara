//! Overlays: content above everything else in the window, such as popovers,
//! menus, dialogs and tooltips. This is the mechanism; styled widgets are built
//! on it elsewhere.

mod input;
mod measure;
mod place;
pub(crate) mod popup;
pub(crate) mod tooltip;
mod tree;

pub use place::Placement;
pub(crate) use tree::{ClosedOverlay, OverlayState, OverlayUpdate, Placing, Resize};

use crate::element::{Element, IntoElement, Kind};
use crate::tree::{MountCx, NodeId, NodeUpdate, Queue};
use mara_reactive::{Scope, Signal, untrack, use_context, with_owner};
use mara_types::{Color, Point};
use std::cell::Cell;
use std::rc::Rc;

/// Points at an element once it is mounted, to anchor overlays or to scroll to.
/// Make one with [`cx.node_ref()`](OverlayExt::node_ref).
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn toolbar(cx: Scope) -> Element {
///     let button = cx.node_ref();
///     let open = cx.signal(false);
///     row()
///         .child(row().node_ref(button).on_click(move || open.set(true)).child("Share"))
///         .child(overlay(open, Overlay::popover().anchor(button), |_| {
///             column().padding(8.0).bg(Color::WHITE).child("Copy link")
///         }))
/// }
/// # let ui = Ui::new(toolbar, UiConfig::default());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeRef {
    pub(crate) node: Signal<Option<NodeId>>,
}

impl NodeRef {
    /// The element, once mounted. It may have been removed since.
    pub fn get(self) -> Option<NodeId> {
        self.node.try_with(|id| *id).flatten()
    }
}

/// What an overlay is placed against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    /// The element that contains the [`overlay`] in the view.
    Parent,
    Node(NodeRef),
    Point(Point),
    /// The overlay covers the window and centers its content.
    Window,
}

/// How an overlay behaves and where it goes.
///
/// ```
/// use mara_ui::prelude::*;
///
/// let menu = Overlay::popover().placement(Placement::BottomStart).modal(true);
/// let dialog = Overlay::dialog().dismiss_on_outside_press(false);
/// let context_menu = Overlay::at(Point::new(120.0, 80.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlay {
    pub(crate) anchor: Anchor,
    pub(crate) vertical_anchor: Option<NodeRef>,
    pub(crate) direction_from: Option<NodeRef>,
    pub(crate) placement: Placement,
    pub(crate) gap: f32,
    pub(crate) margin: f32,
    pub(crate) match_width: bool,
    pub(crate) dismiss_outside: bool,
    pub(crate) dismiss_escape: bool,
    pub(crate) take_focus: bool,
    pub(crate) trap_focus: bool,
    pub(crate) modal: bool,
    pub(crate) scrim: Option<Color>,
    pub(crate) passive: bool,
    pub(crate) inside: bool,
}

impl Default for Overlay {
    fn default() -> Self {
        Self::popover()
    }
}

impl Overlay {
    /// Below the element containing it. Closes on an outside press or Escape
    /// and takes keyboard focus while open.
    pub const fn popover() -> Overlay {
        Overlay {
            anchor: Anchor::Parent,
            vertical_anchor: None,
            direction_from: None,
            placement: Placement::Bottom,
            gap: 4.0,
            margin: 8.0,
            match_width: false,
            dismiss_outside: true,
            dismiss_escape: true,
            take_focus: true,
            trap_focus: false,
            modal: false,
            scrim: None,
            passive: false,
            inside: false,
        }
    }

    /// Centered over a darkened window that nothing behind can be used
    /// through, with Tab kept inside. Fades in and out.
    pub const fn dialog() -> Overlay {
        let mut o = Overlay::popover();
        o.anchor = Anchor::Window;
        o.trap_focus = true;
        o.modal = true;
        o.scrim = Some(Color::rgba8(0, 0, 0, 102));
        o
    }

    /// Opens at a point of the window, such as where the pointer was right
    /// clicked.
    pub const fn at(point: Point) -> Overlay {
        let mut o = Overlay::popover();
        o.anchor = Anchor::Point(point);
        o.placement = Placement::BottomStart;
        o.gap = 0.0;
        o
    }

    /// Covers the window without dimming or blocking it, is never dismissed
    /// and does not take focus, for notifications. Nothing in it can be used
    /// except what sets `pointer_events(true)`.
    pub const fn layer() -> Overlay {
        let mut o = Overlay::popover();
        o.anchor = Anchor::Window;
        o.dismiss_outside = false;
        o.dismiss_escape = false;
        o.take_focus = false;
        o.passive = true;
        o
    }

    /// Above its anchor, never touched by pointer or keyboard.
    pub const fn tooltip() -> Overlay {
        let mut o = Overlay::popover();
        o.placement = Placement::Top;
        o.gap = 6.0;
        o.dismiss_outside = false;
        o.dismiss_escape = false;
        o.take_focus = false;
        o.passive = true;
        o
    }

    /// Place against this element instead of the containing one.
    pub fn anchor(mut self, anchor: NodeRef) -> Self {
        self.anchor = Anchor::Node(anchor);
        self
    }

    /// Measure vertical placement and gap from this element's top and bottom
    /// edges instead of `anchor`, keeping horizontal alignment on `anchor`.
    pub fn vertical_anchor(mut self, anchor: NodeRef) -> Self {
        self.vertical_anchor = Some(anchor);
        self
    }

    /// Take the reading direction from this element without changing where the overlay is placed.
    /// Useful for an overlay opened at a pointer position inside a bilingual window.
    pub fn direction_from(mut self, source: NodeRef) -> Self {
        self.direction_from = Some(source);
        self
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// Distance between the anchor and the overlay.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// At least as wide as the anchor, as dropdowns are.
    pub fn match_anchor_width(mut self, on: bool) -> Self {
        self.match_width = on;
        self
    }

    pub fn dismiss_on_outside_press(mut self, on: bool) -> Self {
        self.dismiss_outside = on;
        self
    }

    pub fn dismiss_on_escape(mut self, on: bool) -> Self {
        self.dismiss_escape = on;
        self
    }

    /// Move keyboard focus inside when opening.
    pub fn take_focus(mut self, on: bool) -> Self {
        self.take_focus = on;
        self
    }

    /// Keep Tab inside the overlay.
    pub fn trap_focus(mut self, on: bool) -> Self {
        self.trap_focus = on;
        self
    }

    /// Nothing behind the overlay receives the pointer while it is open.
    pub fn modal(mut self, on: bool) -> Self {
        self.modal = on;
        self
    }

    /// Darken (or tint) the window behind. Implies `modal`.
    pub fn scrim(mut self, color: Color) -> Self {
        self.scrim = Some(color);
        self.modal = true;
        self
    }

    /// Keeps the overlay inside its window. Otherwise one that does not fit,
    /// such as a long menu of a small window, may extend past the window edge
    /// in a small window of its own, where the platform can show one.
    pub fn inside_window(mut self) -> Self {
        self.inside = true;
        self
    }

    /// Shows `view` while `open` is true, placed against `element`, and returns
    /// that element. Like [`overlay`] inside it, but it also works for elements
    /// that have no children, such as a text. The overlay lasts as long as the
    /// element.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    ///
    /// fn word(cx: Scope) -> Element {
    ///     let open = cx.signal(false);
    ///     let word = text("serendipity").on_click(move || open.set(true));
    ///     Overlay::popover().attach(word, open, |_| text("a happy find"))
    /// }
    /// # let ui = Ui::new(word, UiConfig::default());
    /// ```
    pub fn attach<E: IntoElement + 'static>(
        self,
        mut element: Element,
        open: Signal<bool>,
        view: impl Fn(Scope) -> E + 'static,
    ) -> Element {
        let view: Rc<dyn Fn(Scope) -> E> = Rc::new(view);
        element.inits.push(Box::new(move |cx: &MountCx| {
            if let Some(port) = use_context_in(cx.scope) {
                start(&port, cx.scope, None, open, self, Some(cx.node), view);
            }
        }));
        element
    }

    /// Opens now, for event handlers. The overlay lasts until it is closed or
    /// `cx` is disposed. Its view can find the handle with
    /// `use_context::<OverlayHandle>()`.
    ///
    /// Outside a [`Ui`](crate::Ui) nothing opens.
    #[track_caller]
    pub fn open<E: IntoElement + 'static>(
        self,
        cx: Scope,
        view: impl Fn(Scope) -> E + 'static,
    ) -> OverlayHandle {
        // Its own scope, so that closing frees everything this opening made.
        let record = cx.child_scope();
        let open = record.signal(true);
        if let Some(port) = record.use_context::<OverlayPort>() {
            start(&port, record, Some(record), open, self, None, Rc::new(view));
        }
        OverlayHandle { open }
    }
}

/// An open overlay. `Copy`.
#[derive(Clone, Copy, Debug)]
pub struct OverlayHandle {
    open: Signal<bool>,
}

impl OverlayHandle {
    pub fn close(self) {
        self.open.set(false);
    }

    /// Reactive.
    pub fn is_open(self) -> bool {
        self.open.try_get().unwrap_or(false)
    }
}

/// How views reach the overlay layer of their window.
#[derive(Clone)]
pub(crate) struct OverlayPort {
    queue: Queue,
    layer: NodeId,
    next: Rc<Cell<u64>>,
}

impl OverlayPort {
    pub fn new(queue: Queue, layer: NodeId) -> Self {
        Self {
            queue,
            layer,
            next: Rc::default(),
        }
    }

    fn send(&self, update: OverlayUpdate) {
        self.queue
            .borrow_mut()
            .push((self.layer, NodeUpdate::Overlay(update)));
    }

    fn key(&self) -> u64 {
        self.next.set(self.next.get() + 1);
        self.next.get()
    }
}

/// Keeps one overlay in step with its `open` signal, inside `owner`.
pub(crate) fn start<E: IntoElement + 'static>(
    port: &OverlayPort,
    owner: Scope,
    record: Option<Scope>,
    open: Signal<bool>,
    options: Overlay,
    containing: Option<NodeId>,
    view: Rc<dyn Fn(Scope) -> E>,
) {
    let key = port.key();
    let sender = port.clone();
    let mut live: Option<Scope> = None;
    owner.effect(move || {
        let wanted = open.get();
        untrack(|| {
            if wanted && live.is_none() {
                let scope = owner.child_scope();
                scope.provide_context(OverlayHandle { open });
                live = Some(scope);
                let view = view.clone();
                sender.send(OverlayUpdate::Open(Box::new(tree::OpenOverlay {
                    key,
                    options,
                    open,
                    record,
                    containing,
                    scope,
                    build: Box::new(move || with_owner(scope, || view(scope).into_element())),
                })));
            } else if !wanted && let Some(scope) = live.take() {
                scope.dispose();
                sender.send(OverlayUpdate::Close(key));
            }
        });
    });
    let sender = port.clone();
    owner.on_cleanup(move || sender.send(OverlayUpdate::Close(key)));
}

/// Shows `view` in the overlay layer while `open` is true. Dismissing the
/// overlay sets `open` to false.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn settings(cx: Scope) -> Element {
///     let confirm = cx.signal(false);
///     column()
///         .child(row().on_click(move || confirm.set(true)).child("Delete account"))
///         .child(overlay(confirm, Overlay::dialog(), move |_| {
///             column()
///                 .padding(20.0)
///                 .radius(12.0)
///                 .bg(Color::WHITE)
///                 .child("Really delete it?")
///                 .child(row().on_click(move || confirm.set(false)).child("Keep it"))
///         }))
/// }
/// # let ui = Ui::new(settings, UiConfig::default());
/// ```
pub fn overlay<E: IntoElement + 'static>(
    open: Signal<bool>,
    options: Overlay,
    view: impl Fn(Scope) -> E + 'static,
) -> Element {
    options.attach(Element::new(Kind::Fragment), open, view)
}

fn use_context_in(scope: Scope) -> Option<OverlayPort> {
    with_owner(scope, use_context::<OverlayPort>)
}

/// An [`overlay`] below the containing element: `Overlay::popover()`.
pub fn popover<E: IntoElement + 'static>(
    open: Signal<bool>,
    view: impl Fn(Scope) -> E + 'static,
) -> Element {
    overlay(open, Overlay::popover(), view)
}

/// Overlay and reference constructors on [`Scope`].
pub trait OverlayExt {
    /// Opens an overlay that lasts until closed or until this scope goes.
    fn overlay<E: IntoElement + 'static>(
        self,
        options: Overlay,
        view: impl Fn(Scope) -> E + 'static,
    ) -> OverlayHandle;

    /// A reference owned by this scope. Attach it with
    /// [`node_ref`](crate::Interactive::node_ref).
    fn node_ref(self) -> NodeRef;
}

impl OverlayExt for Scope {
    #[track_caller]
    fn overlay<E: IntoElement + 'static>(
        self,
        options: Overlay,
        view: impl Fn(Scope) -> E + 'static,
    ) -> OverlayHandle {
        options.open(self, view)
    }

    #[track_caller]
    fn node_ref(self) -> NodeRef {
        NodeRef {
            node: self.signal(None),
        }
    }
}
