//! The retained node tree.
//!
//! Effects never touch the tree. They send a [`NodeUpdate`] to a queue that is
//! drained between flushes, so no user code ever runs while the tree is borrowed.

mod motion;
mod mount;
mod restyle;
mod shared;
mod turn;

pub(crate) use shared::{PutBack, Seen, Wish, text_anchor, text_side};

use crate::anim::NodeAnim;
use crate::element::{BoxLayout, PathData};
use crate::events::Handler;
use crate::overlay::tooltip::Tooltip;
use crate::overlay::{ClosedOverlay, OverlayState, OverlayUpdate};
use crate::paint::Fragment;
use crate::scroll::{Command, Scroller};
use crate::style::{Background, Computed, ImageFit, Inherited, Setting, StateKind};
use crate::text::{Direction, RichText, TextNode};
use crate::virtual_list::{VirtualState, VirtualUpdate};
use mara_reactive::{Scope, Signal, SignalSender};
use mara_scene::{Image, Op, VideoSource, VideoWatch};
use mara_types::{Color, Point, Rect, SharedStr, Size};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};
use slotmap::{Key, KeyData, SlotMap, new_key_type};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::hash::{BuildHasher, Hash, Hasher};
use std::rc::{Rc, Weak};
use std::sync::Arc;

new_key_type! {
    /// Identifies a mounted node. Ids of unmounted nodes are never reused.
    pub struct NodeId;
}

impl NodeId {
    /// A number for protocols that name nodes with one, such as accessibility
    /// services. Never 0.
    pub fn as_u64(self) -> u64 {
        self.data().as_ffi()
    }

    /// The reverse of [`as_u64`](Self::as_u64). A number that never named a
    /// node gives an id no node has.
    pub fn from_u64(id: u64) -> Self {
        Self::from(KeyData::from_ffi(id))
    }

    pub(crate) fn taffy(self) -> taffy::NodeId {
        taffy::NodeId::from(self.data().as_ffi())
    }

    pub(crate) fn from_taffy(id: taffy::NodeId) -> Self {
        Self::from(KeyData::from_ffi(u64::from(id)))
    }
}

/// A change an effect wants to make to its node.
pub(crate) enum NodeUpdate {
    /// Layer 0 is the base style, `n` is state style `n - 1`.
    Setting {
        layer: usize,
        index: usize,
        prop: Setting,
    },
    Text(SharedStr),
    /// New content of a rich text, with its inline elements and their scope.
    Rich {
        content: RichText,
        elements: Vec<crate::Element>,
        scope: Scope,
    },
    /// The new color of one span of a rich text, or of the tint behind it.
    SpanColor {
        span: usize,
        color: Color,
        background: bool,
    },
    /// The fills of the spans of a rich text, by paint group.
    SpanFills(Box<[Background]>),
    Image(Image),
    /// The video has something new to show.
    VideoFrame,
    /// The element now shows another source.
    VideoSource(VideoSource),
    Canvas(crate::paint::Drawing),
    /// A leaf's state changed: measure and paint it again.
    Invalidate,
    /// The same for a leaf that keeps its size: only paint it again.
    Repaint,
    /// The new children of a fragment, in order.
    Slots(Vec<Slot>),
    // Elements on their way out are not listed; the tree keeps them until done.
    /// Sent to the overlay layer.
    Overlay(OverlayUpdate),
    /// What a scroll handle asked for.
    Scroll(Command),
    /// Sent to the fragment in a container: where to tell its size.
    Container(Signal<Option<Size>>),
    /// Sent to the rows fragment of a virtual list.
    Virtual(VirtualUpdate),
    /// It takes the place of others, or glides to its own.
    Share(fn(&mut Tree, NodeId, Wish), Wish),
}

/// One child of a fragment: an existing one to keep, or a new one to build.
pub(crate) struct Slot {
    pub id: u64,
    pub new: Option<NewSlot>,
}

trait RowKey {
    fn as_any(&self) -> &dyn Any;
    fn matches(&self, other: &dyn RowKey) -> bool;
}

impl<T: Eq + 'static> RowKey for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn matches(&self, other: &dyn RowKey) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
}

/// A serial number or a list key, shared with the slot until its exit ends.
#[derive(Clone)]
pub(crate) struct SlotIdentity {
    hash: u64,
    key: Option<Rc<dyn RowKey>>,
}

impl SlotIdentity {
    pub fn keyed<K: Eq + Hash + 'static>(key: Rc<K>) -> Self {
        Self {
            hash: FxBuildHasher.hash_one(key.as_ref()),
            key: Some(key),
        }
    }

    pub fn serial(&self) -> Option<u64> {
        self.key.is_none().then_some(self.hash)
    }
}

impl From<u64> for SlotIdentity {
    fn from(serial: u64) -> Self {
        Self {
            hash: serial,
            key: None,
        }
    }
}

impl PartialEq for SlotIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
            && match (&self.key, &other.key) {
                (Some(a), Some(b)) => a.as_ref().matches(b.as_ref()),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Eq for SlotIdentity {}

impl Hash for SlotIdentity {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

pub(crate) struct NewSlot {
    /// Equal for the same content coming back, such as a list key.
    pub identity: SlotIdentity,
    /// Owns everything the built subtree creates.
    pub scope: Scope,
    /// Appears without its enter style, as rows scrolled into view do.
    pub quiet: bool,
    pub build: Box<dyn FnOnce() -> crate::Element>,
}

impl Slot {
    pub fn keep(id: u64) -> Self {
        Self { id, new: None }
    }

    pub fn new(
        id: u64,
        identity: impl Into<SlotIdentity>,
        scope: Scope,
        build: impl FnOnce() -> crate::Element + 'static,
    ) -> Self {
        Self {
            id,
            new: Some(NewSlot {
                identity: identity.into(),
                scope,
                quiet: false,
                build: Box::new(build),
            }),
        }
    }
}

/// What a fragment knows about one of its children.
pub(crate) struct SlotState {
    pub id: u64,
    pub identity: SlotIdentity,
    pub scope: Scope,
    /// Playing its exit style before it is removed.
    pub leaving: bool,
}

type Updates = RefCell<Vec<(NodeId, NodeUpdate)>>;
pub(crate) type Queue = Rc<Updates>;

/// Where an effect sends its updates.
#[derive(Clone)]
pub(crate) struct Sink {
    node: NodeId,
    // A queued update can itself carry a sink.
    queue: Weak<Updates>,
}

impl Sink {
    pub fn send(&self, update: NodeUpdate) {
        if let Some(queue) = self.queue.upgrade() {
            queue.borrow_mut().push((self.node, update));
        }
    }
}

/// What an element's init closure gets.
pub(crate) struct MountCx<'a> {
    pub scope: Scope,
    pub node: NodeId,
    pub queue: &'a Queue,
}

impl MountCx<'_> {
    pub fn sink(&self) -> Sink {
        Sink {
            node: self.node,
            queue: Rc::downgrade(self.queue),
        }
    }
}

pub(crate) enum NodeKind {
    Box(BoxLayout),
    /// The window: a single cell the size of the viewport.
    Root,
    Text(TextNode),
    Image {
        image: Image,
        fit: ImageFit,
    },
    Path(Box<PathData>),
    /// Its children are the placeholder.
    Video(Box<VideoNode>),
    Canvas {
        /// What the closure draws from. Setting it draws again.
        canvas: Signal<CanvasBox>,
        ops: Arc<[Op]>,
        /// Where the operations draw, in logical pixels from the content box.
        area: Rect,
        /// Whether there is text among them.
        text: bool,
    },
    Leaf(Box<dyn crate::leaf::Leaf>),
    Spacer,
    Divider,
    /// The root of one overlay, placed by itself.
    Overlay(Box<OverlayState>),
    /// A scroll container that mounts the rows in view.
    VirtualList(Box<VirtualState>),
    Fragment {
        /// Parallel to `children`.
        slots: Vec<SlotState>,
    },
}

impl NodeKind {
    /// Leaves size themselves and have no children. Text is not one: its
    /// children are the elements placed inline. Nor is a leaf that places
    /// elements of its own.
    pub fn is_leaf(&self) -> bool {
        match self {
            Self::Image { .. } | Self::Path(_) | Self::Canvas { .. } => true,
            Self::Leaf(view) => !view.holds_elements(),
            _ => false,
        }
    }
}

/// What a canvas is told about itself.
#[derive(Default)]
pub(crate) struct CanvasBox {
    /// Of the content box.
    pub size: Size,
    /// Kept current only while the canvas draws text. Set once it has a size.
    pub inherited: Option<Rc<Inherited>>,
}

impl Node {
    pub fn is_rtl(&self) -> bool {
        self.computed.layout.direction.is_rtl()
    }

    /// The offsets between which this node scrolls. They count from where layout put the
    /// content, so sideways in right to left they are negative.
    #[inline]
    pub fn scroll_range(&self) -> (Point, Point) {
        let max = self.scroll_max;
        // Hardly any node scrolls sideways, and this is asked of every one.
        match max.x != 0.0 && self.is_rtl() {
            true => (Point::new(-max.x, 0.0), Point::new(0.0, max.y)),
            false => (Point::ZERO, max),
        }
    }

    pub fn clamp_scroll(&self, offset: Point) -> Point {
        let (least, most) = self.scroll_range();
        Point::new(
            offset.x.clamp(least.x, most.x),
            offset.y.clamp(least.y, most.y),
        )
    }

    /// Turns an offset as layout counts it into one from the start of the content, as programs
    /// see it, and back.
    pub fn reflect_scroll_x(&self, offset: Point) -> Point {
        match self.is_rtl() && offset.x != 0.0 {
            true => Point::new(-offset.x, offset.y),
            false => offset,
        }
    }

    /// Has the canvas draw again with the style this node has now.
    pub fn redraw_canvas(&self, size: Option<Size>) {
        if let NodeKind::Canvas { canvas, .. } = &self.kind
            && let Some(old) = canvas.try_with(|canvas| canvas.size)
        {
            canvas.set(CanvasBox {
                size: size.unwrap_or(old),
                inherited: Some(self.inherited.clone()),
            });
        }
    }

    /// The same if its drawing depends on the text style, the scale or the fonts.
    pub fn redraw_canvas_text(&self) {
        if matches!(self.kind, NodeKind::Canvas { text: true, .. }) {
            self.redraw_canvas(None);
        }
    }
}

pub(crate) struct VideoNode {
    pub source: VideoSource,
    /// Tells the source whether this element is on screen.
    pub watch: Arc<VideoWatch>,
    /// Wakes the UI thread; kept to watch another source later.
    pub wake: SignalSender<()>,
    pub fit: ImageFit,
    pub mirror: bool,
    /// The source revision the current fragment was built from.
    pub painted: u64,
}

impl VideoNode {
    pub fn watch(source: &VideoSource, wake: &SignalSender<()>) -> Arc<VideoWatch> {
        let wake = wake.clone();
        source.watch(move || {
            // Fails only once the UI thread is gone.
            wake.set(());
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Interaction {
    pub hovered: bool,
    pub active: bool,
    pub focused: bool,
    pub focus_visible: bool,
}

pub(crate) struct Node {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    /// `children` with fragments replaced by their contents.
    pub layout_children: Vec<NodeId>,
    pub kind: NodeKind,
    pub scope: Scope,

    pub base: Vec<Setting>,
    pub states: Vec<(StateKind, Vec<Setting>)>,
    pub computed: Computed,
    pub inherited: Rc<Inherited>,
    pub interaction: Interaction,
    pub handlers: Vec<Handler>,
    /// Told where this element is painted.
    pub bounds: Vec<crate::bounds::BoundsRef>,

    pub layout: taffy::Layout,
    pub cache: taffy::Cache,
    pub hoisted: Vec<taffy::NodeId>,
    pub scroll: Point,
    pub scroll_max: Point,

    pub fragment: Option<Fragment>,
    /// The area everything this subtree draws may touch, relative to this
    /// node's place, so that painting can skip it while it is out of view.
    /// `None` when anything in it changed, or it cannot be told.
    pub reach: Option<Rect>,
    /// An inline element that was cut off with its text: not drawn.
    pub suppressed: bool,
    pub anim: Option<Box<NodeAnim>>,
    /// Moved by a script in this frame, so it may stand between pixels.
    pub driven: bool,
    pub tooltip: Option<Tooltip>,
    pub scroller: Option<Box<Scroller>>,
    /// Has had its first style.
    pub styled: bool,
    /// Removed by its list or condition, playing the exit style.
    pub exiting: bool,
    /// Ignores its enter style.
    pub no_enter: bool,
    /// Listed in [`Tree::shared`].
    pub listed: bool,
    /// Came back while leaving and continues from there.
    pub resumed: bool,
    /// Last laid out place, kept for elements that glide.
    pub placed: Option<Point>,
    pub style_dirty: bool,
    pub child_style_dirty: bool,
    /// Whether this node resolves any layout lengths against its parent.
    pub uses_parent_size: bool,
    /// Layout reads another style than the computed one, see [`Tree::sized`].
    pub sized: bool,
    pub paint_dirty: bool,
    /// The selected offsets, while a selection covers some of this node.
    pub selected: Option<(u32, u32)>,
}

pub(crate) struct Tree {
    pub nodes: SlotMap<NodeId, Node>,
    pub root: NodeId,
    pub queue: Queue,
    pub style_dirty: bool,
    pub layout_dirty: bool,
    pub paint_dirty: bool,
    /// Elements with the direction of their text, and what that was.
    pub by_text: FxHashMap<NodeId, Option<Direction>>,
    /// Nodes whose child list changed since `layout_children` was built.
    restructured: Vec<NodeId>,
    /// Something an accessibility snapshot shows may differ from the last one.
    pub access_changed: Cell<bool>,
    /// Set when nodes were removed, so input state can drop them.
    pub removed: bool,
    pub autofocus: Option<NodeId>,
    pub diagnostics: Vec<SharedStr>,
    pub leaf: crate::leaf::LeafState,
    /// Physical pixels per logical pixel, which line widths are snapped to.
    pub scale: f32,
    pub reduced_motion: bool,
    /// What lies over the window.
    pub covered: crate::safe_area::Covered,
    /// Some element has been sticky. Until then painting keeps no views for them.
    pub sticky: bool,
    /// Nodes with something running.
    pub animating: FxHashSet<NodeId>,
    pub shared: shared::Shared,
    /// Gliding to sizes of the content.
    pub fits: crate::layout::Fits,
    /// The styles layout reads for nodes with [`Node::sized`] set.
    pub sized: crate::layout::SizedStyles,
    pub ordered: crate::layout::Ordered,
    /// Children that are the caption or the mask of their parent.
    pub parts: crate::layout::Parts,
    /// The tracks of grids with lines between them.
    pub gaps: crate::layout::Gaps,
    /// The cells of tables that size their columns by content.
    pub tables: crate::cells::Tables,
    /// Elements whose content depends on their size, and where they tell it.
    pub containers: FxHashMap<NodeId, Signal<Option<Size>>>,
    /// Some of them may have another size than they told.
    pub containers_stale: bool,
    /// Nodes with [`Node::driven`] set.
    driven: FxHashSet<NodeId>,
    /// Fragments with children on their way out.
    leaving: FxHashSet<NodeId>,
    /// A fragment under the window whose children are the overlay roots.
    /// Nodes with scroll state.
    pub scrolling: FxHashSet<NodeId>,
    /// Scroll containers that snap to items.
    pub snapping: FxHashMap<NodeId, crate::scroll::Snapped>,
    pub virtual_lists: FxHashSet<NodeId>,
    /// Nodes that report where they are painted.
    pub bounded: FxHashSet<NodeId>,
    pub videos: FxHashSet<NodeId>,
    #[cfg(feature = "effects")]
    pub effects: crate::effect::LiveEffects,
    /// Only rich texts with filled spans.
    pub span_fills: FxHashMap<NodeId, Box<[Background]>>,
    /// Cached device-space paths for nodes with path clips so CPU and GPU
    /// mask caches keep hitting across frames.
    pub clip_cache: FxHashMap<NodeId, Arc<mara_scene::Path>>,
    pub overlay_layer: NodeId,
    pub overlay_slots: u64,
    /// Screen areas overlays may leave the window into. Empty: none may.
    pub popup_areas: Vec<mara_types::Rect>,
    /// Set once an overlay would rather leave the window than stay in it.
    pub popup_wanted: bool,
    /// Set where popup windows cannot be translucent.
    pub popup_square: bool,
    /// Keys of overlays opened, and roots closed with the focus to restore,
    /// since input last looked.
    pub opened: Vec<u64>,
    pub closed: Vec<ClosedOverlay>,
}

impl Tree {
    pub fn mark_style(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        node.style_dirty = true;
        self.style_dirty = true;
        let mut next = node.parent;
        while let Some(node) = next.and_then(|p| self.nodes.get_mut(p)) {
            if node.child_style_dirty {
                break;
            }
            node.child_style_dirty = true;
            next = node.parent;
        }
    }

    /// The node can have new layout properties.
    pub fn mark_layout(&mut self, id: NodeId) {
        self.note_sizing(id);
        self.invalidate_layout(id);
    }

    /// Drops cached sizes after a change to content or layout inputs.
    pub fn invalidate_layout(&mut self, id: NodeId) {
        let mut next = Some(id);
        while let Some(node) = next.and_then(|p| self.nodes.get_mut(p)) {
            node.cache.clear();
            node.reach = None;
            next = node.parent;
        }
        self.layout_dirty = true;
        self.paint_dirty = true;
        self.fits.stale = true;
    }

    pub fn mark_paint(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.paint_dirty = true;
            self.paint_dirty = true;
            self.forget_reach(id);
        }
    }

    /// Something in this node's subtree draws elsewhere than before.
    pub fn forget_reach(&mut self, id: NodeId) {
        let mut next = Some(id);
        while let Some(node) = next.and_then(|p| self.nodes.get_mut(p)) {
            node.reach = None;
            next = node.parent;
        }
    }

    /// Records where layout put a node.
    pub fn set_layout(&mut self, id: NodeId, layout: taffy::Layout) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let moved = node.layout != layout;
        node.layout = layout;
        if moved {
            self.forget_reach(id);
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.style_dirty || self.layout_dirty || self.paint_dirty || !self.queue.borrow().is_empty()
    }

    /// The path from the root to `id`, both included.
    pub fn path_to(&self, id: NodeId) -> Vec<NodeId> {
        let mut path = Vec::new();
        let mut next = Some(id);
        while let Some((id, node)) = next.and_then(|i| self.nodes.get(i).map(|n| (i, n))) {
            path.push(id);
            next = node.parent;
        }
        path.reverse();
        path
    }
}
