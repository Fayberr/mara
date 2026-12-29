//! Outline glyphs through FreeType: light hinting (vertical only, so quarter pixel positions
//! stay valid) and LCD rendering with the default FIR filter.

use freetype::freetype_sys as ft;
use mara_scene::{FontId, GlyphBitmap, GlyphFormat, GlyphKey, GlyphMode};
use parley::FontData;
use parley::fontique::Blob;
use std::collections::HashMap;
use std::ptr;
use std::sync::Arc;

unsafe extern "C" {
    // Part of FreeType's `ftmm.h`, which freetype-sys does not declare.
    fn FT_Set_Var_Blend_Coordinates(
        face: ft::FT_Face,
        num_coords: ft::FT_UInt,
        coords: *mut ft::FT_Fixed,
    ) -> ft::FT_Error;
}

struct Face {
    ptr: ft::FT_Face,
    /// FreeType reads from this memory for as long as the face lives.
    _data: Blob<u8>,
    coords: Arc<[i16]>,
}

pub(crate) struct Rasterizer {
    /// Null until first use, and for good if FreeType cannot start.
    library: ft::FT_Library,
    faces: HashMap<FontId, Option<Face>>,
}

impl Default for Rasterizer {
    fn default() -> Self {
        Self {
            library: ptr::null_mut(),
            faces: HashMap::new(),
        }
    }
}

impl Drop for Rasterizer {
    fn drop(&mut self) {
        for face in self.faces.drain().filter_map(|(_, face)| face) {
            // SAFETY: the pointer came from FT_New_Memory_Face and is dropped only here, while
            // its data and library are still alive.
            unsafe { ft::FT_Done_Face(face.ptr) };
        }
        if !self.library.is_null() {
            // SAFETY: all faces of this library were destroyed above.
            unsafe { ft::FT_Done_FreeType(self.library) };
        }
    }
}

impl Rasterizer {
    fn face(&mut self, id: FontId, font: &FontData) -> Option<&mut Face> {
        if self.library.is_null() {
            let mut library = ptr::null_mut();
            // SAFETY: FT_Init_FreeType writes a library handle through a valid pointer.
            if unsafe { ft::FT_Init_FreeType(&mut library) } != 0 {
                return None;
            }
            // A build of FreeType without filtering renders LCD unfiltered, which still works,
            // so the result is not an error.
            // SAFETY: the library was just created.
            unsafe { ft::FT_Library_SetLcdFilter(library, ft::FT_LCD_FILTER_DEFAULT) };
            self.library = library;
        }
        let library = self.library;
        self.faces
            .entry(id)
            .or_insert_with(|| {
                let data = font.data.clone();
                let bytes: &[u8] = data.as_ref();
                let length = ft::FT_Long::try_from(bytes.len()).ok()?;
                let mut face = ptr::null_mut();
                // SAFETY: `bytes` is owned by `data`, which the Face keeps alive and which is
                // never mutated; `length` is its length.
                let error = unsafe {
                    ft::FT_New_Memory_Face(
                        library,
                        bytes.as_ptr(),
                        length,
                        ft::FT_Long::from(font.index as i32),
                        &mut face,
                    )
                };
                (error == 0).then(|| Face {
                    ptr: face,
                    _data: data,
                    coords: Arc::default(),
                })
            })
            .as_mut()
    }

    pub fn rasterize(&mut self, font: &FontData, key: &GlyphKey) -> Option<GlyphBitmap> {
        let face = self.face(key.font, font)?;
        face.set_coords(&key.coords);
        let size = ft::FT_F26Dot6::from(i32::try_from(key.size.0).ok()?);
        let lcd = key.mode == GlyphMode::Lcd;
        // SAFETY: the face is live and used by this thread only. The glyph slot and its outline
        // belong to the face and are valid until the next load, which happens after the copy.
        unsafe {
            if ft::FT_Set_Char_Size(face.ptr, 0, size, 72, 72) != 0 {
                return None;
            }
            let flags = ft::FT_LOAD_TARGET_LIGHT | ft::FT_LOAD_NO_BITMAP;
            if ft::FT_Load_Glyph(face.ptr, key.glyph, flags) != 0 {
                return None;
            }
            let slot = (*face.ptr).glyph;
            if (*slot).format != ft::FT_GLYPH_FORMAT_OUTLINE {
                return None;
            }
            let outline = &raw mut (*slot).outline;
            // Transformed after hinting, which FreeType would otherwise turn off.
            if key.embolden {
                // Horizontal only, so hinted heights stay on whole pixels.
                ft::FT_Outline_EmboldenXY(outline, size / 32, 0);
            }
            let skew = key.skew.get();
            if skew != 0.0 && skew.is_finite() {
                let matrix = ft::FT_Matrix {
                    xx: 0x10000,
                    xy: (skew.clamp(-4.0, 4.0) * 65536.0) as ft::FT_Fixed,
                    yx: 0,
                    yy: 0x10000,
                };
                ft::FT_Outline_Transform(outline, &matrix);
            }
            let subpixel = ft::FT_Pos::from(key.subpixel_x % 4) * 16;
            ft::FT_Outline_Translate(outline, subpixel, 0);
            // Asked before FreeType allocates the bitmap. The box is in 26.6.
            let mut cbox = ft::FT_BBox {
                xMin: 0,
                yMin: 0,
                xMax: 0,
                yMax: 0,
            };
            ft::FT_Outline_Get_CBox(outline, &mut cbox);
            #[allow(
                clippy::useless_conversion,
                reason = "FT_Pos is 32 bits on other targets"
            )]
            let pixels = |from: ft::FT_Pos, to: ft::FT_Pos| {
                (i64::from(to).saturating_add(63) >> 6) - (i64::from(from) >> 6)
            };
            if !super::fits(pixels(cbox.xMin, cbox.xMax), pixels(cbox.yMin, cbox.yMax)) {
                return None;
            }
            let mode = if lcd {
                ft::FT_RENDER_MODE_LCD
            } else {
                ft::FT_RENDER_MODE_LIGHT
            };
            if ft::FT_Render_Glyph(slot, mode) != 0 {
                return None;
            }
            copy_bitmap(slot, lcd)
        }
    }
}

impl Face {
    fn set_coords(&mut self, coords: &Arc<[i16]>) {
        if self.coords == *coords {
            return;
        }
        // Axes beyond the given ones are at their default, which is zero.
        let count = coords.len().max(self.coords.len());
        let mut fixed: Vec<ft::FT_Fixed> = (0..count)
            .map(|i| ft::FT_Fixed::from(coords.get(i).copied().unwrap_or(0)) * 4)
            .collect();
        let Ok(count) = ft::FT_UInt::try_from(count) else {
            return;
        };
        // SAFETY: `fixed` holds `count` values; fonts without variations return an error.
        unsafe { FT_Set_Var_Blend_Coordinates(self.ptr, count, fixed.as_mut_ptr()) };
        self.coords = coords.clone();
    }
}

/// Copies the rendered slot into a tightly packed, top down bitmap.
///
/// # Safety
/// `slot` must hold a successfully rendered gray or LCD bitmap.
unsafe fn copy_bitmap(slot: ft::FT_GlyphSlot, lcd: bool) -> Option<GlyphBitmap> {
    // SAFETY: guaranteed by the caller.
    let (bitmap, left, top) = unsafe { (&(*slot).bitmap, (*slot).bitmap_left, (*slot).bitmap_top) };
    let expected = if lcd {
        ft::FT_PIXEL_MODE_LCD
    } else {
        ft::FT_PIXEL_MODE_GRAY
    };
    let empty = bitmap.width <= 0 || bitmap.rows <= 0;
    if !empty && bitmap.pixel_mode as ft::FT_Pixel_Mode != expected {
        return None;
    }
    let row = usize::try_from(bitmap.width).ok()?;
    let rows = if empty {
        0
    } else {
        usize::try_from(bitmap.rows).ok()?
    };
    // SAFETY: a rendered bitmap is `rows` rows of `row` bytes at its pitch.
    let data = unsafe { copy_rows(bitmap.buffer, bitmap.pitch as isize, row, rows) };
    let pixels = if lcd { row / 3 } else { row };
    Some(GlyphBitmap {
        left,
        top,
        width: if empty { 0 } else { pixels as u32 },
        height: rows as u32,
        format: if lcd {
            GlyphFormat::Lcd
        } else {
            GlyphFormat::A8
        },
        data,
    })
}

/// The rows of a FreeType bitmap from the top one down, without their padding.
///
/// # Safety
/// `buffer` must be the start of `rows * pitch.abs()` readable bytes and `row`
/// must not exceed `pitch.abs()`, unless `rows` is zero.
unsafe fn copy_rows(buffer: *const u8, pitch: isize, row: usize, rows: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(row * rows);
    let stride = pitch.unsigned_abs();
    for y in 0..rows {
        // A positive pitch stores the top row first. With a negative one the
        // memory still starts at `buffer`, with the bottom row.
        let at = if pitch < 0 { rows - 1 - y } else { y };
        // SAFETY: `at < rows`, so the row lies inside the buffer the caller
        // vouches for.
        data.extend_from_slice(unsafe { std::slice::from_raw_parts(buffer.add(at * stride), row) });
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_come_out_top_down_whichever_way_the_bitmap_flows() {
        // Three rows of two bytes, padded to four, with guard bytes around.
        let memory = [
            9, 9, 9, 9, /* rows */ 1, 2, 0, 0, 3, 4, 0, 0, 5, 6, 0, 0, /* guard */ 9, 9,
            9, 9,
        ];
        let buffer = memory[4..16].as_ptr();
        // SAFETY: twelve bytes, three rows of pitch four.
        let down = unsafe { copy_rows(buffer, 4, 2, 3) };
        assert_eq!(down, [1, 2, 3, 4, 5, 6]);
        // SAFETY: as above; only the order of the rows differs.
        let up = unsafe { copy_rows(buffer, -4, 2, 3) };
        assert_eq!(up, [5, 6, 3, 4, 1, 2]);
        // SAFETY: no rows are read.
        assert!(unsafe { copy_rows(ptr::null(), 0, 0, 0) }.is_empty());
    }
}
