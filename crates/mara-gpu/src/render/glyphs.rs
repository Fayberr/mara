//! The atlases: glyph coverage and path masks in an R8 texture, subpixel and
//! color glyphs in a BGRA one.

use std::collections::HashMap;

use mara_scene::{GlyphBitmap, GlyphFormat, GlyphKey, GlyphSource};
use mara_types::IntRect;

use super::atlas::{Atlas, Full};
use super::path::MaskKey;
use crate::device::{Device, Format, GpuError};

/// Where a cached glyph or path mask lives.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slot {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) format: GlyphFormat,
}

/// The glyph source a cache entry came from: its address, so that two sources
/// never share bitmaps.
pub(crate) type SourceId = usize;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Glyph(SourceId, GlyphKey),
    Mask(MaskKey),
}

/// Per-64x64-tile summary of a rasterized path mask (`0` empty, `1` full, `2` rim).
#[derive(Clone, Debug)]
pub(crate) struct MaskTiles {
    pub(crate) rect: IntRect,
    pub(crate) tile: i32,
    pub(crate) cols: usize,
    pub(crate) rows: usize,
    pub(crate) kinds: Vec<u8>,
}

impl MaskTiles {
    fn from_alpha(rect: IntRect, alpha: &[u8], tile: i32) -> Self {
        let cols = ((rect.width + tile - 1) / tile).max(0) as usize;
        let rows = ((rect.height + tile - 1) / tile).max(0) as usize;
        let w = rect.width as usize;
        let mut kinds = Vec::with_capacity(cols * rows);
        for tr in 0..rows {
            let y0 = (tr as i32 * tile) as usize;
            let y1 = ((tr as i32 + 1) * tile).min(rect.height) as usize;
            for tc in 0..cols {
                let x0 = (tc as i32 * tile) as usize;
                let x1 = ((tc as i32 + 1) * tile).min(rect.width) as usize;
                let mut seen_full = false;
                let mut rim = false;
                'cell: for y in y0..y1 {
                    for &a in &alpha[y * w + x0..y * w + x1] {
                        if a == 255 {
                            seen_full = true;
                        } else if a != 0 {
                            rim = true;
                            break 'cell;
                        }
                    }
                }
                kinds.push(if rim {
                    2
                } else if seen_full {
                    1
                } else {
                    0
                });
            }
        }
        Self {
            rect,
            tile,
            cols,
            rows,
            kinds,
        }
    }

    pub(crate) fn has_rim(&self) -> bool {
        self.kinds.contains(&2)
    }

    pub(crate) fn kind_of(&self, cell: IntRect) -> u8 {
        if cell.right() <= self.rect.x
            || cell.x >= self.rect.right()
            || cell.bottom() <= self.rect.y
            || cell.y >= self.rect.bottom()
        {
            return 0;
        }
        let rx = cell.x - self.rect.x;
        let ry = cell.y - self.rect.y;
        if rx < 0 || ry < 0 {
            return 2;
        }
        let c0 = (rx / self.tile) as usize;
        let r0 = (ry / self.tile) as usize;
        if c0 >= self.cols || r0 >= self.rows {
            return 0;
        }
        self.kinds[r0 * self.cols + c0]
    }
}

#[derive(Debug)]
pub(crate) struct Atlases {
    pub(crate) mask: Atlas<Key, Option<Slot>>,
    pub(crate) color: Atlas<Key, Option<Slot>>,
    pub(crate) mask_tiles: HashMap<MaskKey, MaskTiles>,
}

/// An atlas that has no room for a new entry.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crowded {
    pub(crate) full: Full,
    pub(crate) mask: bool,
}

fn crowded(mask: bool) -> impl Fn(Full) -> Crowded {
    move |full| Crowded { full, mask }
}

fn channels(format: GlyphFormat) -> usize {
    match format {
        GlyphFormat::A8 => 1,
        GlyphFormat::Lcd => 3,
        GlyphFormat::Bgra => 4,
    }
}

fn valid(b: &GlyphBitmap) -> bool {
    (u64::from(b.width) * u64::from(b.height)).checked_mul(channels(b.format) as u64)
        == Some(b.data.len() as u64)
}

impl Atlases {
    pub(crate) fn new<D: Device>(device: &mut D) -> Result<Self, GpuError> {
        Ok(Self {
            // Coverage takes a byte per texel, color and subpixel glyphs four.
            mask: Atlas::new(device, Format::R8, 1024, 512, 4096)?,
            color: Atlas::new(device, Format::Bgra8, 1024, 256, 2048)?,
            mask_tiles: HashMap::new(),
        })
    }

    pub(crate) fn submitted(&mut self) {
        self.mask.submitted();
        self.color.submitted();
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.mask.bytes() + self.color.bytes()
    }

    pub(crate) fn clear(&mut self) {
        self.mask.clear();
        self.color.clear();
        self.mask_tiles.clear();
    }

    /// Drops every entry and the memory either atlas grew into.
    pub(crate) fn shrink<D: Device>(&mut self, device: &mut D) -> Result<(), GpuError> {
        self.mask_tiles.clear();
        self.mask.shrink(device)?;
        self.color.shrink(device)
    }

    /// The atlas placement of `key`, rasterizing and uploading on a miss.
    /// `Ok(None)` for glyphs with no pixels.
    pub(crate) fn glyph<D: Device>(
        &mut self,
        device: &mut D,
        source: &mut dyn GlyphSource,
        source_id: SourceId,
        key: &GlyphKey,
    ) -> Result<Option<Slot>, Crowded> {
        let id = Key::Glyph(source_id, key.clone());
        if let Some(entry) = self.mask.get(&id).or_else(|| self.color.get(&id)) {
            return Ok(entry);
        }
        let bitmap = source.rasterize(key).filter(valid);
        let Some(bitmap) = bitmap.filter(|b| b.width > 0 && b.height > 0) else {
            // Remember misses in the mask atlas, using no room.
            let (shelf, _, _) = self.mask.reserve(0, 0).map_err(crowded(true))?;
            self.mask.insert(shelf, id, None);
            return Ok(None);
        };
        let mask = bitmap.format == GlyphFormat::A8;
        let atlas = if mask {
            &mut self.mask
        } else {
            &mut self.color
        };
        let (shelf, x, y) = atlas
            .reserve(bitmap.width, bitmap.height)
            .map_err(crowded(mask))?;
        let slot = Slot {
            x,
            y,
            width: bitmap.width,
            height: bitmap.height,
            left: bitmap.left,
            top: bitmap.top,
            format: bitmap.format,
        };
        let rect = [x, y, bitmap.width, bitmap.height];
        let width = bitmap.width as usize;
        match bitmap.format {
            GlyphFormat::A8 => device.upload(atlas.texture, rect, &bitmap.data, width),
            // RGB coverage into BGRA texels, so shaders load it as `.rgb`.
            GlyphFormat::Lcd => {
                let data: Vec<u8> = bitmap
                    .data
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|&[r, g, b]| [b, g, r, 0])
                    .collect();
                device.upload(atlas.texture, rect, &data, width * 4);
            }
            GlyphFormat::Bgra => device.upload(atlas.texture, rect, &bitmap.data, width * 4),
        }
        atlas.insert(shelf, id, Some(slot));
        Ok(Some(slot))
    }
}

impl Atlases {
    /// The cached placement of a path mask, rasterizing on a miss. `Ok(None)`
    /// when the path covers nothing.
    pub(crate) fn coverage<D: Device>(
        &mut self,
        device: &mut D,
        key: &MaskKey,
    ) -> Result<Option<Slot>, Crowded> {
        let id = Key::Mask(key.clone());
        if let Some(entry) = self.mask.get(&id) {
            return Ok(entry);
        }
        let (width, height) = (key.rect.width as u32, key.rect.height as u32);
        let Some(alpha) = super::path::rasterize(key) else {
            let (shelf, _, _) = self.mask.reserve(0, 0).map_err(crowded(true))?;
            self.mask.insert(shelf, id, None);
            return Ok(None);
        };
        let (shelf, x, y) = self.mask.reserve(width, height).map_err(crowded(true))?;
        device.upload(
            self.mask.texture,
            [x, y, width, height],
            &alpha,
            width as usize,
        );
        if self.mask_tiles.len() >= 256 {
            self.mask_tiles.clear();
        }
        self.mask_tiles
            .insert(key.clone(), MaskTiles::from_alpha(key.rect, &alpha, 64));
        let slot = Slot {
            x,
            y,
            width,
            height,
            left: 0,
            top: 0,
            format: GlyphFormat::A8,
        };
        self.mask.insert(shelf, id, Some(slot));
        Ok(Some(slot))
    }

    /// Keeps a mask referenced by live clip records from being evicted.
    pub(crate) fn pin(&mut self, key: &MaskKey) {
        let _ = self.mask.get(&Key::Mask(key.clone()));
    }
}
