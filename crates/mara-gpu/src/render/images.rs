//! Image textures: a crop plus its box filtered mip chain, as mara-cpu builds
//! them, kept in an LRU cache with a byte budget.

use std::collections::HashMap;

use mara_scene::{Image, ImageId};
use mara_types::IntRect;

use crate::device::{Device, Format, GpuError, TexDesc, TexId};

/// Textures not used by the current submission are dropped beyond this.
const BUDGET: u64 = 48 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PartKey(ImageId, u64, (u32, u32), IntRect);

/// Where one image sits in its texture.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed {
    pub(crate) offset: (u32, u32),
    /// Level 0 size: the crop.
    pub(crate) size: (u32, u32),
    /// Mip levels below level 0.
    pub(crate) levels: u32,
}

#[derive(Debug)]
struct Entry {
    texture: TexId,
    parts: Vec<Placed>,
    mipped: bool,
    bytes: u64,
    last_used: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Images {
    entries: HashMap<Vec<PartKey>, Entry>,
    bytes: u64,
    epoch: u64,
    /// Replaced textures that queued draws may still read.
    retired: Vec<TexId>,
}

/// One box filtered level of `(a + b + c + d + 2) / 4` per channel.
fn halve(pixels: &[u32], w: usize, h: usize) -> (Vec<u32>, usize, usize) {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let mut next = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let a = pixels[y0 * w + x0].to_le_bytes();
            let b = pixels[y0 * w + x1].to_le_bytes();
            let c = pixels[y1 * w + x0].to_le_bytes();
            let d = pixels[y1 * w + x1].to_le_bytes();
            next.push(u32::from_le_bytes(std::array::from_fn(|i| {
                ((u16::from(a[i]) + u16::from(b[i]) + u16::from(c[i]) + u16::from(d[i]) + 2) / 4)
                    as u8
            })));
        }
    }
    (next, nw, nh)
}

/// The crop's levels, level 0 first.
fn chain(image: &Image, crop: IntRect, mipped: bool) -> Vec<(Vec<u32>, usize, usize)> {
    let stride = image.size.0 as usize;
    let (w, h) = (crop.width as usize, crop.height as usize);
    let mut level0 = Vec::with_capacity(w * h);
    for y in 0..h {
        let start = (crop.y as usize + y) * stride + crop.x as usize;
        level0.extend_from_slice(&image.pixels[start..start + w]);
    }
    let mut levels = vec![(level0, w, h)];
    if mipped {
        while let Some((pixels, w, h)) = levels.last()
            && (*w, *h) != (1, 1)
        {
            let next = halve(pixels, *w, *h);
            levels.push(next);
        }
    }
    levels
}

fn upload_level<D: Device>(
    device: &mut D,
    texture: TexId,
    at: (u32, u32),
    (pixels, w, h): &(Vec<u32>, usize, usize),
) {
    let mut bytes = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        bytes.extend_from_slice(&p.to_le_bytes());
    }
    device.upload(texture, [at.0, at.1, *w as u32, *h as u32], &bytes, w * 4);
}

impl Images {
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(crate) fn submitted<D: Device>(&mut self, device: &mut D) {
        self.epoch += 1;
        for texture in self.retired.drain(..) {
            device.destroy_texture(texture);
        }
    }

    /// The texture holding these crops side by side, building it if needed.
    /// Every crop must lie inside its image, and images must have a valid
    /// pixel count.
    pub(crate) fn get<D: Device>(
        &mut self,
        device: &mut D,
        parts: &[(&Image, IntRect)],
        mipped: bool,
    ) -> Result<(TexId, Vec<Placed>), GpuError> {
        let key: Vec<PartKey> = parts
            .iter()
            .map(|(image, crop)| PartKey(image.id, image.revision, image.size, *crop))
            .collect();
        if let Some(entry) = self.entries.get_mut(&key)
            && (entry.mipped || !mipped)
        {
            entry.last_used = self.epoch;
            return Ok((entry.texture, entry.parts.clone()));
        }
        let chains: Vec<_> = parts
            .iter()
            .map(|(image, crop)| chain(image, *crop, mipped))
            .collect();
        let mut placed = Vec::with_capacity(chains.len());
        let (mut width, mut height) = (0_usize, 0_usize);
        for levels in &chains {
            let (w, h) = (levels[0].1, levels[0].2);
            let column = levels.get(1).map_or(0, |l| l.1);
            let stacked: usize = levels[1..].iter().map(|l| l.2).sum();
            placed.push(Placed {
                offset: (width as u32, 0),
                size: (w as u32, h as u32),
                levels: levels.len() as u32 - 1,
            });
            width += w + column;
            height = height.max(h).max(stacked);
        }
        let max = device.max_texture_size() as usize;
        if width > max || height > max {
            return Err(GpuError::new(format!(
                "image needs a {width}x{height} texture, more than the device allows"
            )));
        }
        let desc = TexDesc {
            width: width as u32,
            height: height as u32,
            format: Format::Bgra8,
            target: false,
        };
        let texture = device.create_texture(desc)?;
        for (levels, place) in chains.iter().zip(&placed) {
            let x = place.offset.0;
            upload_level(device, texture, (x, 0), &levels[0]);
            let column = x + place.size.0;
            let mut y = 0;
            for level in &levels[1..] {
                upload_level(device, texture, (column, y), level);
                y += level.2 as u32;
            }
        }
        let bytes = desc.bytes();
        if let Some(old) = self.entries.insert(
            key,
            Entry {
                texture,
                parts: placed.clone(),
                mipped,
                bytes,
                last_used: self.epoch,
            },
        ) {
            self.retired.push(old.texture);
            self.bytes -= old.bytes;
        }
        self.bytes += bytes;
        Ok((texture, placed))
    }

    /// Drops old textures beyond the budget. Call right after a submission.
    pub(crate) fn evict<D: Device>(&mut self, device: &mut D, budget: u64) {
        while self.bytes > budget {
            let Some(key) = self
                .entries
                .iter()
                .filter(|(_, e)| e.last_used < self.epoch)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(entry) = self.entries.remove(&key) {
                device.destroy_texture(entry.texture);
                self.bytes -= entry.bytes;
            }
        }
    }

    pub(crate) fn end_frame<D: Device>(&mut self, device: &mut D) {
        self.evict(device, BUDGET);
    }

    pub(crate) fn clear<D: Device>(&mut self, device: &mut D) {
        for (_, entry) in self.entries.drain() {
            device.destroy_texture(entry.texture);
        }
        for texture in self.retired.drain(..) {
            device.destroy_texture(texture);
        }
        self.bytes = 0;
    }
}
