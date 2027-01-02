//! CPU-rendered pictures of an element tree or a frame, available with `export`.

use crate::{Affine, ClipboardImage, Color, Image, IntoElement, Size, Ui, UiConfig};
use mara_cpu::{CpuRenderer, Target};
use mara_reactive::Scope;
use mara_scene::{Damage, GlyphSource, Scene, host::WindowContent};
use std::collections::TryReserveError;
use std::fmt;

/// Output settings for a frame that has already been painted.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Physical output pixels per Mara logical pixel.
    pub scale: f32,
    /// Replaces the scene's clear color when set. Use `Color::TRANSPARENT`
    /// for transparent pixels wherever content does not cover the background.
    pub clear: Option<Color>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scale: 1.0,
            clear: None,
        }
    }
}

/// A picture could not be rendered, converted or encoded.
#[derive(Debug)]
pub enum Error {
    /// The scale or resulting dimensions are out of range.
    Dimensions,
    /// A supplied image does not have the declared number of pixels.
    Pixels,
    /// The output pixel buffer could not be allocated.
    Allocation(TryReserveError),
    /// The PNG could not be encoded.
    Png(png::EncodingError),
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dimensions => out.write_str("picture size or scale is out of range"),
            Self::Pixels => out.write_str("picture pixel count does not match its size"),
            Self::Allocation(error) => write!(out, "could not allocate picture pixels: {error}"),
            Self::Png(error) => write!(out, "could not encode picture: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Allocation(error) => Some(error),
            Self::Png(error) => Some(error),
            _ => None,
        }
    }
}

/// Lays out and draws a fresh element tree at `config.size` and `config.scale`.
///
/// The tree is mounted offscreen and dropped after its first frame. Use
/// `config.clear = Color::TRANSPARENT` to leave uncovered pixels clear.
pub fn element<E: IntoElement>(
    view: impl FnOnce(Scope) -> E,
    config: UiConfig,
) -> Result<Image, Error> {
    let size = dimensions(config.size, config.scale)?;
    let mut ui = Ui::new(view, config);
    let frame = ui.frame((ui.clock)());
    render(frame.scene, frame.glyphs, size)
}

impl Ui {
    /// Draws the last painted frame at a chosen scale without relayout or
    /// changing the live scene. Geometry and glyphs are replayed into a fresh
    /// CPU buffer. Native child windows and out-of-window popups are separate
    /// surfaces.
    pub fn export_picture(&self, options: Options) -> Result<Image, Error> {
        let (viewport, source_scale) = self.viewport();
        let size = dimensions(viewport, options.scale)?;
        let factor = options.scale / source_scale;
        if !factor.is_finite() || !factor.recip().is_finite() {
            return Err(Error::Dimensions);
        }
        let source = self.scene();
        let clear = options.clear.unwrap_or(source.clear);
        let mut glyphs = self.text.clone();
        if factor == 1.0 && clear == source.clear {
            return render(source, &mut glyphs, size);
        }
        let mut ops = source.ops().to_vec();
        if factor != 1.0 {
            let to = Affine::scale(factor, factor);
            for op in &mut ops {
                super::paint::scale_for_export(op, factor, to);
            }
        }
        let scene = Scene::from_ops(size, clear, ops);
        render(&scene, &mut glyphs, size)
    }
}

/// Encodes straight-alpha RGBA PNG bytes from an exported or app-supplied image.
pub fn png(image: &Image) -> Result<Vec<u8>, Error> {
    let pixels = rgba8(image)?;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.size.0, image.size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(Error::Png)?;
    writer.write_image_data(&pixels).map_err(Error::Png)?;
    writer.finish().map_err(Error::Png)?;
    Ok(bytes)
}

/// Converts premultiplied image pixels into the clipboard's straight RGBA8 format.
pub fn clipboard_image(image: &Image) -> Result<ClipboardImage, Error> {
    Ok(ClipboardImage {
        width: image.size.0,
        height: image.size.1,
        rgba: rgba8(image)?.into(),
    })
}

pub(crate) fn rgba8(image: &Image) -> Result<Vec<u8>, Error> {
    let count = pixel_count(image.size)?;
    if image.pixels.len() != count {
        return Err(Error::Pixels);
    }
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(count * 4)
        .map_err(Error::Allocation)?;
    for pixel in image.pixels.iter() {
        let [b, g, r, a] = pixel.to_le_bytes();
        let a32 = u32::from(a);
        let straight = |channel: u8| {
            (u32::from(channel) * 255 + a32 / 2)
                .checked_div(a32)
                .unwrap_or(0)
                .min(255) as u8
        };
        rgba.extend([straight(r), straight(g), straight(b), a]);
    }
    Ok(rgba)
}

fn dimensions(size: Size, scale: f32) -> Result<(u32, u32), Error> {
    let pixels = |logical: f32| {
        let scaled = (logical * scale).round();
        (scaled >= 1.0 && f64::from(scaled) <= f64::from(i32::MAX)).then_some(scaled as u32)
    };
    if !scale.is_finite() || scale <= 0.0 {
        return Err(Error::Dimensions);
    }
    let size = (
        pixels(size.width).ok_or(Error::Dimensions)?,
        pixels(size.height).ok_or(Error::Dimensions)?,
    );
    pixel_count(size)?;
    Ok(size)
}

fn pixel_count((width, height): (u32, u32)) -> Result<usize, Error> {
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(Error::Dimensions);
    }
    (width as usize)
        .checked_mul(height as usize)
        .filter(|&count| count <= isize::MAX as usize / 4)
        .ok_or(Error::Dimensions)
}

fn render(scene: &Scene, glyphs: &mut dyn GlyphSource, size: (u32, u32)) -> Result<Image, Error> {
    if scene.size != size {
        return Err(Error::Dimensions);
    }
    let (width, height) = size;
    let count = pixel_count(size)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).map_err(Error::Allocation)?;
    pixels.resize(count, 0);
    CpuRenderer::new().render(
        scene,
        &Damage::Full,
        glyphs,
        &mut Target::new(&mut pixels, width, height),
    );
    Image::from_premul_bgra8(width, height, pixels.into()).map_err(|_| Error::Pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;
    use std::io::Cursor;

    #[test]
    fn png_and_clipboard_keep_translucent_channels_and_export_scale() {
        for scale in [1.0, 1.25] {
            let image = element(
                |_| column().child(row().size(8.0).bg(Color::rgba8(255, 0, 255, 128))),
                UiConfig {
                    size: Size::new(16.0, 16.0),
                    scale,
                    clear: Color::TRANSPARENT,
                    system_fonts: false,
                    ..UiConfig::default()
                },
            )
            .expect("picture");
            let edge = (16.0 * scale) as u32;
            assert_eq!(image.size, (edge, edge));
            assert_eq!(image.pixels[0], 0x80800080);
            assert_eq!(image.pixels[edge as usize - 1], 0);
            let clipboard = clipboard_image(&image).expect("clipboard RGBA");
            assert_eq!(&clipboard.rgba[..4], &[255, 0, 255, 128]);
            let png = png(&image).expect("PNG bytes");
            let mut reader = png::Decoder::new(Cursor::new(png))
                .read_info()
                .expect("PNG header");
            let mut data = vec![0; reader.output_buffer_size().expect("PNG size")];
            reader.next_frame(&mut data).expect("RGBA pixels");
            assert_eq!(data.as_slice(), clipboard.rgba.as_ref());
        }
    }

    #[test]
    fn invalid_output_is_rejected_before_mounting() {
        for scale in [f32::NAN, f32::INFINITY, 0.0, -1.0, f32::MAX] {
            let result = element(
                |_| -> Element { panic!("invalid output mounted a view") },
                UiConfig {
                    scale,
                    ..UiConfig::default()
                },
            );
            assert!(matches!(result, Err(Error::Dimensions)));
        }
        let invalid = Image::new(ImageId::unique(), (10, 10), 0, [0]);
        assert!(matches!(png(&invalid), Err(Error::Pixels)));
    }

    #[test]
    fn rescaling_a_live_frame_moves_masks_and_projected_backdrops() {
        let color = Color::hex(0x5084bc);
        let mut ui = Ui::new(
            |_| {
                stack().child(row().size(80.0).bg(color)).child(
                    stack()
                        .absolute()
                        .left(12.0)
                        .top(12.0)
                        .size(28.0)
                        .rotate_y(35.0)
                        .perspective(220.0)
                        .mask(Color::WHITE)
                        .child(row().size(28.0).backdrop_filter(Filter::Sepia(1.0))),
                )
            },
            UiConfig {
                size: Size::new(80.0, 80.0),
                system_fonts: false,
                ..UiConfig::default()
            },
        );
        ui.frame((ui.clock)());
        let before = ui.stats();
        let same_scale = ui
            .export_picture(Options::default())
            .expect("original scale");
        let enlarged = ui
            .export_picture(Options {
                scale: 1.25,
                clear: Some(Color::TRANSPARENT),
            })
            .expect("scaled");
        assert_eq!(same_scale.pixels[26 * 80 + 26], 0xffa89675);
        assert_eq!(enlarged.pixels[32 * 100 + 32], 0xffa89675);
        assert_eq!(enlarged.pixels[75 * 100 + 75], 0xff5084bc);
        assert_eq!(ui.scene().size, (80, 80));
        assert_eq!(ui.scene().clear, Color::WHITE);
        assert_eq!(ui.stats().paint_passes, before.paint_passes);
    }
}
