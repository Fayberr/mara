//! Outline glyphs through DirectWrite: natural symmetric rendering, which positions freely
//! along x, with ClearType coverage for LCD keys and grayscale coverage otherwise.

mod memory;

use super::variations::design_values;
use mara_scene::{FontId, GlyphBitmap, GlyphFormat, GlyphKey, GlyphMode};
use parley::FontData;
use skrifa::FontRef;
use std::collections::{HashMap, VecDeque};
use std::mem::ManuallyDrop;
use std::sync::Arc;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FONT_AXIS_TAG, DWRITE_FONT_AXIS_VALUE,
    DWRITE_FONT_FACE_TYPE, DWRITE_FONT_FILE_TYPE, DWRITE_FONT_SIMULATIONS,
    DWRITE_FONT_SIMULATIONS_BOLD, DWRITE_FONT_SIMULATIONS_NONE, DWRITE_GLYPH_OFFSET,
    DWRITE_GLYPH_RUN, DWRITE_GRID_FIT_MODE_DEFAULT, DWRITE_MATRIX, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC, DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE, DWRITE_TEXTURE_ALIASED_1x1, DWRITE_TEXTURE_CLEARTYPE_3x1,
    DWriteCreateFactory, IDWriteFactory5, IDWriteFactory6, IDWriteFontFace, IDWriteFontFile,
    IDWriteInMemoryFontFileLoader,
};
use windows::core::{BOOL, Interface};

/// A face differs by variation position and synthetic weight, not by size.
type FaceKey = (FontId, Arc<[i16]>, bool);

/// Axis animations can pass through thousands of distinct coordinates on one font.
const MAX_FACES: usize = 128;

struct Factory {
    factory: IDWriteFactory5,
    loader: IDWriteInMemoryFontFileLoader,
}

impl Factory {
    fn new() -> Option<Self> {
        // SAFETY: plain COM construction; the loader is registered with the factory that made
        // it and unregistered in Drop.
        unsafe {
            let factory: IDWriteFactory5 =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED).ok()?;
            let loader = factory.CreateInMemoryFontFileLoader().ok()?;
            factory.RegisterFontFileLoader(&loader).ok()?;
            Some(Self { factory, loader })
        }
    }
}

impl Drop for Factory {
    fn drop(&mut self) {
        // SAFETY: registered in `new`. A failure leaves nothing to do.
        let _ = unsafe { self.factory.UnregisterFontFileLoader(&self.loader) };
    }
}

#[derive(Default)]
pub(crate) struct Rasterizer {
    // Declared before the factory so faces and files are released first.
    faces: HashMap<FaceKey, Option<IDWriteFontFace>>,
    face_order: VecDeque<FaceKey>,
    files: HashMap<FontId, Option<IDWriteFontFile>>,
    factory: Option<Factory>,
}

impl Rasterizer {
    fn face(&mut self, font: &FontData, key: &GlyphKey) -> Option<IDWriteFontFace> {
        let face_key = (key.font, key.coords.clone(), key.embolden);
        if let Some(face) = self.faces.get(&face_key) {
            return face.clone();
        }
        if self.factory.is_none() {
            self.factory = Factory::new();
        }
        let factory = self.factory.as_ref()?;
        let file = self
            .files
            .entry(key.font)
            .or_insert_with(|| memory::font_file(&factory.factory, &factory.loader, &font.data))
            .clone()?;
        let face = create_face(&factory.factory, &file, font, key);
        if self.faces.len() >= MAX_FACES
            && let Some(old) = self.face_order.pop_front()
        {
            self.faces.remove(&old);
        }
        self.face_order.push_back(face_key.clone());
        self.faces.insert(face_key, face.clone());
        face
    }

    pub fn rasterize(&mut self, font: &FontData, key: &GlyphKey) -> Option<GlyphBitmap> {
        let index = u16::try_from(key.glyph).ok()?;
        let face = self.face(font, key)?;
        let factory = &self.factory.as_ref()?.factory;
        let lcd = key.mode == GlyphMode::Lcd;

        let advance = 0.0f32;
        let offset = DWRITE_GLYPH_OFFSET::default();
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(face)),
            fontEmSize: key.size.to_px(),
            glyphCount: 1,
            glyphIndices: &index,
            glyphAdvances: &advance,
            glyphOffsets: &offset,
            isSideways: BOOL(0),
            bidiLevel: 0,
        };
        let skew = key.skew.get();
        // y points down, so leaning right moves the negative y above the baseline to +x.
        let transform = DWRITE_MATRIX {
            m11: 1.0,
            m12: 0.0,
            m21: if skew.is_finite() { -skew } else { 0.0 },
            m22: 1.0,
            dx: 0.0,
            dy: 0.0,
        };
        let (antialias, texture, channels) = if lcd {
            (
                DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                DWRITE_TEXTURE_CLEARTYPE_3x1,
                3,
            )
        } else {
            (
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                DWRITE_TEXTURE_ALIASED_1x1,
                1,
            )
        };
        let subpixel = f32::from(key.subpixel_x % 4) * 0.25;
        // SAFETY: the run's pointers refer to locals that live across the call, which copies
        // what it needs.
        let analysis = unsafe {
            factory.CreateGlyphRunAnalysis(
                &run,
                Some(&transform),
                DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_DEFAULT,
                antialias,
                subpixel,
                0.0,
            )
        };
        // SAFETY: the run owns one reference to the face, released exactly here.
        unsafe { ManuallyDrop::drop(&mut run.fontFace) };
        let analysis = analysis.ok()?;

        // SAFETY: the analysis is live.
        let bounds = unsafe { analysis.GetAlphaTextureBounds(texture) }.ok()?;
        let width = u32::try_from(bounds.right.checked_sub(bounds.left)?).unwrap_or(0);
        let height = u32::try_from(bounds.bottom.checked_sub(bounds.top)?).unwrap_or(0);
        if !super::fits(width.into(), height.into()) {
            return None;
        }
        let length = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(channels)?;
        let mut data = vec![0u8; length];
        if length > 0 {
            // SAFETY: `data` is exactly as large as the bounds need for this texture type.
            unsafe { analysis.CreateAlphaTexture(texture, &bounds, &mut data) }.ok()?;
        }
        Some(GlyphBitmap {
            left: bounds.left,
            top: -bounds.top,
            width,
            height,
            format: if lcd {
                GlyphFormat::Lcd
            } else {
                GlyphFormat::A8
            },
            data,
        })
    }
}

fn create_face(
    factory: &IDWriteFactory5,
    file: &IDWriteFontFile,
    font: &FontData,
    key: &GlyphKey,
) -> Option<IDWriteFontFace> {
    let simulations: DWRITE_FONT_SIMULATIONS = if key.embolden {
        DWRITE_FONT_SIMULATIONS_BOLD
    } else {
        DWRITE_FONT_SIMULATIONS_NONE
    };
    // Variations need Windows 10 1809; older systems show the default instance.
    if !key.coords.is_empty()
        && let Ok(factory6) = factory.cast::<IDWriteFactory6>()
        && let Ok(parsed) = FontRef::from_index(font.data.as_ref(), font.index)
    {
        let values: Vec<DWRITE_FONT_AXIS_VALUE> = design_values(&parsed, &key.coords)
            .into_iter()
            .map(|(tag, value)| DWRITE_FONT_AXIS_VALUE {
                // DirectWrite tags read the four characters from the low byte up.
                axisTag: DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(tag.to_be_bytes())),
                value,
            })
            .collect();
        // SAFETY: the file belongs to this factory and `values` outlives the call.
        let face = unsafe {
            factory6
                .CreateFontResource(file, font.index)
                .and_then(|resource| resource.CreateFontFace(simulations, &values))
        };
        if let Ok(face) = face.and_then(|face| face.cast::<IDWriteFontFace>()) {
            return Some(face);
        }
    }
    let mut supported = BOOL(0);
    let mut file_type = DWRITE_FONT_FILE_TYPE::default();
    let mut face_type = DWRITE_FONT_FACE_TYPE::default();
    let mut faces = 0;
    // SAFETY: all out pointers refer to live locals.
    unsafe {
        file.Analyze(
            &mut supported,
            &mut file_type,
            Some(&mut face_type),
            &mut faces,
        )
        .ok()?;
        if !supported.as_bool() || font.index >= faces {
            return None;
        }
        factory
            .CreateFontFace(face_type, &[Some(file.clone())], font.index, simulations)
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_scene::FixedSize;
    use skrifa::MetadataProvider;

    #[test]
    fn variable_font_faces_are_bounded_as_axes_animate() {
        let bytes = include_bytes!("../../../../assets/test-fonts/InterVariable.ttf");
        let font = FontData::new(bytes.to_vec().into(), 0);
        let mut raster = Rasterizer::default();
        let mut key = GlyphKey {
            font: FontId(0),
            glyph: 1,
            size: FixedSize(1024),
            subpixel_x: 0,
            mode: GlyphMode::Gray,
            coords: Arc::from([]),
            skew: 0.0.into(),
            embolden: false,
        };
        let parsed = FontRef::new(bytes).expect("test font");
        for weight in 100..400 {
            key.coords = parsed
                .axes()
                .location([("wght", weight as f32)])
                .coords()
                .iter()
                .map(|c| c.to_bits())
                .collect();
            assert!(raster.face(&font, &key).is_some());
        }
        assert!(raster.faces.len() <= MAX_FACES);
    }
}
