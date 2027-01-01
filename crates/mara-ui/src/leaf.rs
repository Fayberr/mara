//! Elements that measure and paint themselves, for widgets that need the text
//! engine: text fields, or anything drawn from glyph positions.

use crate::element::{Element, Kind};
use crate::text::{TextStyle, TextSystem};
use crate::tree::{MountCx, NodeId, NodeUpdate};
use mara_reactive::Reactive;
use mara_scene::Scene;
use mara_types::{Rect, Size};
use rustc_hash::{FxHashMap, FxHashSet};
use std::time::Instant;

/// The content of a [`leaf`] element.
///
/// ```
/// use mara_ui::{Leaf, LeafCx, Rect, Size, leaf};
/// use mara_scene::{Op, RectOp, Scene};
///
/// struct Swatch;
/// impl Leaf for Swatch {
///     fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
///         Size::new(16.0, 16.0)
///     }
///     fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
///         out.push(Op::Rect(RectOp::new(rect, cx.style.color)));
///     }
/// }
/// let element = leaf(Swatch, || ());
/// ```
pub trait Leaf: 'static {
    /// The content size for an available width, in logical pixels. `None` asks
    /// for the preferred width.
    fn measure(&mut self, cx: &mut LeafCx<'_>, width: Option<f32>) -> Size;

    /// Whether this leaf is still waiting for its natural size. A virtual list
    /// keeps its row estimate when the measured height is only a loading probe.
    /// The leaf's revision must change when its size becomes known.
    fn size_pending(&self) -> bool {
        false
    }

    /// Whether a new revision can change what [`measure`](Self::measure) says. With `false` it
    /// is only painted again, and nothing in the window is laid out. Asked once, when the element
    /// is mounted.
    fn resizes(&self) -> bool {
        true
    }

    /// Appends operations in physical pixels. `rect` is the content box, snapped
    /// to whole pixels. Everything follows the transforms of ancestors except the
    /// backdrop filters of layers.
    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene);

    /// Optional native child hosted by this leaf. Read once at mount.
    #[cfg(feature = "native-view")]
    fn native_view(&self) -> Option<std::rc::Rc<dyn mara_scene::host::native::NativeView>> {
        None
    }

    /// True if the element takes children and places them itself, the way
    /// [`rich_text`](crate::rich_text) places inline elements. The three methods
    /// below are only used then. Asked once, when the element is mounted.
    fn holds_elements(&self) -> bool {
        false
    }

    /// The natural size of each child, margins included, and the baseline of the
    /// text inside it if it has one. Called before [`measure`](Self::measure).
    fn child_sizes(&mut self, sizes: &[(Size, Option<f32>)]) {
        let _ = sizes;
    }

    /// Where each child goes, relative to a content box of `size` in logical
    /// pixels, in the order of [`child_sizes`](Self::child_sizes). A child with
    /// `None` or without an entry is not drawn. Children paint over the leaf.
    fn place_children(&mut self, cx: &mut LeafCx<'_>, size: Size) -> Vec<Option<Rect>> {
        let _ = (cx, size);
        Vec::new()
    }
}

/// What a [`Leaf`] works with.
pub struct LeafCx<'a> {
    pub text: &'a mut TextSystem,
    /// The inherited text style of the element.
    pub style: &'a TextStyle,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    pub now: Instant,
    /// False while another window has the keyboard.
    pub window_focused: bool,
    /// True while no part of the window is visible (minimized or covered).
    pub window_occluded: bool,
    /// True when the user prefers reduced motion.
    pub reduced_motion: bool,
    /// Whether the element or an ancestor is disabled. Only set while painting.
    pub disabled: bool,
    pub(crate) wake: Option<Instant>,
    pub(crate) animate: bool,
    pub(crate) ime_area: Option<Rect>,
}

impl std::fmt::Debug for LeafCx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeafCx")
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

impl<'a> LeafCx<'a> {
    pub(crate) fn new(
        text: &'a mut TextSystem,
        style: &'a TextStyle,
        scale: f32,
        state: &LeafState,
    ) -> Self {
        Self {
            text,
            style,
            scale,
            now: state.now.unwrap_or_else(Instant::now),
            window_focused: !state.window_blurred,
            window_occluded: state.window_occluded,
            reduced_motion: state.reduced_motion,
            disabled: false,
            wake: None,
            animate: false,
            ime_area: None,
        }
    }

    /// Paint again at this time, even if nothing else changes. Only meaningful
    /// while painting. The window sleeps until then.
    pub fn wake_at(&mut self, at: Instant) {
        self.wake = Some(self.wake.map_or(at, |w| w.min(at)));
    }

    /// Paint again at the next display refresh: for running animations.
    pub fn animate(&mut self) {
        self.animate = true;
    }

    /// Where the caret is, relative to the content box in logical pixels, so
    /// that the input method can open next to it. Used while the element or an
    /// ancestor of it has focus.
    pub fn set_ime_area(&mut self, area: Rect) {
        self.ime_area = Some(area);
    }
}

/// An element drawn by `view`. It is measured and painted again whenever
/// `revision` changes, so read the state that affects it there.
pub fn leaf<T: 'static>(view: impl Leaf, revision: impl Reactive<T>) -> Element {
    let resizes = view.resizes();
    let mut element = Element::new(Kind::Leaf(Box::new(view)));
    element.inits.push(Box::new(move |cx: &MountCx| {
        let sink = cx.sink();
        cx.scope.effect(move || {
            revision.get();
            sink.send(match resizes {
                true => NodeUpdate::Invalidate,
                false => NodeUpdate::Repaint,
            });
        });
    }));
    element
}

/// What leaves asked for while they were last painted.
#[derive(Default)]
pub(crate) struct LeafState {
    #[cfg(feature = "native-view")]
    pub native: FxHashMap<NodeId, std::rc::Rc<dyn mara_scene::host::native::NativeView>>,
    /// The focused node, if a native view passed the keyboard to it, and whether backward. The keys
    /// went to that view, so the modifiers known here say nothing about the direction.
    #[cfg(feature = "native-view")]
    pub passed_focus: Option<(NodeId, bool)>,
    pub wakes: FxHashMap<NodeId, Instant>,
    /// Leaves that are animating.
    pub frames: FxHashSet<NodeId>,
    pub ime: FxHashMap<NodeId, Rect>,
    pub now: Option<Instant>,
    /// Whether `now` is a frame's time rather than the clock during an event.
    pub framed: bool,
    pub window_blurred: bool,
    pub window_occluded: bool,
    pub reduced_motion: bool,
    /// What the effects of the node being painted see.
    #[cfg(feature = "effects")]
    pub live: crate::effect::Live,
}

impl LeafState {
    pub fn forget(&mut self, id: NodeId) {
        self.wakes.remove(&id);
        self.frames.remove(&id);
        self.ime.remove(&id);
    }

    /// Replaces what `id` asked for with what its latest paint did.
    pub fn record(
        &mut self,
        id: NodeId,
        wake: Option<Instant>,
        animate: bool,
        ime_area: Option<Rect>,
    ) {
        self.forget(id);
        if let Some(at) = wake {
            self.wakes.insert(id, at);
        }
        // A wake time counted from an event's clock may be off the frame
        // clock, so such a leaf is painted again by the next frame.
        if animate || (wake.is_some() && !self.framed) {
            self.frames.insert(id);
        }
        if let Some(area) = ime_area {
            self.ime.insert(id, area);
        }
    }
}
