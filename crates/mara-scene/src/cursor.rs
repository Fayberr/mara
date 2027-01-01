//! The mouse pointer as a named shape or as a picture of the program's own.

use crate::{Image, ImageId};
use mara_types::{CursorIcon, Point, Size};
use std::sync::Arc;

/// What the mouse pointer looks like: a [`CursorIcon`] of the system or a [`CursorPicture`].
#[derive(Clone, Debug, PartialEq)]
pub enum Cursor {
    Icon(CursorIcon),
    Picture(CursorPicture),
}

impl Default for Cursor {
    fn default() -> Self {
        Self::Icon(CursorIcon::Default)
    }
}

impl From<CursorIcon> for Cursor {
    fn from(icon: CursorIcon) -> Self {
        Self::Icon(icon)
    }
}

impl From<CursorPicture> for Cursor {
    fn from(picture: CursorPicture) -> Self {
        Self::Picture(picture)
    }
}

/// An own picture for the mouse pointer. Cheap to clone.
///
/// ```
/// use mara_scene::{CursorPicture, Image};
/// use mara_types::CursorIcon;
/// # let draw = |side: u32| Image::from_straight_rgba8(side, side, &vec![255; (side * side * 4) as usize]).unwrap();
/// let (small, large) = (draw(24), draw(48));
/// // The tip is 2 pixels from the left and from the top.
/// let brush = CursorPicture::new(small, (2.0, 2.0))
///     .for_scale(2.0, large)
///     .or(CursorIcon::Crosshair);
/// ```
#[derive(Clone, Debug)]
pub struct CursorPicture(Arc<Parts>);

#[derive(Clone, Debug)]
struct Parts {
    /// Scale and picture, the one for scale 1 first.
    images: Vec<(f32, Image)>,
    hot: Point,
    fallback: CursorIcon,
}

impl CursorPicture {
    /// A pointer that shows `image`, one image pixel for each logical pixel. The second value is
    /// the point of it that clicks, in logical pixels from the left and from the top.
    ///
    /// On a screen with another scale the picture is resized, unless there is one
    /// [`for_scale`](Self::for_scale). Above 512 screen pixels the [`fallback`](Self::or) shows.
    pub fn new(image: Image, (x, y): (f32, f32)) -> Self {
        Self(Arc::new(Parts {
            images: vec![(1.0, image)],
            hot: Point::new(x, y),
            fallback: CursorIcon::Default,
        }))
    }

    /// Adds the same picture drawn for screens with this scale, such as 1.25 or 2: with
    /// `scale` times as many pixels in each direction. A screen takes the next larger one.
    pub fn for_scale(mut self, scale: f32, image: Image) -> Self {
        if scale.is_finite() && scale > 0.0 {
            let images = &mut Arc::make_mut(&mut self.0).images;
            match images.iter_mut().find(|(s, _)| *s == scale) {
                Some(slot) => slot.1 = image,
                None => images.push((scale, image)),
            }
        }
        self
    }

    /// What shows where the system cannot show the picture. The arrow unless set.
    pub fn or(mut self, icon: CursorIcon) -> Self {
        Arc::make_mut(&mut self.0).fallback = icon;
        self
    }

    pub fn fallback(&self) -> CursorIcon {
        self.0.fallback
    }

    /// The point that clicks, in logical pixels.
    pub fn hot(&self) -> Point {
        self.0.hot
    }

    /// Logical size.
    pub fn size(&self) -> Size {
        let (width, height) = self.0.images[0].1.size;
        Size::new(width as f32, height as f32)
    }

    /// The picture that looks best at `scale`: the smallest that has enough pixels, or else the
    /// largest.
    pub fn image_for(&self, scale: f32) -> &Image {
        let images = &self.0.images;
        let enough = images.iter().filter(|(s, _)| *s >= scale - 0.001);
        enough
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .or_else(|| images.iter().max_by(|a, b| a.0.total_cmp(&b.0)))
            .map_or(&images[0].1, |(_, image)| image)
    }

    /// Whether nobody but the caller holds this picture any more, for a host's cache.
    #[doc(hidden)]
    pub fn is_last(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

/// Equal when they show the same, which makes setting the same pointer again free.
impl PartialEq for CursorPicture {
    fn eq(&self, other: &Self) -> bool {
        fn key((scale, image): &(f32, Image)) -> (f32, ImageId, u64) {
            (*scale, image.id, image.revision)
        }
        Arc::ptr_eq(&self.0, &other.0)
            || self.0.hot == other.0.hot
                && self.0.fallback == other.0.fallback
                && self
                    .0
                    .images
                    .iter()
                    .map(key)
                    .eq(other.0.images.iter().map(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(side: u32) -> Image {
        let rgba = vec![200; (side * side * 4) as usize];
        Image::from_straight_rgba8(side, side, &rgba).expect("an image")
    }

    #[test]
    fn each_scale_takes_the_next_larger_picture() {
        let picture = CursorPicture::new(square(20), (3.0, 4.0))
            .for_scale(2.0, square(40))
            .for_scale(1.25, square(25));
        let side = |scale| picture.image_for(scale).size.0;
        assert_eq!(
            [0.5, 1.0, 1.1, 1.25, 1.5, 2.0, 3.0].map(side),
            [20, 20, 25, 25, 40, 40, 40]
        );
        assert_eq!(picture.size(), Size::new(20.0, 20.0), "whatever the scale");
        // Nonsense is not taken, and the same scale again replaces.
        let odd = picture
            .for_scale(f32::NAN, square(1))
            .for_scale(0.0, square(1));
        let again = odd.for_scale(2.0, square(44));
        assert_eq!(again.image_for(2.0).size.0, 44);
        assert_eq!(again.image_for(0.1).size.0, 20);
    }

    #[test]
    fn equal_means_it_shows_the_same() {
        let image = square(8);
        let one = CursorPicture::new(image.clone(), (1.0, 1.0));
        assert_eq!(one, CursorPicture::new(image.clone(), (1.0, 1.0)));
        assert_ne!(one, CursorPicture::new(image.clone(), (2.0, 1.0)));
        assert_ne!(one, CursorPicture::new(square(8), (1.0, 1.0)));
        assert_ne!(one, one.clone().or(CursorIcon::Grab));
        assert_ne!(one, one.clone().for_scale(2.0, square(16)));
    }
}
