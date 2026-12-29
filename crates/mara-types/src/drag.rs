//! Outgoing OS drag-and-drop requests and intra-app data drop events.

use crate::{ClipboardImage, Point, SharedStr};
use std::path::PathBuf;

/// Payload carried by an outgoing drag or a drop between Mara windows.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DragData {
    /// One or more file paths.
    Files(Vec<PathBuf>),
    /// Plain UTF-8 text.
    Text(SharedStr),
    /// Straight-alpha RGBA8 image.
    Image(ClipboardImage),
}

/// Request to start an OS drag-and-drop operation from the current pointer press.
#[derive(Clone, Debug, PartialEq)]
pub struct DragRequest {
    pub data: DragData,
    /// Optional drag preview bitmap (straight-alpha RGBA8).
    pub image: Option<ClipboardImage>,
    /// Hotspot inside `image` in logical pixels; defaults to center when `None`.
    pub hotspot: Option<Point>,
}

impl DragRequest {
    /// Starts a drag carrying one or more files.
    pub fn files(paths: Vec<PathBuf>) -> Self {
        Self {
            data: DragData::Files(paths),
            image: None,
            hotspot: None,
        }
    }

    /// Starts a drag carrying plain UTF-8 text.
    pub fn text(text: impl Into<SharedStr>) -> Self {
        Self {
            data: DragData::Text(text.into()),
            image: None,
            hotspot: None,
        }
    }

    /// Starts a drag carrying an RGBA8 image.
    pub fn image(image: ClipboardImage) -> Self {
        Self {
            data: DragData::Image(image),
            image: None,
            hotspot: None,
        }
    }

    /// Attaches a preview bitmap shown under the cursor while dragging.
    pub fn with_image(mut self, image: ClipboardImage) -> Self {
        self.image = Some(image);
        self
    }

    /// Sets the cursor hotspot inside the preview image in logical pixels.
    pub fn with_hotspot(mut self, hotspot: Point) -> Self {
        self.hotspot = Some(hotspot);
        self
    }
}

/// Outcome reported when an outgoing drag finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragResult {
    /// A drop target accepted the payload.
    Completed,
    /// The drag was cancelled, rejected, or unsupported on the active backend.
    Cancelled,
}

/// A text/image/file drag-and-drop event delivered between Mara windows.
#[derive(Clone, Debug, PartialEq)]
pub enum DataDropEvent {
    Enter { position: Point, data: DragData },
    Over { position: Point },
    Leave,
    Drop { position: Point, data: DragData },
}
