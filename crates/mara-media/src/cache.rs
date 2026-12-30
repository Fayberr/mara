use crate::DecodedImage;
use mara_types::SharedStr;
use std::collections::HashMap;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Arc;

/// Default byte budget for [`ImageCache`] (32 MB).
pub const DEFAULT_CACHE_BYTES: usize = 32 * 1024 * 1024;

/// Cache key identifying an image source and optional decoded target size.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub source: ImageKeySource,
    pub target: Option<(u32, u32)>,
}

/// Source identity inside an [`ImageKey`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageKeySource {
    /// Logical key provided by the caller.
    Named(SharedStr),
    /// Path on disk.
    Path(PathBuf),
    /// Content hash (for example from encoded bytes).
    Hash(u64),
}

impl ImageKey {
    pub fn named(name: impl Into<SharedStr>, target: Option<(u32, u32)>) -> Self {
        Self {
            source: ImageKeySource::Named(name.into()),
            target,
        }
    }

    pub fn path(path: impl Into<PathBuf>, target: Option<(u32, u32)>) -> Self {
        Self {
            source: ImageKeySource::Path(path.into()),
            target,
        }
    }

    pub fn hash(hash: u64, target: Option<(u32, u32)>) -> Self {
        Self {
            source: ImageKeySource::Hash(hash),
            target,
        }
    }
}

struct Node {
    key: ImageKey,
    value: DecodedImage,
    bytes: usize,
    prev: Option<usize>,
    next: Option<usize>,
}

/// Bounded LRU cache of decoded image pixels.
///
/// Evicts the least recently used entries whenever total pixel storage exceeds `capacity_bytes`.
pub struct ImageCache {
    capacity_bytes: usize,
    bytes_used: usize,
    map: HashMap<ImageKey, usize>,
    nodes: Vec<Option<Node>>,
    free: Vec<usize>,
    head: Option<usize>, // Most recently used.
    tail: Option<usize>, // Least recently used.
}

impl std::fmt::Debug for ImageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageCache")
            .field("len", &self.map.len())
            .field("bytes_used", &self.bytes_used)
            .field("capacity_bytes", &self.capacity_bytes)
            .finish()
    }
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_BYTES)
    }
}

impl ImageCache {
    /// Creates an empty cache with the given byte budget.
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity_bytes,
            bytes_used: 0,
            map: HashMap::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            head: None,
            tail: None,
        }
    }

    /// Number of cached entries.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Total pixel bytes currently held in the cache.
    pub fn bytes_used(&self) -> usize {
        self.bytes_used
    }

    /// Maximum pixel bytes the cache may hold.
    pub fn capacity_bytes(&self) -> usize {
        self.capacity_bytes
    }

    /// Changes the byte limit and immediately evicts least recently used entries if over budget.
    pub fn set_capacity_bytes(&mut self, capacity_bytes: usize) {
        self.capacity_bytes = capacity_bytes;
        self.evict_to_fit();
    }

    /// Returns a cloned handle to the cached image and marks it most recently used.
    pub fn get(&mut self, key: &ImageKey) -> Option<DecodedImage> {
        let idx = *self.map.get(key)?;
        self.move_to_front(idx);
        self.nodes[idx].as_ref().map(|node| node.value.clone())
    }

    /// Inserts or replaces an image. Entries larger than `capacity_bytes` are not cached.
    pub fn insert(&mut self, key: ImageKey, value: DecodedImage) {
        let bytes = value.image.pixels.len().saturating_mul(size_of::<u32>());
        if bytes > self.capacity_bytes {
            self.remove(&key);
            return;
        }
        if let Some(&idx) = self.map.get(&key) {
            if let Some(node) = self.nodes[idx].as_mut() {
                self.bytes_used = self.bytes_used.saturating_sub(node.bytes);
                node.value = value;
                node.bytes = bytes;
                self.bytes_used = self.bytes_used.saturating_add(bytes);
            }
            self.move_to_front(idx);
            self.evict_to_fit();
            return;
        }
        let node = Node {
            key: key.clone(),
            value,
            bytes,
            prev: None,
            next: None,
        };
        let idx = if let Some(slot) = self.free.pop() {
            self.nodes[slot] = Some(node);
            slot
        } else {
            let slot = self.nodes.len();
            self.nodes.push(Some(node));
            slot
        };
        self.bytes_used = self.bytes_used.saturating_add(bytes);
        self.map.insert(key, idx);
        self.push_front(idx);
        self.evict_to_fit();
    }

    /// Looks up an image without marking it used.
    pub fn peek(&self, key: &ImageKey) -> Option<&DecodedImage> {
        let idx = *self.map.get(key)?;
        self.nodes[idx].as_ref().map(|node| &node.value)
    }

    /// Drops entries whose pixels nothing else holds, least recently used
    /// first, until `bytes` are freed or none are left. Returns what was freed.
    pub fn evict_unshared(&mut self, bytes: usize) -> usize {
        let mut freed = 0;
        let mut next = self.tail;
        while freed < bytes {
            let Some(idx) = next else {
                break;
            };
            let Some(node) = self.nodes[idx].as_ref() else {
                break;
            };
            next = node.prev;
            if Arc::strong_count(&node.value.image.pixels) > 1 {
                continue;
            }
            freed = freed.saturating_add(node.bytes);
            let key = node.key.clone();
            self.remove(&key);
        }
        freed
    }

    /// Removes a specific entry from the cache.
    pub fn remove(&mut self, key: &ImageKey) -> Option<DecodedImage> {
        let idx = self.map.remove(key)?;
        self.unlink(idx);
        let node = self.nodes[idx].take()?;
        self.bytes_used = self.bytes_used.saturating_sub(node.bytes);
        self.free.push(idx);
        Some(node.value)
    }

    /// Clears all entries.
    pub fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free.clear();
        self.head = None;
        self.tail = None;
        self.bytes_used = 0;
    }

    fn evict_to_fit(&mut self) {
        while self.bytes_used > self.capacity_bytes {
            let Some(tail_idx) = self.tail else {
                break;
            };
            self.unlink(tail_idx);
            if let Some(node) = self.nodes[tail_idx].take() {
                self.map.remove(&node.key);
                self.bytes_used = self.bytes_used.saturating_sub(node.bytes);
                self.free.push(tail_idx);
            }
        }
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.unlink(idx);
        self.push_front(idx);
    }

    fn push_front(&mut self, idx: usize) {
        let old_head = self.head;
        if let Some(node) = self.nodes[idx].as_mut() {
            node.prev = None;
            node.next = old_head;
        }
        if let Some(h) = old_head {
            if let Some(head_node) = self.nodes[h].as_mut() {
                head_node.prev = Some(idx);
            }
        } else {
            self.tail = Some(idx);
        }
        self.head = Some(idx);
    }

    fn unlink(&mut self, idx: usize) {
        let (prev, next) = match self.nodes[idx].as_ref() {
            Some(node) => (node.prev, node.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pnode) = self.nodes[p].as_mut() {
                pnode.next = next;
            }
        } else if self.head == Some(idx) {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(nnode) = self.nodes[n].as_mut() {
                nnode.prev = prev;
            }
        } else if self.tail == Some(idx) {
            self.tail = prev;
        }
        if let Some(node) = self.nodes[idx].as_mut() {
            node.prev = None;
            node.next = None;
        }
    }
}
