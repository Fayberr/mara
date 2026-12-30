//! Render targets for scratch regions, layers and filters, reused between
//! frames and released by `trim`.

use crate::device::{Device, Format, GpuError, TexDesc, TexId};

/// Idle targets unused for this many frames are released.
const KEEP: u64 = 30;

#[derive(Debug)]
struct Item {
    texture: TexId,
    width: u32,
    height: u32,
    used: u64,
    free: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Pool {
    items: Vec<Item>,
    frame: u64,
}

impl Pool {
    /// A BGRA8 render target at least `width` by `height`. Contents are
    /// undefined.
    pub(crate) fn take<D: Device>(
        &mut self,
        device: &mut D,
        width: u32,
        height: u32,
    ) -> Result<(TexId, u32, u32), GpuError> {
        self.take_within(device, width, height, u64::MAX)
    }

    /// As [`Self::take`], but never reuses a target of more than `limit`
    /// bytes, so that a byte budget holds.
    pub(crate) fn take_within<D: Device>(
        &mut self,
        device: &mut D,
        width: u32,
        height: u32,
        limit: u64,
    ) -> Result<(TexId, u32, u32), GpuError> {
        // Rounded up so that a layer that grows a little keeps its texture.
        let max = device.max_texture_size();
        let (w, h) = (
            width.max(1).next_multiple_of(64).min(max),
            height.max(1).next_multiple_of(64).min(max),
        );
        if width > max || height > max {
            return Err(GpuError::new("layer larger than the device allows"));
        }
        let best = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                i.free
                    && i.width >= width
                    && i.height >= height
                    && u64::from(i.width) * u64::from(i.height) <= u64::from(w) * u64::from(h) * 2
                    && u64::from(i.width) * u64::from(i.height) * 4 <= limit
            })
            .min_by_key(|(_, i)| u64::from(i.width) * u64::from(i.height))
            .map(|(i, _)| i);
        if let Some(index) = best {
            let item = &mut self.items[index];
            item.free = false;
            item.used = self.frame;
            return Ok((item.texture, item.width, item.height));
        }
        let texture = device.create_texture(TexDesc {
            width: w,
            height: h,
            format: Format::Bgra8,
            target: true,
        })?;
        self.items.push(Item {
            texture,
            width: w,
            height: h,
            used: self.frame,
            free: false,
        });
        Ok((texture, w, h))
    }

    pub(crate) fn give(&mut self, texture: TexId) {
        if let Some(item) = self.items.iter_mut().find(|i| i.texture == texture) {
            item.free = true;
        }
    }

    /// Releases targets that have not been used for a while.
    pub(crate) fn end_frame<D: Device>(&mut self, device: &mut D) {
        self.frame += 1;
        let frame = self.frame;
        self.items.retain(|i| {
            let keep = !i.free || frame - i.used < KEEP;
            if !keep {
                device.destroy_texture(i.texture);
            }
            keep
        });
    }

    pub(crate) fn clear<D: Device>(&mut self, device: &mut D) {
        for item in self.items.drain(..) {
            device.destroy_texture(item.texture);
        }
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.items
            .iter()
            .map(|i| u64::from(i.width) * u64::from(i.height) * 4)
            .sum()
    }
}
