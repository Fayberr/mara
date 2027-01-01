//! Pointers made from a program's own pictures, kept as long as somebody uses them.

use crate::desk::BackendKind;
use crate::events::map_cursor_icon;
use mara_cpu::{CpuRenderer, Target};
use mara_scene::{
    Cursor, CursorPicture, Damage, GlyphBitmap, GlyphKey, GlyphSource, ImageOp, Op, Scene,
};
use mara_types::{Color, CursorIcon, Rect};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CustomCursor, Window};

/// Larger ones are refused by some systems and cover what they point at.
const MAX_SIDE: u32 = 512;

/// More than a program shows within a short time.
const MAX_KEPT: usize = 16;

struct Kept {
    picture: CursorPicture,
    scale: f64,
    /// `None` when the system cannot show it.
    cursor: Option<CustomCursor>,
}

/// The pointers of all windows.
#[derive(Default)]
pub(crate) struct Pictures(Vec<Kept>);

impl Pictures {
    /// Gives back what no element and no window holds any more.
    pub fn release(&mut self) {
        self.0.retain(|kept| !kept.picture.is_last());
    }

    /// Shows `picture` in `window`, or what it names for when that fails.
    pub fn show(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: &Window,
        backend: BackendKind,
        picture: &CursorPicture,
    ) {
        let scale = window.scale_factor();
        let found = self
            .0
            .iter()
            .position(|kept| kept.scale == scale && kept.picture == *picture);
        let kept = match found {
            Some(at) => {
                let mut kept = self.0.remove(at);
                // The one in use now, so that `release` sees when it goes.
                kept.picture = picture.clone();
                kept
            }
            None => {
                // winit cannot say that making one failed on Windows. Then this stays.
                show_icon(window, picture.fallback());
                Kept {
                    picture: picture.clone(),
                    scale,
                    cursor: make(event_loop, backend, picture, scale),
                }
            }
        };
        match &kept.cursor {
            Some(cursor) => {
                window.set_cursor_visible(true);
                window.set_cursor(cursor.clone());
            }
            None => show_icon(window, kept.picture.fallback()),
        }
        if self.0.len() == MAX_KEPT {
            self.0.remove(0);
        }
        self.0.push(kept);
    }
}

pub(crate) fn show_icon(window: &Window, icon: CursorIcon) {
    match map_cursor_icon(icon) {
        Some(icon) => {
            window.set_cursor_visible(true);
            window.set_cursor(icon);
        }
        None => window.set_cursor_visible(false),
    }
}

/// The picture of a cursor, if it is one.
pub(crate) fn picture_of(cursor: &Cursor) -> Option<&CursorPicture> {
    match cursor {
        Cursor::Icon(_) => None,
        Cursor::Picture(picture) => Some(picture),
    }
}

fn make(
    event_loop: &ActiveEventLoop,
    backend: BackendKind,
    picture: &CursorPicture,
    scale: f64,
) -> Option<CustomCursor> {
    let drawn = draw(picture, scale)?;
    // X11 takes the bytes as they are and wants them multiplied. Everywhere else winit or the
    // system does that.
    let rgba = drawn.rgba(backend == BackendKind::X11);
    let (width, height) = (drawn.width as u16, drawn.height as u16);
    CustomCursor::from_rgba(rgba, width, height, drawn.hot.0, drawn.hot.1)
        .map_err(|error| eprintln!("mara: the picture cannot be a pointer: {error}"))
        .ok()
        .map(|source| event_loop.create_custom_cursor(source))
}

struct Drawn {
    /// Premultiplied, `0xAARRGGBB`.
    pixels: Vec<u32>,
    width: u32,
    height: u32,
    hot: (u16, u16),
}

impl Drawn {
    fn rgba(&self, multiplied: bool) -> Vec<u8> {
        let bytes = |&pixel: &u32| {
            let [b, g, r, a] = pixel.to_le_bytes();
            if multiplied || a == 0 {
                return [r, g, b, a];
            }
            let straight = |part: u8| {
                let (part, a) = (u32::from(part), u32::from(a));
                ((part * 255 + a / 2) / a).min(255) as u8
            };
            [straight(r), straight(g), straight(b), a]
        };
        self.pixels.iter().flat_map(bytes).collect()
    }
}

/// The picture in the pixels of a screen with this scale. `None` if it has no sensible size.
fn draw(picture: &CursorPicture, scale: f64) -> Option<Drawn> {
    let image = picture.image_for(scale as f32);
    let size = picture.size();
    let physical = |length: f32| (f64::from(length) * scale).round().max(1.0) as u32;
    let (width, height) = (physical(size.width), physical(size.height));
    if width > MAX_SIDE || height > MAX_SIDE || image.pixels.is_empty() {
        return None;
    }
    // Wayland wants a size that is whole in logical pixels too, and stretches or refuses others.
    let whole = |length: u32| {
        (length..length + 8)
            .find(|&l| {
                let logical = f64::from(l) / scale;
                (logical - logical.round()).abs() < 1e-6
            })
            .unwrap_or(length)
    };
    let (full_width, full_height) = (whole(width), whole(height));
    let mut pixels = vec![0; (full_width * full_height) as usize];
    if image.size == (width, height) {
        let rows = image.pixels.chunks_exact(width as usize);
        for (to, from) in pixels.chunks_exact_mut(full_width as usize).zip(rows) {
            to[..width as usize].copy_from_slice(from);
        }
    } else {
        let mut scene = Scene::new((full_width, full_height), Color::TRANSPARENT);
        let place = Rect::new(0.0, 0.0, width as f32, height as f32);
        scene.push(Op::Image(ImageOp::new(image.clone(), place)));
        let mut target = Target::new(&mut pixels, full_width, full_height);
        CpuRenderer::new().render(&scene, &Damage::Full, &mut NoGlyphs, &mut target);
    }
    let point = |at: f32, length: u32| {
        let at = (f64::from(at) * scale).round();
        at.clamp(0.0, f64::from(length - 1)) as u16
    };
    let hot = picture.hot();
    Some(Drawn {
        pixels,
        width: full_width,
        height: full_height,
        hot: (point(hot.x, width), point(hot.y, height)),
    })
}

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
    fn rasterize(&mut self, _key: &GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::Image;

    /// Left half red, right half see-through blue.
    fn halves(side: u32) -> Image {
        let pixel = |i: u32| {
            if i % side < side / 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 128]
            }
        };
        let rgba: Vec<u8> = (0..side * side).flat_map(pixel).collect();
        Image::from_straight_rgba8(side, side, &rgba).expect("an image")
    }

    #[test]
    fn a_picture_gets_the_pixels_of_each_scale() {
        let picture = CursorPicture::new(halves(20), (5.0, 10.0)).for_scale(2.0, halves(40));
        for (scale, side, hot) in [
            (1.0, 20, (5, 10)),
            (1.25, 25, (6, 13)),
            (1.5, 30, (8, 15)),
            (2.0, 40, (10, 20)),
            (3.0, 60, (15, 30)),
        ] {
            let drawn = draw(&picture, scale).expect("a pointer");
            assert_eq!((drawn.width, drawn.height), (side, side), "at {scale}");
            assert_eq!(drawn.hot, hot, "at {scale}");
            let middle = side / 2 * side;
            let rgba = |i: u32| {
                let all = drawn.rgba(false);
                all[i as usize * 4..][..4].to_vec()
            };
            assert_eq!(rgba(middle + 2), [255, 0, 0, 255], "at {scale}");
            assert_eq!(rgba(middle + side - 3), [0, 0, 255, 128], "at {scale}");
            let multiplied = drawn.rgba(true);
            let at = (middle + side - 3) as usize * 4;
            assert_eq!(multiplied[at..][..4], [0, 0, 128, 128], "at {scale}");
        }
    }

    #[test]
    fn odd_sizes_are_filled_up_and_wild_ones_refused() {
        let drawn = draw(&CursorPicture::new(halves(21), (90.0, -4.0)), 1.25).expect("a pointer");
        // 26 pixels of picture, and 30 are 24 logical ones.
        assert_eq!((drawn.width, drawn.height), (30, 30));
        assert_eq!(drawn.hot, (25, 0), "on the picture");
        assert_eq!(drawn.pixels[29], 0);
        assert!(draw(&CursorPicture::new(halves(300), (0.0, 0.0)), 2.0).is_none());
    }
}
