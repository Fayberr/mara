//! The mounted pictures of one media context, and letting go of the pixels of
//! those that are not in view once everything resident is over the budget.
//!
//! Nothing here runs by itself. It looks when new pixels have arrived or the
//! budget has changed, and takes "in view" from where the last paint put each
//! picture, so there is no timer and no work per frame.

use crate::loading::PictureInner;
use mara_media::ImageCache;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Residency {
    mounted: Vec<Weak<RefCell<PictureInner>>>,
    /// Counts the looks, to tell which picture was seen longest ago.
    looks: u64,
    /// How long the list may get before it is cleared of what is gone.
    tidy_at: usize,
}

/// One decoded picture held by one or more mounted ones.
struct Held {
    bytes: usize,
    in_view: bool,
    seen: u64,
    owners: Vec<usize>,
}

impl Residency {
    pub fn add(&mut self, picture: &Rc<RefCell<PictureInner>>) {
        if self.mounted.len() >= self.tidy_at {
            self.mounted.retain(|p| p.strong_count() > 0);
            self.tidy_at = (self.mounted.len() * 2).max(16);
        }
        self.mounted.push(Rc::downgrade(picture));
    }

    /// Drops what is not in view and no longer waited for, then brings what
    /// is resident under the capacity of `cache`: first what no picture holds,
    /// then the pictures out of view, the one seen longest ago first. Pictures
    /// in view stay, even if they alone are more.
    pub fn trim(&mut self, cache: &mut ImageCache) {
        self.looks += 1;
        let pictures: Vec<_> = self.mounted.iter().filter_map(Weak::upgrade).collect();
        let mut held: HashMap<*const u32, Held> = HashMap::new();
        // Bytes that only pictures hold, so the cache does not count them.
        let mut outside = 0;
        for (index, picture) in pictures.iter().enumerate() {
            let Ok(mut picture) = picture.try_borrow_mut() else {
                continue;
            };
            let in_view = picture.look(self.looks);
            let Some(image) = picture.decoded() else {
                continue;
            };
            let entry = held.entry(image.pixels.as_ptr()).or_insert_with(|| {
                let bytes = image.pixels.len() * size_of::<u32>();
                let cached = picture
                    .cached_as
                    .as_ref()
                    .and_then(|key| cache.peek(key))
                    .is_some_and(|c| Arc::ptr_eq(&c.image.pixels, &image.pixels));
                if !cached {
                    outside += bytes;
                }
                Held {
                    bytes,
                    in_view: false,
                    seen: 0,
                    owners: Vec::new(),
                }
            });
            entry.in_view |= in_view;
            entry.seen = entry.seen.max(picture.seen);
            entry.owners.push(index);
        }

        let budget = cache.capacity_bytes();
        let mut resident = cache.bytes_used() + outside;
        if resident <= budget {
            return;
        }
        resident -= cache.evict_unshared(resident - budget);
        let mut out_of_view: Vec<Held> = held.into_values().filter(|h| !h.in_view).collect();
        out_of_view.sort_by_key(|h| h.seen);
        for picture in out_of_view {
            if resident <= budget {
                return;
            }
            for &owner in &picture.owners {
                let Ok(mut owner) = pictures[owner].try_borrow_mut() else {
                    continue;
                };
                if let Some(key) = &owner.cached_as {
                    cache.remove(key);
                }
                owner.release();
            }
            resident = resident.saturating_sub(picture.bytes);
        }
    }
}
