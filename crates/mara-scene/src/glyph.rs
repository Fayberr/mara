use crate::Brush;
use mara_types::Affine;
use std::sync::Arc;

/// Identifies a font face in its glyph source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontId(pub u32);

/// An unsigned 26.6 fixed-point pixel size used in glyph cache keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FixedSize(pub u32);

impl FixedSize {
    /// Rounds to the nearest 1/64 pixel. Negative and NaN sizes become zero.
    pub fn from_px(px: f32) -> Self {
        Self((px * 64.0).round() as u32)
    }

    pub fn to_px(self) -> f32 {
        self.0 as f32 / 64.0
    }
}

impl From<f32> for FixedSize {
    fn from(value: f32) -> Self {
        Self::from_px(value)
    }
}

/// An f32 cache key using exact IEEE bits, including signed zeros and NaN payloads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct F32Key(u32);

impl F32Key {
    pub const fn new(value: f32) -> Self {
        Self(value.to_bits())
    }

    pub const fn get(self) -> f32 {
        f32::from_bits(self.0)
    }
}

impl From<f32> for F32Key {
    fn from(value: f32) -> Self {
        Self::new(value)
    }
}

/// One positioned glyph; x and y are relative to the run's local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

impl Glyph {
    pub const fn new(id: u32, x: f32, y: f32) -> Self {
        Self { id, x, y }
    }
}

/// Positioned glyphs of one font, size, brush, and set of font variations.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    pub font: FontId,
    pub size: f32,
    pub brush: Brush,
    pub glyphs: Arc<[Glyph]>,
    pub transform: Affine,
    /// Normalized 2.14 variation coordinates in font axis order.
    pub coords: Arc<[i16]>,
    /// Synthetic horizontal shear factor.
    pub skew: f32,
    pub embolden: bool,
}

impl GlyphRun {
    pub fn new(
        font: FontId,
        size: f32,
        brush: impl Into<Brush>,
        glyphs: impl Into<Arc<[Glyph]>>,
    ) -> Self {
        Self {
            font,
            size,
            brush: brush.into(),
            glyphs: glyphs.into(),
            transform: Affine::IDENTITY,
            coords: Arc::default(),
            skew: 0.0,
            embolden: false,
        }
    }

    /// Forms a raster key for the renderer's choice of effective pixel size and mode.
    pub fn glyph_key(
        &self,
        glyph: u32,
        size: FixedSize,
        subpixel_x: u8,
        mode: GlyphMode,
    ) -> GlyphKey {
        GlyphKey {
            font: self.font,
            glyph,
            size,
            subpixel_x,
            mode,
            coords: self.coords.clone(),
            skew: self.skew.into(),
            embolden: self.embolden,
        }
    }
}

/// Rasterization mode selected once per run by the renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlyphMode {
    #[default]
    Gray,
    Lcd,
}

/// Everything a glyph source needs to rasterize a glyph for a cache entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font: FontId,
    pub glyph: u32,
    pub size: FixedSize,
    /// Horizontal subpixel offset in quarters of a pixel, in 0..4.
    pub subpixel_x: u8,
    pub mode: GlyphMode,
    pub coords: Arc<[i16]>,
    pub skew: F32Key,
    pub embolden: bool,
}

/// Pixel packing of a glyph bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphFormat {
    A8,
    /// Three coverage bytes per pixel, in RGB order.
    Lcd,
    /// Four premultiplied sRGB color bytes per pixel, in BGRA order.
    Bgra,
}

/// A tightly packed, top-down glyph bitmap and its bearings from the glyph origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphBitmap {
    /// Distance from the glyph origin to the bitmap's left edge.
    pub left: i32,
    /// Distance upwards from the baseline to the bitmap's top edge.
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub format: GlyphFormat,
    pub data: Vec<u8>,
}

/// Supplies glyph bitmaps to renderers, which own their glyph caches.
pub trait GlyphSource {
    fn rasterize(&mut self, key: &GlyphKey) -> Option<GlyphBitmap>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::Color;
    use std::collections::HashSet;

    #[test]
    fn glyph_cache_key_tracks_rasterization_parameters() {
        let run = GlyphRun::new(FontId(1), 12.0, Color::BLACK, []);
        let size = FixedSize::from_px(12.125);
        assert_eq!(size.0, 776);
        assert_eq!(size.to_px(), 12.125);
        let key = run.glyph_key(3, size, 1, GlyphMode::Gray);
        let variants = [
            key.clone(),
            GlyphKey {
                coords: Arc::from([8192]),
                ..key.clone()
            },
            GlyphKey {
                skew: 0.2.into(),
                ..key.clone()
            },
            GlyphKey {
                embolden: true,
                ..key.clone()
            },
            GlyphKey {
                mode: GlyphMode::Lcd,
                ..key.clone()
            },
            GlyphKey {
                subpixel_x: 2,
                ..key
            },
        ];
        assert_eq!(variants.into_iter().collect::<HashSet<_>>().len(), 6);
    }
}
