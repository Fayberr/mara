use crate::pixel::{Pixel, bilinear, pack};
use mara_types::{IntRect, Point, Rect};
use rustc_hash::FxHashMap;
use std::hash::Hash;
use std::mem::size_of;

pub(crate) const EMPTY: IntRect = IntRect::new(0, 0, 0, 0);

pub(crate) fn intersect(a: IntRect, b: IntRect) -> IntRect {
    a.intersect(b).unwrap_or(EMPTY)
}

pub(crate) fn union(a: IntRect, b: IntRect) -> IntRect {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    IntRect::from_ltrb(
        a.x.min(b.x),
        a.y.min(b.y),
        a.right().max(b.right()),
        a.bottom().max(b.bottom()),
    )
}

pub(crate) fn outset(rect: IntRect, n: i32) -> IntRect {
    if rect.is_empty() {
        return EMPTY;
    }
    IntRect::from_ltrb(
        rect.x.saturating_sub(n),
        rect.y.saturating_sub(n),
        rect.right().saturating_add(n),
        rect.bottom().saturating_add(n),
    )
}

pub(crate) fn bounds(rect: Rect) -> IntRect {
    if rect.is_empty()
        || ![rect.x, rect.y, rect.right(), rect.bottom()]
            .into_iter()
            .all(f32::is_finite)
    {
        EMPTY
    } else {
        rect.round_out()
    }
}

pub(crate) fn point(x: i32, y: i32) -> Point {
    Point::new(x as f32 + 0.5, y as f32 + 0.5)
}

pub(crate) fn area(rect: IntRect) -> usize {
    rect.width.max(0) as usize * rect.height.max(0) as usize
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct View<'a> {
    pub rect: IntRect,
    pub pixels: &'a [Pixel],
    pub stride: usize,
}

impl<'a> View<'a> {
    pub fn row(self, x: i32, y: i32, width: i32) -> &'a [Pixel] {
        let start = (y - self.rect.y) as usize * self.stride + (x - self.rect.x) as usize;
        &self.pixels[start..start + width as usize]
    }

    #[inline]
    pub fn get(self, x: i32, y: i32) -> Pixel {
        if x >= self.rect.x && x < self.rect.right() && y >= self.rect.y && y < self.rect.bottom() {
            self.pixels[(y - self.rect.y) as usize * self.stride + (x - self.rect.x) as usize]
        } else {
            0
        }
    }

    #[inline]
    pub fn clamped(self, x: i32, y: i32) -> Pixel {
        self.get(
            x.clamp(self.rect.x, self.rect.right() - 1),
            y.clamp(self.rect.y, self.rect.bottom() - 1),
        )
    }

    pub fn sample(self, p: Point, clamp: bool) -> Pixel {
        pack(self.sample_channels(p, clamp))
    }

    pub fn sample_channels(self, p: Point, clamp: bool) -> [f32; 4] {
        bilinear(p.x, p.y, |x, y| {
            if clamp {
                self.clamped(x, y)
            } else {
                self.get(x, y)
            }
        })
    }
}

pub(crate) struct Surface<'a> {
    pub rect: IntRect,
    pub pixels: &'a mut [Pixel],
    pub stride: usize,
}

impl<'a> Surface<'a> {
    pub fn packed(rect: IntRect, pixels: &'a mut [Pixel]) -> Self {
        Self {
            rect,
            pixels,
            stride: rect.width as usize,
        }
    }

    pub fn view(&self) -> View<'_> {
        View {
            rect: self.rect,
            pixels: self.pixels,
            stride: self.stride,
        }
    }

    pub fn row_mut(&mut self, x: i32, y: i32, width: i32) -> &mut [Pixel] {
        let start = (y - self.rect.y) as usize * self.stride + (x - self.rect.x) as usize;
        &mut self.pixels[start..start + width as usize]
    }

    pub fn clear(&mut self, rect: IntRect, pixel: Pixel) {
        if rect.is_empty() {
            return;
        }
        let start = (rect.y - self.rect.y) as usize * self.stride;
        let end = (start + rect.height as usize * self.stride).min(self.pixels.len());
        let x = (rect.x - self.rect.x) as usize;
        let right = x + rect.width as usize;
        if x == 0 && right == self.stride {
            self.pixels[start..end].fill(pixel);
        } else {
            for row in self.pixels[start..end].chunks_mut(self.stride) {
                row[x..right].fill(pixel);
            }
        }
    }

    pub fn copy(&mut self, rect: IntRect, source: View<'_>) {
        for y in rect.y..rect.bottom() {
            self.row_mut(rect.x, y, rect.width)
                .copy_from_slice(source.row(rect.x, y, rect.width));
        }
    }
}

#[derive(Debug)]
struct Buffer {
    pixels: Vec<Pixel>,
    last_frame: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Pool {
    buffers: Vec<Buffer>,
    frame: u64,
    pub peak_in_use: usize,
    in_use: usize,
}

impl Pool {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.peak_in_use = 0;
        self.buffers.retain(|b| self.frame - b.last_frame <= 30);
    }

    pub fn bytes(&self) -> usize {
        self.buffers
            .iter()
            .map(|b| b.pixels.capacity() * size_of::<Pixel>())
            .sum()
    }

    pub fn metadata_bytes(&self) -> usize {
        self.buffers.capacity() * size_of::<Buffer>()
    }

    pub fn take(&mut self, len: usize) -> Vec<Pixel> {
        let choice = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.pixels.capacity() >= len && b.pixels.capacity() <= len.saturating_mul(4)
            })
            .min_by_key(|(_, b)| b.pixels.capacity())
            .map(|(i, _)| i);
        let mut pixels = choice.map_or_else(Vec::new, |i| self.buffers.swap_remove(i).pixels);
        pixels.resize(len, 0);
        self.in_use += pixels.capacity() * size_of::<Pixel>();
        self.peak_in_use = self.peak_in_use.max(self.in_use);
        pixels
    }

    pub fn give(&mut self, pixels: Vec<Pixel>) {
        const LIMIT: usize = 32 * 1024 * 1024;
        let bytes = pixels.capacity() * size_of::<Pixel>();
        self.in_use -= bytes;
        if bytes == 0 || bytes > LIMIT {
            return;
        }
        let mut retained = self.bytes();
        while retained + bytes > LIMIT {
            let Some((index, _)) = self
                .buffers
                .iter()
                .enumerate()
                .min_by_key(|(_, b)| b.last_frame)
            else {
                break;
            };
            retained -= self.buffers.swap_remove(index).pixels.capacity() * size_of::<Pixel>();
        }
        self.buffers.push(Buffer {
            pixels,
            last_frame: self.frame,
        });
    }
}

#[derive(Debug)]
pub(crate) struct Cache<K, V> {
    entries: FxHashMap<K, Entry<V>>,
    transient: Option<(K, V)>,
    bytes: usize,
    limit: usize,
    /// What the entries that no later frame asked for hold, and may hold.
    once: usize,
    once_limit: usize,
    clock: u64,
    /// Counted by [`Cache::trim`], which ends one.
    frame: u64,
}

#[derive(Debug)]
struct Entry<V> {
    value: V,
    bytes: usize,
    used: u64,
    made: u64,
    /// Whether a later frame asked for it.
    again: bool,
}

impl<K: Eq + Hash, V> Cache<K, V> {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: FxHashMap::default(),
            transient: None,
            bytes: 0,
            limit,
            once: 0,
            once_limit: limit,
            clock: 0,
            frame: 0,
        }
    }

    /// A cache for what follows from a shape. One that moves or grows needs another
    /// entry in every frame and never the last one again, so those get an eighth of
    /// the room and do not push out the shapes that stay.
    pub fn for_shapes(limit: usize) -> Self {
        Self {
            once_limit: limit / 8,
            ..Self::new(limit)
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes + self.entries.capacity() * (size_of::<(K, Entry<V>)>() + 1)
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        if let Some(entry) = self.entries.get_mut(key) {
            self.clock += 1;
            entry.used = self.clock;
            if !entry.again && entry.made != self.frame {
                entry.again = true;
                self.once -= entry.bytes;
            }
            return Some(&entry.value);
        }
        self.transient
            .as_ref()
            .and_then(|(k, value)| (k == key).then_some(value))
    }

    pub fn insert(&mut self, key: K, value: V, payload: usize) -> &V
    where
        K: Clone,
    {
        let bytes = payload + size_of::<(K, Entry<V>)>() * 2 + 32;
        // Draw large resources without evicting the ordinary working set.
        if bytes > self.limit {
            return &self.transient.insert((key, value)).1;
        }
        self.remove(&key);
        if self.once.saturating_add(bytes) > self.once_limit {
            self.remove_older_half();
        }
        while self.bytes().saturating_add(bytes) > self.limit && self.remove_oldest() {}

        self.clock += 1;
        self.bytes += bytes;
        self.once += bytes;
        let entry = self.entries.entry(key).or_insert(Entry {
            value,
            bytes,
            used: self.clock,
            made: self.frame,
            again: false,
        });
        &entry.value
    }

    fn remove(&mut self, key: &K) {
        if let Some(entry) = self.entries.remove(key) {
            self.bytes -= entry.bytes;
            if !entry.again {
                self.once -= entry.bytes;
            }
        }
    }

    /// Drops about half of the entries that one frame used. All in one go, as the next
    /// frame comes with new ones.
    fn remove_older_half(&mut self) {
        let once = || self.entries.values().filter(|entry| !entry.again);
        let mean = once().map(|entry| entry.used).sum::<u64>() / once().count().max(1) as u64;
        self.entries.retain(|_, entry| {
            let keep = entry.again || entry.used > mean;
            if !keep {
                self.bytes -= entry.bytes;
                self.once -= entry.bytes;
            }
            keep
        });
    }

    fn remove_oldest(&mut self) -> bool
    where
        K: Clone,
    {
        let oldest = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.used)
            .map(|(key, _)| key.clone());
        if let Some(key) = &oldest {
            self.remove(key);
        }
        oldest.is_some()
    }

    pub fn trim(&mut self) {
        self.transient = None;
        self.frame += 1;
        if self.entries.capacity() > self.entries.len().max(16) * 4 || self.bytes() > self.limit {
            self.entries.shrink_to_fit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cache;

    /// A shape that moves leaves an entry behind in every frame.
    #[test]
    fn what_is_used_once_neither_fills_the_cache_nor_pushes_out_what_stays() {
        let mut cache = Cache::for_shapes(64 * 1024);
        for stays in 0..8 {
            cache.insert(stays, 0u8, 512);
        }
        cache.trim();
        for frame in 100..5_000 {
            for stays in 0..8 {
                assert!(cache.get(&stays).is_some(), "{stays} is gone at {frame}");
            }
            cache.insert(frame, 0, 512);
            // Two parts of the window that are painted again can both show it.
            assert!(cache.get(&frame).is_some());
            cache.trim();
        }
        assert!(cache.bytes() < 24 * 1024, "{}", cache.bytes());
    }
}
