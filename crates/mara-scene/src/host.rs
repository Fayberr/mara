//! The boundary between a window's content and whatever drives it: a real window or a test.

pub use crate::access::{
    AccessActionRequest, AccessDetail, AccessNodeAction, AccessNodeData, AccessNodeId,
    AccessNodeRole, AccessNodeState, AccessSort, AccessTextSelection, AccessTreeUpdate,
};
use crate::{CursorPicture, GlyphSource, Scene};
#[cfg(feature = "native-view")]
pub mod native;
use mara_types::{
    Attention, ClickThrough, ClipboardImage, CursorIcon, DragRequest, EdgeReserve, FocusPolicy,
    IntRect, MonitorPlacement, Rect, SharedStr, WindowEvent, WindowLayer,
};
use std::{fmt, sync::Arc, time::Instant};

/// Content that fills one window. Lengths are logical pixels, the scene is in physical pixels.
pub trait WindowContent {
    /// Feeds one event. The host calls [`frame`](Self::frame) later if a redraw is due.
    fn handle(&mut self, event: WindowEvent) -> EventResult;

    /// Flushes effects, advances animations, lays out and paints.
    ///
    /// Calling it without any change returns an identical scene.
    fn frame(&mut self, now: Instant) -> Frame<'_>;

    /// When the host must call `frame` again if no event arrives first.
    fn next_wakeup(&self) -> Wakeup;

    /// Drains what the content wants from its window. Called after `handle` and after `frame`.
    fn take_requests(&mut self) -> Vec<HostRequest>;

    /// Installs a function that wakes a sleeping host from any thread.
    fn set_waker(&mut self, waker: Arc<dyn Fn() + Send + Sync>);

    /// Native children mounted in this window, with placement from its latest frame.
    #[cfg(feature = "native-view")]
    fn native_views(&self) -> Vec<native::MountedView> {
        Vec::new()
    }

    /// Tells the content whether an assistive tool is listening.
    ///
    /// Content should allocate nothing while `false` and drop cached snapshots
    /// when deactivated.
    fn set_access_active(&mut self, _active: bool) {}

    /// Returns a full or incremental accessibility tree update if active and changed.
    fn take_access_update(&mut self, _full: bool) -> Option<AccessTreeUpdate> {
        None
    }

    /// Executes an action requested by assistive technology.
    fn perform_access_action(&mut self, _request: AccessActionRequest) -> bool {
        false
    }

    /// Content whose overlays may leave the window, in small windows of their
    /// own, returns itself here. Content that wraps such content forwards this
    /// one method. With `None`, overlays stay inside the window.
    fn popup_content(&mut self) -> Option<&mut dyn PopupContent> {
        None
    }
}

/// The part of [`WindowContent`] a host needs to show overlays outside the
/// window. Pointer input from a popup window arrives through
/// [`WindowContent::handle`] like any other, in the window's coordinates, which
/// for a popup reach past its edges.
pub trait PopupContent {
    /// Whether an open overlay needs [`set_popup_areas`](Self::set_popup_areas),
    /// which was never called. Asked before each frame: a host may wait with
    /// finding the areas until one does. Brings the content up to date first.
    fn needs_popup_areas(&mut self, _now: Instant) -> bool {
        false
    }

    /// Where popups may go: the work area of each monitor, in logical pixels
    /// from the top left of the window's content. Empty where the host cannot
    /// show popups.
    fn set_popup_areas(&mut self, areas: &[Rect]);

    /// Whether popup windows can be translucent, which they can unless the
    /// host says otherwise. Where they cannot, there is no shadow, and panels
    /// are painted with square corners.
    fn set_popup_translucency(&mut self, _translucent: bool) {}

    /// From now on, what a popup shows is left out of
    /// [`WindowContent::take_access_update`] and is in that popup's own tree.
    /// For hosts that give every popup window a tree of its own.
    fn split_access(&mut self) {}

    /// The accessibility tree of one popup, in full or with what changed, with
    /// bounds in the window's coordinates. Its focus is its root while the
    /// focus is elsewhere. `None` while nothing is listening, see
    /// [`WindowContent::set_access_active`].
    fn take_popup_access_update(&mut self, _id: u64, _full: bool) -> Option<AccessTreeUpdate> {
        None
    }

    /// The window was moved, minimized or otherwise displaced: popups that
    /// close by themselves do so now, without an exit animation.
    fn dismiss_popups(&mut self);

    /// The popups of the last [`WindowContent::frame`], bottom first.
    fn popups(&self) -> &[Popup];

    /// The painted content of one of [`popups`](Self::popups), for a surface of
    /// the size of its `area` that starts fully transparent.
    fn popup_frame(&mut self, id: u64) -> Option<Frame<'_>>;
}

/// An overlay that needs a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Popup {
    /// The same as long as the overlay is open.
    pub id: u64,
    /// Where the window goes, in physical pixels from the top left of the
    /// window's content, shadow included.
    pub area: IntRect,
    /// The part of `area` that takes the pointer, relative to its top left.
    /// Empty for a popup the pointer passes through.
    pub input: IntRect,
    /// The popup's own box without its shadow, relative to the top left of
    /// `area`. A host that cannot show translucency shows only this.
    pub content: IntRect,
    pub kind: PopupKind,
}

/// What a popup is, for the window system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKind {
    /// Menus, selects and popovers.
    Menu,
    Tooltip,
}

/// One painted frame, borrowed from the content.
pub struct Frame<'a> {
    pub scene: &'a Scene,
    pub glyphs: &'a mut dyn GlyphSource,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("scene", self.scene)
            .finish_non_exhaustive()
    }
}

/// When content needs its next frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wakeup {
    /// Sleep until an event or the waker arrives. This is the normal state.
    #[default]
    Idle,
    At(Instant),
    /// An animation is running: draw at the next display refresh.
    NextFrame,
}

/// What the content did with an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventResult {
    /// The content used the event, so the host should not apply its own default.
    pub handled: bool,
    /// Something changed and `frame` should be called.
    pub redraw: bool,
    /// Answers `CloseRequested`: keep the window open.
    pub prevent_close: bool,
}

/// An action only the window or the OS can perform.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum HostRequest {
    SetCursor(CursorIcon),
    /// Shows a picture of the program as the pointer, until the next of these two. A host that
    /// cannot do this shows [`CursorPicture::fallback`].
    SetCursorPicture(CursorPicture),
    SetTitle(SharedStr),
    WriteClipboard(SharedStr),
    /// Answered with `WindowEvent::ClipboardText`.
    ReadClipboard,
    /// Copies straight RGBA8 pixels to the clipboard.
    WriteClipboardImage(ClipboardImage),
    /// Answered with `WindowEvent::ClipboardImage`.
    ReadClipboardImage,
    /// Caret area for the input method window. `None` turns text input off.
    SetImeArea(Option<Rect>),
    /// Starts an OS drag-and-drop operation with files, text, or an image.
    StartDrag(DragRequest),
    /// Starts an OS window move from the current pointer press.
    DragWindow,
    DragResize(ResizeEdge),
    SetTitlebar(TitlebarRegions),
    Minimize,
    ToggleMaximize,
    SetFullscreen(bool),
    Close,
    /// Shows the window in front of the others and gives it the keyboard, as
    /// far as the system's rules against stealing focus allow.
    BringToFront,
    /// Asks the user to look at a window that is not in front.
    RequestAttention(Attention),
    /// Controls whether pointer clicks hit the window or pass through below it.
    SetClickThrough(ClickThrough),
    /// Controls whether the window accepts keyboard focus.
    SetFocusPolicy(FocusPolicy),
    /// Controls whether the window appears in the taskbar and Alt+Tab.
    SetShowInTaskbar(bool),
    /// Sets the window's stacking layer relative to normal windows.
    SetLayer(WindowLayer),
    /// Reserves or releases a screen edge for this window.
    SetEdgeReserve(Option<EdgeReserve>),
    /// Moves the window relative to a monitor corner, edge, or center.
    PlaceOnMonitor(MonitorPlacement),
    /// Requests a fresh monitor snapshot via `WindowEvent::MonitorsChanged`.
    RefreshMonitors,
    /// From now on the host tells the window the accent color, the text size and whether less
    /// transparency is wanted: what holds as soon as it knows, then every change. Most windows
    /// never ask, and then nothing is read.
    FollowSystemLook,
}

/// Where a custom title bar's parts are, so the OS can treat them natively.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitlebarRegions {
    /// Areas that move the window and open its system menu.
    pub drag: Vec<Rect>,
    /// Interactive areas inside `drag`, such as tabs or a search field.
    pub interactive: Vec<Rect>,
    /// Hovering this shows Snap Layouts on Windows.
    pub maximize_button: Option<Rect>,
}

/// The window edge a resize starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResizeEdge {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}
