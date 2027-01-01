//! Glyph bitmaps. Outlines go to the system's rasterizer; color glyphs are drawn here, the
//! same way on every platform, from the font tables.

mod bitmap;
mod colr;
#[cfg(windows)]
mod directwrite;
#[cfg(target_os = "linux")]
mod freetype;
#[cfg(any(windows, test))]
mod variations;

#[cfg(windows)]
use directwrite::Rasterizer as Outlines;
#[cfg(target_os = "linux")]
use freetype::Rasterizer as Outlines;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("mara-text has glyph rasterizers for Linux and Windows only");

use mara_scene::{GlyphBitmap, GlyphKey};
use parley::FontData;
use skrifa::{FontRef, GlyphId};

/// The largest glyph rasterized, in pixels per em. Larger text should be drawn as paths.
const MAX_PX: f32 = 2048.0;

/// Whether an outline of this size in pixels may become a bitmap. A font states
/// its own unit size, so the text size alone bounds nothing: without this a
/// broken or hostile font asks for gigabytes per glyph.
fn fits(width: i64, height: i64) -> bool {
    const MAX_SIDE: i64 = 8192;
    const MAX_PIXELS: i64 = 4096 * 4096;
    width <= MAX_SIDE && height <= MAX_SIDE && width.max(0) * height.max(0) <= MAX_PIXELS
}

#[derive(Default)]
pub(crate) struct Rasterizer {
    outlines: Outlines,
}

impl Rasterizer {
    pub fn rasterize(&mut self, font: &FontData, key: &GlyphKey) -> Option<GlyphBitmap> {
        self.rasterize_with(font, key, false, None)
    }

    pub fn rasterize_with(
        &mut self,
        font: &FontData,
        key: &GlyphKey,
        monochrome: bool,
        palette: Option<&crate::FontPalette>,
    ) -> Option<GlyphBitmap> {
        let px = key.size.to_px();
        if !(px > 0.0 && px <= MAX_PX) {
            return None;
        }
        let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
        let glyph = GlyphId::new(key.glyph);
        let color = || {
            colr::rasterize(&face, glyph, key, palette)
                .or_else(|| bitmap::rasterize(&face, glyph, key))
        };
        if monochrome {
            if let Some(outline) = self.outlines.rasterize(font, key).filter(|image| {
                image.format != mara_scene::GlyphFormat::Bgra && !image.data.is_empty()
            }) {
                return Some(outline);
            }
            let mut glyph = color()?;
            glyph.data = glyph.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
            glyph.format = mara_scene::GlyphFormat::A8;
            return Some(glyph);
        }
        color().or_else(|| self.outlines.rasterize(font, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::{FixedSize, FontId, GlyphMode};
    use skrifa::MetadataProvider;
    use std::sync::Arc;

    /// The test font claiming the smallest unit the format allows, which makes
    /// every outline 128 times as large at the same text size.
    fn giant_font() -> Vec<u8> {
        let mut bytes = include_bytes!("../../../../assets/test-fonts/InterVariable.ttf").to_vec();
        let tables = u16::from_be_bytes([bytes[4], bytes[5]]);
        let head = (0..usize::from(tables))
            .map(|i| 12 + i * 16)
            .find(|&at| &bytes[at..at + 4] == b"head")
            .expect("a head table");
        let offset = u32::from_be_bytes(bytes[head + 8..head + 12].try_into().expect("four"));
        let units = offset as usize + 18;
        bytes[units..units + 2].copy_from_slice(&16u16.to_be_bytes());
        bytes
    }

    #[test]
    fn a_font_with_giant_outlines_gets_no_giant_bitmap() {
        let bytes = giant_font();
        let glyph = FontRef::new(&bytes)
            .expect("still a font")
            .charmap()
            .map('H');
        let font = FontData::new(bytes.into(), 0);
        let mut raster = Rasterizer::default();
        let mut key = GlyphKey {
            font: FontId(0),
            glyph: glyph.expect("an H").to_u32(),
            size: FixedSize(64 * 64),
            subpixel_x: 0,
            mode: GlyphMode::Gray,
            coords: Arc::from([]),
            skew: 0.0.into(),
            embolden: false,
        };
        let size = |b: Option<GlyphBitmap>| b.map(|b| (b.width, b.height));
        for mode in [GlyphMode::Gray, GlyphMode::Lcd] {
            key.mode = mode;
            // DirectWrite answers some of these with an empty bitmap of its own.
            let made = size(raster.rasterize(&font, &key));
            assert!(
                made.is_none_or(|(width, height)| fits(width.into(), height.into())),
                "{mode:?} at 64 px: {made:?}"
            );
        }
        // Small enough to be a bitmap after all, so the font does work.
        key.size = FixedSize(2 * 64);
        key.mode = GlyphMode::Gray;
        let small = raster.rasterize(&font, &key).expect("a bitmap");
        assert!(small.height > 100, "{}", small.height);
    }
}
