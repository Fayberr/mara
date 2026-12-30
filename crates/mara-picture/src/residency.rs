//! The pictures of one media context that have pixels or a decode coming, and
//! letting go of the pixels of those that are not in view once everything
//! resident is over the budget.
//!
//! Nothing here runs by itself. It looks when new pixels have arrived or the
//! budget has changed, and takes "in view" from where the last paint put each
//! picture, so there is no timer and no work per frame.

use crate::loading::PictureInner;
use mara_media::ImageCache;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Residency {
    /// Those with pixels or a decode coming. A page may have many more that
    /// were never seen, and they cost nothing here.
    listed: Vec<Weak<RefCell<PictureInner>>>,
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
    /// Takes up a picture that has just asked for pixels. It stays until a
    /// look finds it with none and none coming.
    pub fn add(&mut self, picture: &Rc<RefCell<PictureInner>>) {
        if self.listed.len() >= self.tidy_at {
            self.listed.retain(|p| p.strong_count() > 0);
            self.tidy_at = (self.listed.len() * 2).max(16);
        }
        self.listed.push(Rc::downgrade(picture));
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.listed.len()
    }

    /// Drops what is not in view and no longer waited for, then brings what
    /// is resident under the capacity of `cache`: first what no picture holds,
    /// then the pictures out of view, the one seen longest ago first. Pictures
    /// in view stay, even if they alone are more.
    pub fn trim(&mut self, cache: &mut ImageCache) {
        self.looks += 1;
        let looks = self.looks;
        let mut pictures = Vec::with_capacity(self.listed.len());
        // Bytes that only pictures hold, so the cache does not count them.
        let mut outside = 0;
        let mut counted = HashSet::new();
        self.listed.retain(|listed| {
            let Some(shared) = listed.upgrade() else {
                return false;
            };
            if let Ok(mut picture) = shared.try_borrow_mut() {
                picture.look(looks);
                if let Some(image) = picture.decoded() {
                    let cached = picture
                        .cached_as
                        .as_ref()
                        .and_then(|key| cache.peek(key))
                        .is_some_and(|c| Arc::ptr_eq(&c.image.pixels, &image.pixels));
                    if !cached && counted.insert(image.pixels.as_ptr()) {
                        outside += image.pixels.len() * size_of::<u32>();
                    }
                } else if picture.in_flight.is_none() {
                    picture.listed = false;
                    return false;
                }
            }
            pictures.push(shared);
            true
        });

        let budget = cache.capacity_bytes();
        let mut resident = cache.bytes_used() + outside;
        if resident <= budget {
            return;
        }
        resident -= cache.evict_unshared(resident - budget);
        if resident <= budget {
            return;
        }
        let mut held: HashMap<*const u32, Held> = HashMap::new();
        for (index, picture) in pictures.iter().enumerate() {
            let Ok(picture) = picture.try_borrow() else {
                continue;
            };
            let Some(image) = picture.decoded() else {
                continue;
            };
            let entry = held.entry(image.pixels.as_ptr()).or_insert_with(|| Held {
                bytes: image.pixels.len() * size_of::<u32>(),
                in_view: false,
                seen: 0,
                owners: Vec::new(),
            });
            entry.in_view |= picture.bounds.get().is_some();
            entry.seen = entry.seen.max(picture.seen);
            entry.owners.push(index);
        }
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

#[cfg(test)]
mod tests {
    use crate::{MediaContext, picture};
    use mara_media::{DecodeLimits, ImageCache, ImageLoader};
    use mara_scene::{Image, ImageId};
    use mara_testing::TestApp;
    use mara_ui::prelude::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn only_pictures_with_pixels_or_a_decode_coming_are_looked_at() {
        let loader = ImageLoader::with_config(1, Duration::from_secs(5));
        let media = MediaContext::from_parts(ImageCache::default(), loader);
        // Keeps the one decoder busy, so that nothing comes back meanwhile.
        let (release, wait) = mpsc::channel::<()>();
        media.load_bytes(vec![0].into(), None, DecodeLimits::default(), move |_| {
            let _ = wait.recv();
        });
        let context = media.clone();
        let _app = TestApp::builder()
            .size(100.0, 100.0)
            .verify_damage(false)
            .build(move |_| {
                let own = Image::new(ImageId(1), (1, 1), 1, vec![0xFF00_0000]);
                column()
                    .height(100.0)
                    .overflow(Overflow::Scroll)
                    .child(picture(own).context(context.clone()).height(40.0))
                    .children((0..50).map(|_| {
                        picture(std::path::PathBuf::from("/nowhere/mara.png"))
                            .context(context.clone())
                            .height(40.0)
                            .shrink(0.0)
                    }))
            });
        let listed = media.residency_len();
        assert!(
            (1..=3).contains(&listed),
            "{listed} of 51: the two in view and no more"
        );
        drop(release);
    }
}
