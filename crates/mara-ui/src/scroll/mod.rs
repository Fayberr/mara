//! Scrolling: gliding offsets, overlay scrollbars, keyboard and wheel, and the
//! handle that reads and controls a scroll container.

pub(crate) mod bar;
mod bar_style;
mod input;
mod pull;
mod snap;
mod state;

pub use bar_style::ScrollbarStyle;
pub(crate) use snap::Snapped;
pub use snap::{Snap, SnapAlign};
pub(crate) use state::Scroller;

use crate::overlay::NodeRef;
use crate::virtual_list::RowAlign;
use mara_reactive::{Scope, Signal};
use mara_types::{Point, Size};

/// Where a scroll container is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollInfo {
    /// How far the content is scrolled from its start, which is the right edge in
    /// [right to left](crate::Styled::direction).
    pub offset: Point,
    /// The largest offset the content allows.
    pub max: Point,
    /// The size of the visible area.
    pub viewport: Size,
}

impl ScrollInfo {
    /// Whether the end of the content is visible.
    pub fn at_end(&self) -> bool {
        self.offset.y >= self.max.y - 1.0 && self.offset.x >= self.max.x - 1.0
    }

    pub fn at_start(&self) -> bool {
        self.offset.y <= 1.0 && self.offset.x <= 1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    To(Point),
    By(Point),
    ToStart,
    ToEnd,
    /// The same three, without gliding.
    Jump(Point),
    JumpToStart,
    JumpToEnd,
    Reveal(NodeRef),
    ToIndex(usize, RowAlign),
}

/// Reads and controls one scroll container. `Copy`.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn page(cx: Scope) -> Element {
///     let scroll = cx.scroll_handle();
///     column()
///         .child(
///             column()
///                 .height(200.0)
///                 .overflow(Overflow::Scroll)
///                 .scroll_handle(scroll)
///                 .children((0..50).map(|i| format!("Line {i}"))),
///         )
///         .child(show(
///             move || !scroll.info().at_start(),
///             move |_| row().on_click(move || scroll.to_start()).child("Back to top"),
///         ))
/// }
/// # let ui = Ui::new(page, UiConfig::default());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollHandle {
    pub(crate) info: Signal<ScrollInfo>,
    pub(crate) commands: Signal<Vec<Command>>,
}

impl ScrollHandle {
    fn send(self, command: Command) {
        self.commands.update(|list| list.push(command));
    }

    /// Position and extent. Reactive.
    pub fn info(self) -> ScrollInfo {
        self.info.try_get().unwrap_or_default()
    }

    /// The current offset. Reactive.
    pub fn offset(self) -> Point {
        self.info().offset
    }

    /// Glide to an offset from the start, clamped to the content.
    pub fn scroll_to(self, offset: Point) {
        self.send(Command::To(offset));
    }

    /// Glide by a distance. Positive moves toward the end.
    pub fn scroll_by(self, delta: Point) {
        self.send(Command::By(delta));
    }

    /// Glide to the start.
    pub fn to_start(self) {
        self.send(Command::ToStart);
    }

    /// Glide to the end. In a [`virtual_list`](crate::virtual_list) it keeps
    /// going until the rows there are measured, so it lands on the real end.
    pub fn to_end(self) {
        self.send(Command::ToEnd);
    }

    /// Show an offset at once, clamped to the content.
    pub fn jump_to(self, offset: Point) {
        self.send(Command::Jump(offset));
    }

    /// Show the start at once.
    pub fn jump_to_start(self) {
        self.send(Command::JumpToStart);
    }

    /// Show the end at once, as after switching to another conversation. In a
    /// [`virtual_list`](crate::virtual_list) it follows the end while the rows
    /// there are measured.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    /// let cx = Scope::new_root();
    /// let scroll = cx.scroll_handle();
    /// scroll.jump_to_end();
    /// ```
    pub fn jump_to_end(self) {
        self.send(Command::JumpToEnd);
    }

    /// Scroll as little as needed to show an element inside this container.
    pub fn scroll_into_view(self, element: NodeRef) {
        self.send(Command::Reveal(element));
    }

    /// Bring a row of a [`virtual_list`](crate::virtual_list) to the top.
    pub fn scroll_to_index(self, index: usize) {
        self.scroll_to_index_aligned(index, RowAlign::Start);
    }

    /// Show a row of a [`virtual_list`](crate::virtual_list) at a place in the
    /// view, as far as the ends of the list allow. The row is held there, also
    /// while content around it arrives late, until the list is scrolled by
    /// something else or [reset](crate::Element::reset_on).
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    /// let cx = Scope::new_root();
    /// let scroll = cx.scroll_handle();
    /// // A message that was jumped to, in the middle of the view.
    /// scroll.scroll_to_index_aligned(120, RowAlign::Center);
    /// ```
    pub fn scroll_to_index_aligned(self, index: usize, align: RowAlign) {
        self.send(Command::ToIndex(index, align));
    }
}

/// Handle constructor on [`Scope`].
pub trait ScrollExt {
    /// A handle owned by this scope. Attach it with
    /// [`scroll_handle`](crate::Interactive::scroll_handle).
    fn scroll_handle(self) -> ScrollHandle;
}

impl ScrollExt for Scope {
    #[track_caller]
    fn scroll_handle(self) -> ScrollHandle {
        ScrollHandle {
            info: self.signal(ScrollInfo::default()),
            commands: self.signal(Vec::new()),
        }
    }
}
