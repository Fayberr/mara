//! Window file drag-and-drop events.

use crate::Point;
use std::path::PathBuf;

/// An OS file drag-and-drop update targeting the element under `position`.
#[derive(Clone, Debug, PartialEq)]
pub enum FileDropEvent {
    /// Dragged files entered the window (or an additional file joined the drag).
    Enter {
        position: Point,
        paths: Vec<PathBuf>,
    },
    /// Dragged files moved over the window.
    Over { position: Point },
    /// Dragged files left the window or the drag was cancelled.
    Leave,
    /// Files were dropped onto the window.
    Drop {
        position: Point,
        paths: Vec<PathBuf>,
    },
}
