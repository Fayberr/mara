//! [`Element`]: an owned description of a subtree, consumed when mounted.

use crate::bounds::BoundsRef;
use crate::events::{Event, EventKind, Handler};
use crate::layout::Part;
use crate::overlay::tooltip::Tooltip;
use crate::overlay::{NodeRef, OverlayState};
use crate::paint::Painter;
use crate::scroll::ScrollHandle;
use crate::style::{ImageFit, StateKind, StateStyle, StyleParts, Styled};
use crate::text::RichText;
use crate::tree::{MountCx, NodeUpdate, Wish};
use crate::units::Align;
use mara_reactive::{Reactive, Scope};
use mara_scene::VideoSource;
use mara_scene::{Image, Path, Stroke};
use mara_types::{Color, Rect, SharedStr, Size};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Which layout a box starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoxLayout {
    Row,
    Column,
    Stack,
    Grid,
    /// See [`cell_table`](crate::cell_table).
    Table,
    CellRow,
    HeaderRow,
    /// A column whose width does not come from its content.
    ByWidth,
    /// The same for both sides.
    BySize,
}

pub(crate) type DrawFn = Box<dyn FnMut(&mut Painter, Size)>;

pub(crate) struct PathData {
    pub path: std::sync::Arc<Path>,
    pub view_box: Option<Rect>,
    /// `None` paints with the text color.
    pub fill: Option<Color>,
    pub stroke: Option<(Stroke, Color)>,
    pub filled: bool,
}

pub(crate) struct VideoData {
    pub source: VideoSource,
    pub fit: ImageFit,
    pub mirror: bool,
}

pub(crate) enum Kind {
    Box(BoxLayout),
    Text(RichText),
    Image {
        image: Image,
        fit: ImageFit,
    },
    Video(VideoData),
    Path(PathData),
    /// `None` once mounting has moved the closure into its effect.
    Canvas(Option<DrawFn>),
    Leaf(Box<dyn crate::leaf::Leaf>),
    Spacer,
    Divider,
    /// Not a box: its children take part in the parent's layout.
    Fragment,
    /// The root of one overlay.
    Overlay(Box<OverlayState>),
    /// Its child is a fragment of rows.
    VirtualList(Box<crate::virtual_list::VirtualSpec>),
}

/// Work to do once the node exists, such as starting a reactive binding.
pub(crate) type Init = Box<dyn FnOnce(&MountCx)>;

/// A description of a subtree. Build one with [`row`](crate::row),
/// [`column`](crate::column), [`text`](crate::text) and friends, then hand it to
/// a parent or to [`Ui::new`](crate::Ui::new).
///
/// ```
/// use mara_ui::prelude::*;
/// let header = row()
///     .padding(12.0)
///     .gap(8.0)
///     .child(text("Mara").bold())
///     .child(spacer())
///     .child("v0.1");
/// ```
pub struct Element {
    pub(crate) kind: Kind,
    pub(crate) style: StyleParts,
    pub(crate) states: Vec<(StateKind, StyleParts)>,
    pub(crate) children: Vec<Element>,
    pub(crate) handlers: Vec<Handler>,
    pub(crate) inits: Vec<Init>,
    pub(crate) autofocus: bool,
    pub(crate) diagnostic: Option<SharedStr>,
    #[cfg(debug_assertions)]
    pub(crate) warnings: Vec<SharedStr>,
    pub(crate) node_ref: Option<NodeRef>,
    pub(crate) bounds: Vec<BoundsRef>,
    pub(crate) tooltip: Option<Tooltip>,
    pub(crate) scroll_handle: Option<ScrollHandle>,
    pub(crate) part: Option<Part>,
}

impl std::fmt::Debug for Element {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match &self.kind {
            Kind::Box(layout) => return write!(f, "{layout:?}({:?})", self.children),
            Kind::Text(text) => return write!(f, "Text({:?})", text.text),
            Kind::Image { .. } => "Image",
            Kind::Video(_) => "Video",
            Kind::Path(_) => "Path",
            Kind::Canvas(_) => "Canvas",
            Kind::Leaf(_) => "Leaf",
            Kind::Spacer => "Spacer",
            Kind::Divider => "Divider",
            Kind::Fragment => "Fragment",
            Kind::Overlay(_) => "Overlay",
            Kind::VirtualList(_) => "VirtualList",
        };
        f.write_str(kind)
    }
}

impl Element {
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            style: StyleParts::default(),
            states: Vec::new(),
            children: Vec::new(),
            handlers: Vec::new(),
            inits: Vec::new(),
            autofocus: false,
            diagnostic: None,
            #[cfg(debug_assertions)]
            warnings: Vec::new(),
            node_ref: None,
            bounds: Vec::new(),
            tooltip: None,
            scroll_handle: None,
            part: None,
        }
    }

    /// Appends one child. `&str`, `String` and `Option` work too.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_element());
        self
    }

    /// Puts a caption into the upper border of this box, which has a gap there. `align` says
    /// where: at the start, the center or the end of the content. The line runs through the
    /// middle of the caption, and the content begins below it. Padding of the caption keeps the
    /// line away from it. It comes first for screen readers; a group is announced with
    /// `role(Role::Group)` and an `aria_label`.
    ///
    /// The background begins at the line as well. Let an element inside scroll or cut off, not
    /// this one, or the caption is cut off too. In a [`cell_table`](crate::cell_table) and in
    /// elements without children it does nothing.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let address = column()
    ///     .border(1.0, Color::hex(0x94a3b8))
    ///     .radius(8.0)
    ///     .padding(12.0)
    ///     .border_caption(Align::Start, text("Address").padding((0.0, 6.0)))
    ///     .child("12 Harbour Street");
    /// ```
    pub fn border_caption(mut self, align: Align, caption: impl IntoElement) -> Self {
        let mut holder = crate::row().absolute().child(caption);
        holder.part = Some(Part::Caption(align));
        self.children.insert(0, holder);
        self
    }

    /// Shows this box, with everything in it, only where `shape` is painted: pictures, videos
    /// and moving content inside the letters of a text, for example. The shape lies over the
    /// whole box within its border and takes no part in its size. Only how opaque it is counts,
    /// not its color. Clicks still go to the box.
    ///
    /// To fill letters with a color, a gradient or one picture,
    /// [`text_fill`](crate::Styled::text_fill) is lighter.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let title = stack()
    ///     .width(300.0)
    ///     .height(80.0)
    ///     .child(row().bg(Color::hex(0x2563eb)))
    ///     .cut_to(text("OCEAN").font_size(72.0).bold());
    /// ```
    pub fn cut_to(mut self, shape: impl IntoElement) -> Self {
        let mut holder = crate::stack()
            .absolute()
            .inset(0.0)
            .pointer_events(false)
            .child(shape);
        holder.part = Some(Part::Mask);
        self.children.push(holder);
        self
    }

    /// Appends every item of an iterator. For lists that change, use
    /// [`each`](crate::each).
    pub fn children<E: IntoElement>(mut self, children: impl IntoIterator<Item = E>) -> Self {
        self.children
            .extend(children.into_iter().map(IntoElement::into_element));
        self
    }

    /// Makes a [`virtual_list`](crate::virtual_list) start over whenever
    /// `source` changes, as when it shows another conversation: row heights,
    /// row state and the scroll position are forgotten, and nothing is kept in
    /// place from before. A list that sticks to its end starts at the end,
    /// another at the start. Only virtual lists use it.
    ///
    /// ```
    /// use mara_reactive::{Scope, Signal};
    /// use mara_ui::prelude::*;
    ///
    /// let cx = Scope::new_root();
    /// let room = cx.signal(1_u64);
    /// let lines = cx.signal(vec![String::from("hi")]);
    /// let list = virtual_list(lines, 24.0, String::clone, |_, l: Signal<String>| text_rx(l))
    ///     .reset_on(room)
    ///     .stick_to_end(true);
    /// ```
    #[track_caller]
    pub fn reset_on<K: PartialEq + 'static>(mut self, source: impl Reactive<K>) -> Self {
        if let Kind::VirtualList(spec) = &mut self.kind {
            let mut last: Option<K> = None;
            *spec.reset.borrow_mut() = Some(Box::new(move || {
                let new = source.get();
                let changed = last.as_ref().is_some_and(|old| *old != new);
                last = Some(new);
                changed
            }));
        } else {
            self.warn_wrong_kind("reset_on", "virtual_list", std::panic::Location::caller());
        }
        self
    }

    /// Calls `f` with the first and last row of a
    /// [`virtual_list`](crate::virtual_list) that can be seen, by their keys,
    /// when those or their place change: to mark exactly what was seen, to
    /// stop work for what is not, or to remember where a list was.
    ///
    /// `K` is the type the list's `key` returns. Only virtual lists use it.
    ///
    /// ```
    /// use mara_reactive::{Scope, Signal};
    /// use mara_ui::prelude::*;
    ///
    /// let cx = Scope::new_root();
    /// let ids = cx.signal((0..1000_u64).collect::<Vec<_>>());
    /// let read = cx.signal(0_u64);
    /// let list = virtual_list(ids, 24.0, |id| *id, |_, id: Signal<u64>| {
    ///     text_rx(move || id.get().to_string())
    /// })
    /// .on_rows_in_view(move |rows: RowsInView<u64>| {
    ///     read.set(rows.last);
    /// });
    /// ```
    #[track_caller]
    pub fn on_rows_in_view<K: Clone + 'static>(
        mut self,
        f: impl FnMut(crate::RowsInView<K>) + 'static,
    ) -> Self {
        if let Kind::VirtualList(spec) = &mut self.kind {
            spec.seen = Some(crate::virtual_list::hook(f));
        } else {
            let at = std::panic::Location::caller();
            self.warn_wrong_kind("on_rows_in_view", "virtual_list", at);
        }
        self
    }

    /// How an image fills its box. Only images use it.
    #[track_caller]
    pub fn fit(mut self, fit: ImageFit) -> Self {
        match &mut self.kind {
            Kind::Image { fit: current, .. } => *current = fit,
            Kind::Video(data) => data.fit = fit,
            _ => self.warn_wrong_kind("fit", "image and video", std::panic::Location::caller()),
        }
        self
    }

    /// Flips a video left to right, as people expect to see their own camera.
    /// Only videos use it.
    #[track_caller]
    pub fn mirror(mut self, mirror: bool) -> Self {
        if let Kind::Video(data) = &mut self.kind {
            data.mirror = mirror;
        } else {
            self.warn_wrong_kind("mirror", "video", std::panic::Location::caller());
        }
        self
    }

    /// What a video shows while its source has no picture, such as an avatar
    /// while the camera is off. It fills the video's box inside the border
    /// and follows its rounded corners. Only videos use it.
    ///
    /// ```
    /// use mara_scene::VideoSource;
    /// use mara_ui::prelude::*;
    ///
    /// let camera = VideoSource::new();
    /// let tile = video(&camera).placeholder(column().center().child("Ada"));
    /// ```
    #[track_caller]
    pub fn placeholder(mut self, content: impl IntoElement) -> Self {
        if matches!(self.kind, Kind::Video(_)) {
            self.children.push(content.into_element());
        } else {
            self.warn_wrong_kind("placeholder", "video", std::panic::Location::caller());
        }
        self
    }

    /// The coordinate system of a path, as in SVG `viewBox`. Only paths use it.
    #[track_caller]
    pub fn view_box(mut self, x: f32, y: f32, width: f32, height: f32) -> Self {
        if let Kind::Path(data) = &mut self.kind {
            data.view_box = Some(Rect::new(x, y, width, height));
        } else {
            self.warn_wrong_kind("view_box", "path", std::panic::Location::caller());
        }
        self
    }

    /// Fill color of a path. Without it a path is filled with the text color.
    #[track_caller]
    pub fn fill(mut self, color: Color) -> Self {
        if let Kind::Path(data) = &mut self.kind {
            data.fill = Some(color);
            data.filled = true;
        } else {
            self.warn_wrong_kind("fill", "path", std::panic::Location::caller());
        }
        self
    }

    /// Outline a path instead of filling it (call [`fill`](Self::fill) after to
    /// do both). The width is in path units.
    #[track_caller]
    pub fn stroke(mut self, width: f32, color: Color) -> Self {
        if let Kind::Path(data) = &mut self.kind {
            let mut stroke = Stroke::new(width);
            stroke.cap = mara_scene::LineCap::Round;
            stroke.join = mara_scene::LineJoin::Round;
            data.stroke = Some((stroke, color));
            data.filled = data.fill.is_some();
        } else {
            self.warn_wrong_kind("stroke", "path", std::panic::Location::caller());
        }
        self
    }

    fn warn_wrong_kind(
        &mut self,
        setter: &str,
        expected: &str,
        at: &'static std::panic::Location<'static>,
    ) {
        #[cfg(debug_assertions)]
        {
            thread_local! {
                static SEEN: RefCell<rustc_hash::FxHashSet<(&'static str, u32, u32)>> =
                    RefCell::new(rustc_hash::FxHashSet::default());
            }
            let site = (at.file(), at.line(), at.column());
            if SEEN.with(|seen| seen.borrow_mut().insert(site)) {
                let message = SharedStr::from(format!(
                    ".{setter}() only applies to {expected} elements, not to {} ({}:{}:{})",
                    self.kind.name(),
                    at.file(),
                    at.line(),
                    at.column(),
                ));
                eprintln!("mara-ui warning: {message}");
                self.warnings.push(message);
            }
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = (setter, expected, at);
        }
    }
}

#[cfg(debug_assertions)]
impl Kind {
    fn name(&self) -> &'static str {
        match self {
            Kind::Box(BoxLayout::Row) => "row",
            Kind::Box(BoxLayout::Column) => "column",
            Kind::Box(BoxLayout::Stack) => "stack",
            Kind::Box(BoxLayout::Grid) => "grid",
            Kind::Box(BoxLayout::Table) => "cell_table",
            Kind::Box(BoxLayout::CellRow) => "cell_row",
            Kind::Box(BoxLayout::HeaderRow) => "header_row",
            Kind::Box(BoxLayout::ByWidth) => "by_width",
            Kind::Box(BoxLayout::BySize) => "by_size",
            Kind::Text(_) => "text",
            Kind::Image { .. } => "image",
            Kind::Video(_) => "video",
            Kind::Path(_) => "path",
            Kind::Canvas(_) => "canvas",
            Kind::Leaf(_) => "leaf",
            Kind::Spacer => "spacer",
            Kind::Divider => "divider",
            Kind::Fragment => "fragment",
            Kind::Overlay(_) => "overlay",
            Kind::VirtualList(_) => "virtual_list",
        }
    }
}

/// Anything that can be a child.
pub trait IntoElement {
    fn into_element(self) -> Element;
}

impl IntoElement for Element {
    fn into_element(self) -> Element {
        self
    }
}

impl IntoElement for &'static str {
    fn into_element(self) -> Element {
        crate::views::text(self)
    }
}

impl IntoElement for String {
    fn into_element(self) -> Element {
        crate::views::text(self)
    }
}

impl IntoElement for SharedStr {
    fn into_element(self) -> Element {
        crate::views::text(self)
    }
}

impl<T: IntoElement> IntoElement for Option<T> {
    /// `None` adds nothing, not even a gap.
    fn into_element(self) -> Element {
        match self {
            Some(value) => value.into_element(),
            None => Element::new(Kind::Fragment),
        }
    }
}

impl Styled for Element {
    fn style_parts(&mut self) -> &mut StyleParts {
        &mut self.style
    }
}

fn state_style<T: Interactive>(
    mut target: T,
    kind: StateKind,
    build: impl FnOnce(StateStyle) -> StateStyle,
) -> T {
    let style = build(StateStyle::default());
    target.element_mut().states.push((kind, style.parts));
    target
}

fn listen<T: Interactive>(
    mut target: T,
    kind: EventKind,
    capture: bool,
    run: impl FnMut(&mut Event) + 'static,
) -> T {
    target.element_mut().handlers.push(Handler {
        kind,
        capture,
        run: Rc::new(RefCell::new(run)),
    });
    target
}

/// State styles and event handlers, shared by every element and widget.
///
/// Handlers run with their element's scope as owner, and their signal writes
/// are applied together when they return. Whatever a handler returns is
/// ignored, so `move || count.set(0)` works although `set` returns a `bool`.
pub trait Interactive: Styled {
    #[doc(hidden)]
    fn element_mut(&mut self) -> &mut Element;

    /// Style while the pointer is over the element or its children.
    fn hover(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::Hover, style)
    }

    /// Style while pressed.
    fn active(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::Active, style)
    }

    /// Style while focused, however focus arrived.
    fn focus(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::Focus, style)
    }

    /// Style while focused through the keyboard.
    fn focus_visible(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::FocusVisible, style)
    }

    /// Style while disabled.
    fn disabled_style(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::Disabled, style)
    }

    /// Style while the element is laid out [right to left](Styled::direction), for what has no
    /// setter with a start or an end: turning an arrow around, or sliding in from the
    /// other side.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let next = svg_path("M4 2l6 6-6 6").in_rtl(|s| s.scale_xy(-1.0, 1.0));
    /// ```
    fn in_rtl(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::RightToLeft, style)
    }

    /// The style an element appears from. It then moves to its normal style,
    /// along its transitions or in 150 ms where none covers a property.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let toast = row()
    ///     .enter(|s| s.opacity(0.0).translate(0.0, 12.0))
    ///     .exit(|s| s.opacity(0.0))
    ///     .child("Saved");
    /// ```
    fn enter(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::Enter, style)
    }

    /// The style an element moves to when [`show`](crate::show) or
    /// [`each`](crate::each) removes it. It stays until it has arrived, ignores
    /// input, and no longer updates. If it comes back in time, it turns around
    /// from where it is.
    fn exit(self, style: impl FnOnce(StateStyle) -> StateStyle) -> Self {
        state_style(self, StateKind::Exit, style)
    }

    /// Primary button click, tap, or Enter and Space while focused.
    fn on_click<R>(self, mut run: impl FnMut() -> R + 'static) -> Self {
        listen(self, EventKind::Click, false, move |_| {
            run();
        })
    }

    /// Like [`on_click`](Self::on_click), with the event.
    fn on_click_event<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::Click, false, move |e| {
            run(e);
        })
    }

    /// Two clicks in quick succession.
    fn on_double_click<R>(self, mut run: impl FnMut() -> R + 'static) -> Self {
        listen(self, EventKind::DoubleClick, false, move |_| {
            run();
        })
    }

    /// A click on a link of this element's [`rich_text`](crate::rich_text), or
    /// of one below it. Gets the link's id.
    fn on_link<R>(self, mut run: impl FnMut(u64) -> R + 'static) -> Self {
        listen(self, EventKind::Link, false, move |e| {
            if let Some(id) = e.link() {
                run(id);
            }
        })
    }

    fn on_pointer_down<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerDown, false, move |e| {
            run(e);
        })
    }

    /// Sees pointer downs before the element under the pointer does.
    fn on_pointer_down_capture<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerDown, true, move |e| {
            run(e);
        })
    }

    fn on_pointer_up<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerUp, false, move |e| {
            run(e);
        })
    }

    /// The pointer captured with [`Event::capture_pointer`] was taken away and
    /// no release will follow: the element was hidden or disabled, the window
    /// lost focus, or the system cancelled the gesture. Undo here what a
    /// pointer down began.
    fn on_pointer_cancel<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerCancel, false, move |e| {
            run(e);
        })
    }

    fn on_pointer_move<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerMove, false, move |e| {
            run(e);
        })
    }

    /// The pointer entered this element or one of its children. Does not bubble.
    fn on_pointer_enter<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerEnter, false, move |e| {
            run(e);
        })
    }

    /// The pointer left this element and all its children. Does not bubble.
    fn on_pointer_leave<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PointerLeave, false, move |e| {
            run(e);
        })
    }

    /// A finger or pen held still. Handling it takes the press, so that
    /// lifting does not click. Without a handler here, a long press opens what
    /// a right click would.
    fn on_long_press<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::LongPress, false, move |e| {
            run(e);
        })
    }

    /// Two fingers moving apart or together, or a touchpad pinch or Ctrl+wheel.
    /// [`Event::pinch_scale`] is the factor since the last event,
    /// [`Event::position`] the middle between the fingers and
    /// [`Event::delta`] how far that middle moved.
    fn on_pinch<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::Pinch, false, move |e| {
            run(e);
        })
    }

    /// Wheel or touchpad scrolling, and finger drags that scroll. Call
    /// `prevent_default` to keep the surrounding scroll container still.
    fn on_wheel<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::Wheel, false, move |e| {
            run(e);
        })
    }

    /// Keys pressed while this element or one of its children has focus. It
    /// does not make the element focusable; add `focusable(true)` for that.
    ///
    /// While nothing has focus, keys go to the root of the view, or of the topmost overlay. Where
    /// it only wraps one other element, as `themed` does, they go to the first one in it that
    /// listens. That is the place for shortcuts of the whole window.
    fn on_key_down<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::KeyDown, false, move |e| {
            run(e);
        })
    }

    /// Sees key downs before the focused element does.
    fn on_key_down_capture<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::KeyDown, true, move |e| {
            run(e);
        })
    }

    fn on_key_up<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::KeyUp, false, move |e| {
            run(e);
        })
    }

    fn on_focus<R>(self, mut run: impl FnMut() -> R + 'static) -> Self {
        listen(self, EventKind::Focus, false, move |_| {
            run();
        })
    }

    fn on_blur<R>(self, mut run: impl FnMut() -> R + 'static) -> Self {
        listen(self, EventKind::Blur, false, move |_| {
            run();
        })
    }

    /// Read and control this scroll container through `handle`.
    fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.element_mut().scroll_handle = Some(handle);
        self
    }

    /// Let `reference` point at this element.
    fn node_ref(mut self, reference: NodeRef) -> Self {
        self.element_mut().node_ref = Some(reference);
        self
    }

    /// Keeps `bounds` saying where this element is in the window.
    fn bounds_into(mut self, bounds: &BoundsRef) -> Self {
        self.element_mut().bounds.push(bounds.clone());
        self
    }

    /// Show `view` above this element after the pointer or keyboard focus has
    /// rested on it for half a second.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let save = row().tooltip(|_| row().padding(6.0).bg(Color::BLACK).child("Save (Ctrl+S)"));
    /// ```
    fn tooltip<E: IntoElement + 'static>(self, view: impl Fn(Scope) -> E + 'static) -> Self {
        self.tooltip_after(crate::overlay::tooltip::DELAY, view)
    }

    /// Like [`tooltip`](Self::tooltip), with another delay.
    fn tooltip_after<E: IntoElement + 'static>(
        mut self,
        delay: Duration,
        view: impl Fn(Scope) -> E + 'static,
    ) -> Self {
        self.element_mut().tooltip = Some(Tooltip::new(delay, view));
        self
    }

    /// Input method events while this element or one of its children has
    /// focus, see [`Event::ime`].
    fn on_ime<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::Ime, false, move |e| {
            run(e);
        })
    }

    /// Clipboard text that was asked for with [`Event::request_paste`].
    fn on_paste<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::Paste, false, move |e| {
            run(e);
        })
    }

    /// A picture from the clipboard that was asked for with
    /// [`Event::request_paste_image`]. An app needs the `clipboard-image`
    /// feature of `mara` for it to arrive.
    fn on_paste_image<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::PasteImage, false, move |e| {
            run(e);
        })
    }

    /// Called when dragged OS files enter this element.
    fn on_file_drop_enter<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::FileDropEnter, false, move |e| {
            run(e);
        })
    }

    /// Called as dragged OS files move over this element.
    fn on_file_drop_over<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::FileDropOver, false, move |e| {
            run(e);
        })
    }

    /// Called when dragged OS files leave this element or are cancelled.
    fn on_file_drop_leave<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::FileDropLeave, false, move |e| {
            run(e);
        })
    }

    /// Called when OS files are dropped onto this element.
    fn on_file_drop<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::FileDrop, false, move |e| {
            run(e);
        })
    }

    /// Called when a dragged payload (text, image, or files) enters this element.
    fn on_data_drop_enter<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::DataDropEnter, false, move |e| {
            run(e);
        })
    }

    /// Called as a dragged payload moves over this element.
    fn on_data_drop_over<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::DataDropOver, false, move |e| {
            run(e);
        })
    }

    /// Called when a dragged payload leaves this element or is cancelled.
    fn on_data_drop_leave<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::DataDropLeave, false, move |e| {
            run(e);
        })
    }

    /// Called when a dragged payload is dropped onto this element.
    fn on_data_drop<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::DataDrop, false, move |e| {
            run(e);
        })
    }

    /// Called when an outgoing drag started from this element finishes.
    fn on_drag_end<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::DragEnd, false, move |e| {
            run(e);
        })
    }

    /// Called when assistive technology requests a new caret or selection range
    /// `(anchor, focus)` in Unicode scalar values of the control's accessible value.
    fn on_select_text<R>(self, mut run: impl FnMut(&mut Event) -> R + 'static) -> Self {
        listen(self, EventKind::SelectText, false, move |e| {
            run(e);
        })
    }

    /// Makes `handle` refer to this element.
    fn focus_handle(mut self, handle: crate::events::FocusHandle) -> Self {
        self.element_mut().inits.push(Box::new(move |cx| {
            handle.0.set(Some(cx.node));
        }));
        self
    }

    /// Lets this element take the place of the one that had the same name.
    ///
    /// When an element with the name goes away and one with the same name appears in the same
    /// update, the new one starts at the place, size, corners, background, turn and opacity of
    /// the old one and moves to its own. What is in it fades from the old picture to the new
    /// one; a text grows with its letters, and the same image is only fitted anew. It moves
    /// above everything in its window, past the edges of what it is in, and clicks and screen
    /// readers find it at its final place from the start.
    ///
    /// `timing` is a duration, a duration with an easing, or a [`Spring`](crate::Spring). On the
    /// way back the timing of the element that appears then counts. Names are for one element
    /// at a time. Nothing moves where motion is reduced.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    ///
    /// fn gallery(cx: Scope) -> Element {
    ///     let open = cx.signal(false);
    ///     let photo = || row().bg(Color::hex(0x0f766e)).shared("photo-3", (ms(300), Ease::OUT));
    ///     show_else(
    ///         move || open.get(),
    ///         move |_| photo().size(400.0).radius(16.0).on_click(move || open.set(false)),
    ///         move |_| photo().size(80.0).radius(6.0).on_click(move || open.set(true)),
    ///     )
    ///     .into_element()
    /// }
    /// ```
    fn shared(
        mut self,
        name: impl Into<SharedStr>,
        timing: impl Into<crate::anim::Timing>,
    ) -> Self {
        let wish = Wish::Name(name.into(), timing.into());
        self.element_mut().inits.push(Box::new(move |cx| {
            cx.sink()
                .send(NodeUpdate::Share(crate::tree::Tree::apply_wish, wish));
        }));
        self
    }

    /// Moves to its new place and size whenever layout gives it another one, as when a list is
    /// sorted or a grid gets more columns. Where the size changes, what is in it is laid out in
    /// every frame for the size shown, so a label stays in its middle or corner, text breaks
    /// anew and letters keep their size. A canvas is stretched and a virtual list keeps the
    /// layout of the end. The box stays in its parent and is clicked where it is seen.
    /// A resized window does not start it. [`Prop::Position`](crate::Prop::Position) does the
    /// same for the place alone.
    ///
    /// ```
    /// use mara_ui::prelude::*;
    /// let tile = row().height(80.0).glide(Spring::new(300.0, 30.0));
    /// ```
    fn glide(mut self, timing: impl Into<crate::anim::Timing>) -> Self {
        let wish = Wish::Glide(timing.into());
        self.element_mut().inits.push(Box::new(move |cx| {
            cx.sink()
                .send(NodeUpdate::Share(crate::tree::Tree::apply_wish, wish));
        }));
        self
    }

    /// Take keyboard focus when mounted.
    fn autofocus(mut self) -> Self {
        self.element_mut().autofocus = true;
        self
    }
}

impl Interactive for Element {
    fn element_mut(&mut self) -> &mut Element {
        self
    }
}
