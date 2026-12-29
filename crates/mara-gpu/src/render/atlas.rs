//! A shelf packed atlas with least recently used eviction.
//!
//! Entries are placed on shelves of similar height. When nothing fits, the
//! oldest shelf that no pending draw can still be reading is emptied. Uploads
//! only touch the new entry.

use std::collections::HashMap;
use std::hash::Hash;

use crate::device::{Device, Format, GpuError, TexDesc, TexId};

#[derive(Debug)]
struct Shelf<K> {
    y: u32,
    height: u32,
    next: u32,
    last_used: u64,
    keys: Vec<K>,
}

#[derive(Debug)]
struct Entry<V> {
    value: V,
    shelf: usize,
}

/// Where new entries go, or why they cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Full {
    /// Every candidate shelf is used by draws not yet submitted.
    Pinned,
    /// The entry is larger than the atlas itself.
    TooLarge,
}

#[derive(Debug)]
pub(crate) struct Atlas<K, V> {
    pub(crate) texture: TexId,
    format: Format,
    width: u32,
    height: u32,
    initial: (u32, u32),
    max_width: u32,
    max_height: u32,
    shelves: Vec<Shelf<K>>,
    entries: HashMap<K, Entry<V>>,
    /// Entries used in this epoch may be read by pending draws.
    epoch: u64,
}

impl<K: Clone + Eq + Hash, V: Copy> Atlas<K, V> {
    pub(crate) fn new<D: Device>(
        device: &mut D,
        format: Format,
        width: u32,
        height: u32,
        max: u32,
    ) -> Result<Self, GpuError> {
        let max = device.max_texture_size().min(max);
        let width = width.min(max);
        let height = height.min(max);
        let texture = device.create_texture(TexDesc {
            width,
            height,
            format,
            target: false,
        })?;
        Ok(Self {
            texture,
            format,
            width,
            height,
            initial: (width, height),
            max_width: max,
            max_height: max,
            shelves: Vec::new(),
            entries: HashMap::new(),
            epoch: 1,
        })
    }

    pub(crate) fn bytes(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * u64::from(self.format.bytes_per_texel())
    }

    /// Marks that everything recorded so far has been submitted.
    pub(crate) fn submitted(&mut self) {
        self.epoch += 1;
    }

    /// Looks an entry up and keeps its shelf alive for this epoch.
    pub(crate) fn get(&mut self, key: &K) -> Option<V> {
        let entry = self.entries.get(key)?;
        self.shelves[entry.shelf].last_used = self.epoch;
        Some(entry.value)
    }

    /// Reserves `width` by `height` texels and returns their top left corner.
    pub(crate) fn reserve(&mut self, width: u32, height: u32) -> Result<(usize, u32, u32), Full> {
        if width > self.width || height > self.height {
            return Err(Full::TooLarge);
        }
        let rounded = height.max(1).next_multiple_of(4).min(self.height);
        // A shelf that fits without wasting more than a quarter.
        let fitting = self
            .shelves
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.height >= height
                    && s.height <= rounded + rounded / 4 + 4
                    && self.width - s.next >= width
            })
            .min_by_key(|(_, s)| s.height)
            .map(|(i, _)| i);
        let index = if let Some(index) = fitting {
            index
        } else {
            let top = self.shelves.last().map_or(0, |s| s.y + s.height);
            if self.height - top >= rounded {
                self.shelves.push(Shelf {
                    y: top,
                    height: rounded,
                    next: 0,
                    last_used: self.epoch,
                    keys: Vec::new(),
                });
                self.shelves.len() - 1
            } else {
                self.recycle(height)?
            }
        };
        let shelf = &mut self.shelves[index];
        let at = (index, shelf.next, shelf.y);
        shelf.next += width;
        shelf.last_used = self.epoch;
        Ok(at)
    }

    fn recycle(&mut self, height: u32) -> Result<usize, Full> {
        let oldest = self
            .shelves
            .iter()
            .enumerate()
            .filter(|(_, s)| s.height >= height && s.last_used < self.epoch)
            .min_by_key(|(_, s)| (s.last_used, s.height))
            .map(|(i, _)| i);
        if let Some(index) = oldest {
            let shelf = &mut self.shelves[index];
            for key in shelf.keys.drain(..) {
                self.entries.remove(&key);
            }
            shelf.next = 0;
            return Ok(index);
        }
        // No shelf is tall enough: start over if nothing is pinned.
        if self.shelves.iter().all(|s| s.last_used < self.epoch) {
            self.clear();
            let rounded = height.max(1).next_multiple_of(4).min(self.height);
            self.shelves.push(Shelf {
                y: 0,
                height: rounded,
                next: 0,
                last_used: self.epoch,
                keys: Vec::new(),
            });
            return Ok(0);
        }
        Err(Full::Pinned)
    }

    /// Records the entry written at a place [`Self::reserve`] returned.
    pub(crate) fn insert(&mut self, shelf: usize, key: K, value: V) {
        self.shelves[shelf].keys.push(key.clone());
        self.entries.insert(key, Entry { value, shelf });
    }

    pub(crate) fn clear(&mut self) {
        self.shelves.clear();
        self.entries.clear();
    }

    /// Doubles both sides up to their limits, dropping the contents. Only call
    /// right after [`Self::submitted`], so no pending draw reads the old texture.
    pub(crate) fn grow<D: Device>(&mut self, device: &mut D) -> Result<bool, GpuError> {
        let width = (self.width * 2).min(self.max_width);
        let height = (self.height * 2).min(self.max_height);
        if (width, height) == (self.width, self.height) {
            return Ok(false);
        }
        self.replace(device, width, height)?;
        Ok(true)
    }

    /// Empties the atlas and returns a grown one to its starting size.
    pub(crate) fn shrink<D: Device>(&mut self, device: &mut D) -> Result<(), GpuError> {
        self.clear();
        let (width, height) = self.initial;
        if (width, height) != (self.width, self.height) {
            self.replace(device, width, height)?;
        }
        Ok(())
    }

    fn replace<D: Device>(
        &mut self,
        device: &mut D,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        let texture = device.create_texture(TexDesc {
            width,
            height,
            format: self.format,
            target: false,
        })?;
        device.destroy_texture(self.texture);
        self.texture = texture;
        self.width = width;
        self.height = height;
        self.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas(width: u32, height: u32) -> Atlas<u32, u32> {
        Atlas {
            texture: TexId(0),
            format: Format::R8,
            width,
            height,
            initial: (width, height),
            max_width: width,
            max_height: height,
            shelves: Vec::new(),
            entries: HashMap::new(),
            epoch: 1,
        }
    }

    fn put(atlas: &mut Atlas<u32, u32>, key: u32, w: u32, h: u32) -> Result<(), Full> {
        let (shelf, x, y) = atlas.reserve(w, h)?;
        atlas.insert(shelf, key, x + y * 1000);
        Ok(())
    }

    #[test]
    fn evicts_the_oldest_shelf_only_after_a_submit() {
        let mut a = atlas(64, 32);
        put(&mut a, 1, 64, 16).expect("fits");
        put(&mut a, 2, 64, 16).expect("fits");
        assert_eq!(put(&mut a, 3, 64, 16), Err(Full::Pinned));
        a.submitted();
        assert!(a.get(&1).is_some());
        put(&mut a, 3, 64, 16).expect("evicts 2");
        assert!(a.get(&2).is_none());
        assert!(a.get(&1).is_some());
        assert_eq!(a.get(&3), Some(16 * 1000));
    }

    #[test]
    fn restarts_for_a_taller_entry_and_rejects_oversized_ones() {
        let mut a = atlas(64, 32);
        put(&mut a, 1, 8, 8).expect("fits");
        a.submitted();
        put(&mut a, 2, 8, 30).expect("restart");
        assert!(a.get(&1).is_none());
        assert_eq!(put(&mut a, 3, 65, 4), Err(Full::TooLarge));
    }
}
