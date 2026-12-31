//! Frames from a picture.

use super::backgrounds::Repeat;
use mara_scene::Image;
use mara_types::Insets;
use std::sync::Arc;

/// A picture cut into nine parts, for [`frame`](crate::Styled::frame): four corners that
/// keep their size, four edges that go on between them, and a middle that fills the rest.
///
/// The parts are as wide as the border of the box. Without a border they are as wide as in
/// the picture, one pixel of it to a logical pixel, and take no room, so that padding says
/// how far the content stays away.
///
/// ```
/// use mara_ui::prelude::*;
/// # let picture = Image::from_premul_bgra8(3, 3, vec![0; 9].into()).unwrap();
/// // The outer 10 pixels of the picture are its corners and edges.
/// let bubble = row().padding((6.0, 14.0)).frame(Frame::new(picture, 10.0)).child("Hello");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Frame(Arc<FrameParts>);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameParts {
    pub(crate) image: Image,
    /// Pixels of the picture.
    pub(crate) cut: Insets,
    pub(crate) width: Option<Insets>,
    pub(crate) repeat: (Repeat, Repeat),
    pub(crate) hollow: bool,
    pub(crate) outset: f32,
    pub(crate) sharp: bool,
}

impl Frame {
    /// `cut` says how many pixels of the picture belong to its edges: one number,
    /// `(vertical, horizontal)`, or top, right, bottom and left as [`Insets`].
    pub fn new(image: Image, cut: impl Into<Insets>) -> Self {
        Self(Arc::new(FrameParts {
            image,
            cut: cut.into(),
            width: None,
            repeat: (Repeat::Once, Repeat::Once),
            hollow: false,
            outset: 0.0,
            sharp: false,
        }))
    }

    pub(crate) fn get(&self) -> &FrameParts {
        &self.0
    }

    fn parts(&mut self) -> &mut FrameParts {
        Arc::make_mut(&mut self.0)
    }

    /// How wide the edges are drawn, in logical pixels.
    pub fn width(mut self, width: impl Into<Insets>) -> Self {
        self.parts().width = Some(width.into());
        self
    }

    /// Repeats the edges and the middle. With [`Repeat::Once`], as from the start, they
    /// are stretched.
    pub fn repeat(self, repeat: Repeat) -> Self {
        self.repeat_xy(repeat, repeat)
    }

    /// Repeats them differently across, at the top and bottom, and down, at the sides.
    pub fn repeat_xy(mut self, across: Repeat, down: Repeat) -> Self {
        self.parts().repeat = (across, down);
        self
    }

    /// Leaves the middle of the picture out.
    pub fn hollow(mut self) -> Self {
        self.parts().hollow = true;
        self
    }

    /// Draws the frame this many logical pixels outside the box.
    pub fn outset(mut self, distance: f32) -> Self {
        self.parts().outset = distance;
        self
    }

    /// Keeps the pixels of an enlarged picture hard instead of blending them.
    pub fn sharp(mut self) -> Self {
        self.parts().sharp = true;
        self
    }
}
