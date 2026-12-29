use crate::{Sampling, Shape};
use mara_types::{Affine, Rect};
use std::sync::Arc;

/// Stable identity for an image and subsequent revisions of its pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ImageId(pub u64);

/// A cheap image handle with tightly packed top-down premultiplied BGRA8 pixels.
#[derive(Clone, Debug)]
pub struct Image {
    pub id: ImageId,
    pub size: (u32, u32),
    pub revision: u64,
    /// Promise by the caller that every pixel has alpha 255.
    pub opaque: bool,
    /// Row-major pixels represented numerically as 0xAARRGGBB.
    pub pixels: Arc<[u32]>,
}

impl Image {
    /// Creates a handle with `opaque` defaulting to `false`.
    /// Each change to the pixels, dimensions, or opacity needs a new revision.
    pub fn new(
        id: ImageId,
        size: (u32, u32),
        revision: u64,
        pixels: impl Into<Arc<[u32]>>,
    ) -> Self {
        Self {
            id,
            size,
            revision,
            opaque: false,
            pixels: pixels.into(),
        }
    }

    /// Records the caller's promise that every pixel has alpha 255.
    /// Setting this on an image with translucent pixels may cause renderers to skip blending.
    pub const fn with_opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    /// Whether the supplied data covers exactly one tightly packed image.
    pub fn has_valid_pixel_count(&self) -> bool {
        u64::from(self.size.0) * u64::from(self.size.1) == self.pixels.len() as u64
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        (self.id, self.size, self.revision, self.opaque)
            == (other.id, other.size, other.revision, other.opaque)
    }
}

impl Eq for Image {}

/// Draws an image into a destination shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageOp {
    pub image: Image,
    pub dest: Shape,
    /// The sampled rectangle in image pixels, or the full image when absent.
    pub src: Option<Rect>,
    pub quality: Sampling,
    pub opacity: f32,
    pub transform: Affine,
}

impl ImageOp {
    pub fn new(image: Image, dest: impl Into<Shape>) -> Self {
        Self {
            image,
            dest: dest.into(),
            src: None,
            quality: Sampling::Linear,
            opacity: 1.0,
            transform: Affine::IDENTITY,
        }
    }
}
