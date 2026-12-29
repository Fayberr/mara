//! Embedded color bitmaps (`CBDT` and `sbix`), resampled from the nearest larger strike.

use mara_scene::{GlyphBitmap, GlyphFormat, GlyphKey};
use skrifa::bitmap::{BitmapData, BitmapGlyph, BitmapStrikes, Origin};
use skrifa::instance::Size;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId};
use std::io::Cursor;

/// Strikes are around 100 to 160 pixels; anything far beyond that is a broken font.
const MAX_STRIKE: u32 = 2048;

/// A premultiplied BGRA image.
struct Image {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

/// Returns `None` for glyphs without a color bitmap.
pub(super) fn rasterize(face: &FontRef<'_>, id: GlyphId, key: &GlyphKey) -> Option<GlyphBitmap> {
    let px = key.size.to_px();
    let glyph = BitmapStrikes::new(face).glyph_for_size(Size::new(px), id)?;
    let image = decode(&glyph)?;
    if !(glyph.ppem_x > 0.0 && glyph.ppem_y > 0.0) {
        return None;
    }
    let (sx, sy) = (px / glyph.ppem_x, px / glyph.ppem_y);

    // Where the scaled bitmap's left and top edges are, from the glyph origin, y up.
    let (left, top) = match glyph.placement_origin {
        Origin::TopLeft => (glyph.inner_bearing_x * sx, glyph.inner_bearing_y * sy),
        Origin::BottomLeft => {
            let upem = f32::from(face.head().ok()?.units_per_em().max(1));
            let font_unit = px / upem;
            let left = glyph.bearing_x * font_unit + glyph.inner_bearing_x * sx;
            let bottom = glyph.bearing_y * font_unit + glyph.inner_bearing_y * sy;
            (left, bottom + image.height as f32 * sy)
        }
    };
    let left = left + f32::from(key.subpixel_x % 4) * 0.25;
    let origin_x = left.floor();
    let origin_y = top.ceil();
    let scaled = resample(&image, sx, sy, left - origin_x, origin_y - top)?;
    Some(GlyphBitmap {
        left: origin_x as i32,
        top: origin_y as i32,
        width: scaled.width as u32,
        height: scaled.height as u32,
        format: GlyphFormat::Bgra,
        data: scaled.data,
    })
}

fn decode(glyph: &BitmapGlyph<'_>) -> Option<Image> {
    if glyph.width > MAX_STRIKE || glyph.height > MAX_STRIKE {
        return None;
    }
    match glyph.data {
        BitmapData::Png(bytes) => decode_png(bytes),
        BitmapData::Bgra(bytes) => {
            let (width, height) = (glyph.width as usize, glyph.height as usize);
            let data = bytes.get(..width * height * 4)?.to_vec();
            Some(Image {
                width,
                height,
                data,
            })
        }
        // Monochrome strikes are not color glyphs; the outline serves better.
        BitmapData::Mask(_) => None,
    }
}

fn decode_png(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width > MAX_STRIKE || info.height > MAX_STRIKE {
        return None;
    }
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buffer).ok()?;
    let (width, height) = (frame.width as usize, frame.height as usize);
    let channels = match frame.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::GrayscaleAlpha => 2,
        _ => return None,
    };
    let mut data = Vec::with_capacity(width * height * 4);
    for p in buffer
        .get(..width * height * channels)?
        .chunks_exact(channels)
    {
        let (r, g, b, a) = match *p {
            [r, g, b, a] => (r, g, b, a),
            [v, a] => (v, v, v, a),
            _ => return None,
        };
        let premultiply = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        data.extend([premultiply(b), premultiply(g), premultiply(r), a]);
    }
    Some(Image {
        width,
        height,
        data,
    })
}

/// Area averages `image` into one scaled by `sx` and `sy` and shifted by a fraction of a pixel.
/// Averaging premultiplied values keeps edges free of dark fringes.
fn resample(image: &Image, sx: f32, sy: f32, shift_x: f32, shift_y: f32) -> Option<Image> {
    let width = (image.width as f32 * sx + shift_x).ceil().max(0.0) as usize;
    let height = (image.height as f32 * sy + shift_y).ceil().max(0.0) as usize;
    if width > MAX_STRIKE as usize * 2 || height > MAX_STRIKE as usize * 2 {
        return None;
    }
    let columns = coverage(width, image.width, sx, shift_x);
    let rows = coverage(height, image.height, sy, shift_y);
    let mut data = vec![0u8; width * height * 4];
    for (y, row) in rows.iter().enumerate() {
        for (x, column) in columns.iter().enumerate() {
            let mut sum = [0.0f32; 4];
            for &(source_y, wy) in row {
                for &(source_x, wx) in column {
                    let at = (source_y * image.width + source_x) * 4;
                    for (total, &value) in sum.iter_mut().zip(&image.data[at..at + 4]) {
                        *total += f32::from(value) * wx * wy;
                    }
                }
            }
            let at = (y * width + x) * 4;
            for (out, total) in data[at..at + 4].iter_mut().zip(sum) {
                *out = (total + 0.5).min(255.0) as u8;
            }
        }
    }
    Some(Image {
        width,
        height,
        data,
    })
}

/// For every destination pixel along one axis, the source pixels under it and the share of the
/// destination pixel each covers.
fn coverage(count: usize, source: usize, scale: f32, shift: f32) -> Vec<Vec<(usize, f32)>> {
    (0..count)
        .map(|i| {
            let start = (i as f32 - shift) / scale;
            let end = (i as f32 + 1.0 - shift) / scale;
            let first = start.floor().max(0.0) as usize;
            let last = (end.ceil().max(0.0) as usize).min(source);
            (first..last)
                .filter_map(|j| {
                    let overlap = end.min(j as f32 + 1.0) - start.max(j as f32);
                    (overlap > 0.0).then_some((j, overlap * scale))
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_the_covered_area() {
        let image = Image {
            width: 8,
            height: 8,
            data: vec![255; 8 * 8 * 4],
        };
        for (scale, shift) in [(0.5, 0.0), (0.3, 0.25), (1.0, 0.0), (1.7, 0.6)] {
            let out = resample(&image, scale, scale, shift, shift).unwrap();
            let alpha: f32 = out.data.chunks(4).map(|p| f32::from(p[3]) / 255.0).sum();
            let expected = (8.0 * scale) * (8.0 * scale);
            assert!((alpha - expected).abs() < 0.2, "{scale} {alpha} {expected}");
        }
    }
}
