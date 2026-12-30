//! Optional native children. They are hosted by the window outside the display list.

use crate::Shape;
use mara_types::Rect;
use std::{fmt::Debug, rc::Rc, sync::Arc};

/// Physical client coordinates of a mounted child.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// Unclipped content box.
    pub bounds: Rect,
    /// Rectangular intersection of the content, ancestors and window.
    pub visible: Rect,
    /// Rounded silhouettes that further clip the child.
    pub rounded_clips: Vec<Shape>,
    /// A Mara overlay needs to draw in front of this child.
    pub covered: bool,
    /// The leaf currently owns Mara keyboard focus.
    pub focused: bool,
    /// Shift-Tab entered this leaf from the next element.
    pub focus_backward: bool,
}

/// A mounted leaf and its most recent placement. A hidden leaf, or one placed
/// under a non-rectangular, non-rounded path clip, has `placement: None`.
#[derive(Debug)]
pub struct MountedView {
    pub id: u64,
    pub view: Rc<dyn NativeView>,
    pub placement: Option<Placement>,
}

/// Focus initiated by a native child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFocus {
    Entered,
    Next,
    Previous,
}

/// A child driven entirely on its owning window thread.
pub trait NativeView: Debug {
    /// Attaches this child to a Win32 parent. May start asynchronous work.
    ///
    /// # Safety
    /// The caller owns a valid HWND on this thread. The window outlives the
    /// attachment, and the caller calls `close` before destroying it.
    unsafe fn attach(&self, parent: isize, wake: Arc<dyn Fn() + Send + Sync>);

    /// Sets the latest placement, or hides the child.
    fn place(&self, placement: Option<&Placement>);

    /// Tears down the child and cancels pending attachment.
    fn close(&self);

    /// Notifies the child after the parent moves on screen.
    fn parent_moved(&self) {}

    /// Takes a pending focus request.
    fn take_focus(&self) -> Option<NativeFocus> {
        None
    }
}
