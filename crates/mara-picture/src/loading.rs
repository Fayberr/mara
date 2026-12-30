//! What one mounted picture knows: its source, the pixels it has and the
//! decode it is waiting for.

use crate::context::MediaContext;
use crate::fit::{ObjectFit, ObjectPosition};
use crate::sizes;
use crate::source::PictureSource;
use crate::target::{REDECODE_GROWTH_FACTOR, UNBOUNDED, decode_target, sharp_enough};
use mara_media::{DecodeLimits, DecodedImage, ImageKey, LoadHandle};
use mara_reactive::Signal;
use mara_scene::Image;
use mara_types::{Color, SharedStr, Size};
use mara_ui::BoundsRef;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoadPhase {
    Loading,
    Ready,
    Error,
}

#[derive(Clone)]
pub(crate) struct DecodeDelivery {
    generation: u64,
    /// Taken by whoever applies it, so that the signal holds no pixels.
    payload: Arc<Mutex<Option<Payload>>>,
}

enum Payload {
    /// What the header of a file says, ahead of its pixels.
    Size((u32, u32)),
    Pixels {
        key: ImageKey,
        target: (u32, u32),
        /// The size was known when the decode was asked for, so the target is
        /// what the box needs and not a guess.
        informed: bool,
        result: Result<DecodedImage, SharedStr>,
    },
}

impl DecodeDelivery {
    fn new(generation: u64, payload: Payload) -> Self {
        Self {
            generation,
            payload: Arc::new(Mutex::new(Some(payload))),
        }
    }
}

pub(crate) struct PictureInner {
    pub(crate) media: MediaContext,
    pub(crate) source: PictureSource,
    pub(crate) fit: ObjectFit,
    pub(crate) position: ObjectPosition,
    pub(crate) intrinsic_size: Option<Size>,
    pub(crate) placeholder_color: Option<Color>,
    pub(crate) preview: Option<Image>,
    pub(crate) preview_blur: f32,
    pub(crate) fade_in: Duration,
    pub(crate) limits: DecodeLimits,
    pub(crate) delivery: Signal<Option<DecodeDelivery>>,
    pub(crate) phase: Signal<LoadPhase>,
    pub(crate) revision: Signal<u64>,
    pub(crate) generation: u64,
    pub(crate) in_flight: Option<LoadHandle>,
    pub(crate) in_flight_target: Option<(u32, u32)>,
    /// The target of the last delivered decode. It is not requested twice, so
    /// a limit or a full cache cannot keep the loader busy.
    pub(crate) delivered_target: Option<(u32, u32)>,
    pub(crate) image: Option<Image>,
    pub(crate) original_size: Option<(u32, u32)>,
    pub(crate) pending_fade: bool,
    pub(crate) fade_start: Option<Instant>,
    pub(crate) error_message: Option<SharedStr>,
    /// The widest the layout would let the picture be, in logical pixels.
    pub(crate) available_width: Option<f32>,
    /// Where the last paint put the picture: nowhere if it was not in view.
    pub(crate) bounds: BoundsRef,
    /// The last look that found it in view.
    pub(crate) seen: u64,
    /// Where the cache has the pixels, if it kept them.
    pub(crate) cached_as: Option<ImageKey>,
    /// Bumped to be drawn anew: a picture out of view is not painted again by
    /// itself, and keeps what it drew.
    pub(crate) epoch: Signal<u64>,
    /// Its pixels have been here before, so they do not fade in again.
    pub(crate) shown: bool,
    /// It is among those a look at the budget goes through.
    pub(crate) listed: bool,
}

impl PictureInner {
    /// Whether nothing says yet how large the picture is.
    pub(crate) fn size_unknown(&self) -> bool {
        self.intrinsic_size.is_none() && self.original_size.is_none() && self.image.is_none()
    }

    /// Takes over a decoded size, and lays out again if it is news.
    fn learn_size(&mut self, size: (u32, u32)) {
        sizes::remember(&self.source, size);
        if self.original_size != Some(size) {
            self.original_size = Some(size);
            if self.intrinsic_size.is_none() {
                self.revision.update(|r| *r = r.wrapping_add(1));
            }
        }
    }

    /// Notes whether the picture is in view. Out of view, it gives up a
    /// decode that no thread has started on.
    pub(crate) fn look(&mut self, now: u64) -> bool {
        let in_view = self.bounds.get().is_some();
        if in_view {
            self.seen = now;
        } else if self
            .in_flight
            .as_ref()
            .is_some_and(LoadHandle::cancel_if_queued)
        {
            self.in_flight = None;
            self.in_flight_target = None;
            self.draw_anew();
        }
        in_view
    }

    /// The pixels this picture decoded. An image of the app's is not one.
    pub(crate) fn decoded(&self) -> Option<&Image> {
        match self.source {
            PictureSource::Image(_) => None,
            _ => self.image.as_ref(),
        }
    }

    /// Lets go of the pixels and of everything drawn with them. The size stays,
    /// so nothing moves, and the next paint asks for them again.
    pub(crate) fn release(&mut self) {
        self.cancel_in_flight();
        self.image = None;
        self.delivered_target = None;
        self.pending_fade = false;
        self.fade_start = None;
        // Loading once more, with the placeholder that goes with that.
        self.phase.set(LoadPhase::Loading);
        self.draw_anew();
    }

    fn draw_anew(&mut self) {
        self.epoch.update(|e| *e = e.wrapping_add(1));
    }

    pub(crate) fn cancel_in_flight(&mut self) {
        if let Some(handle) = self.in_flight.take() {
            handle.cancel();
        }
        self.in_flight_target = None;
    }

    pub(crate) fn set_source(&mut self, source: PictureSource) {
        if self.source == source {
            return;
        }
        self.cancel_in_flight();
        self.generation = self.generation.wrapping_add(1);
        self.source = source;
        self.image = None;
        self.original_size = sizes::known(&self.source, &self.limits);
        self.delivered_target = None;
        self.pending_fade = false;
        self.fade_start = None;
        self.error_message = None;
        self.cached_as = None;
        self.shown = false;

        if let PictureSource::Image(img) = &self.source {
            self.image = Some(img.clone());
            self.original_size = Some(img.size);
            self.phase.set(LoadPhase::Ready);
        } else {
            self.phase.set(LoadPhase::Loading);
        }
        // Out of view nothing paints it again, and what it drew holds the old
        // pixels.
        self.draw_anew();
    }

    /// Returns whether a decode came in, so what is resident may have grown.
    pub(crate) fn apply_delivery(&mut self, delivery: DecodeDelivery) -> bool {
        // Taken even if it is for an earlier source, or it would stay.
        let payload = delivery
            .payload
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if delivery.generation != self.generation {
            return false;
        }
        let (key, target, informed, result) = match payload {
            None => return false,
            Some(Payload::Size(size)) => {
                // Pixels, if they are here already, know better.
                if self.image.is_none() {
                    self.learn_size(size);
                }
                return false;
            }
            Some(Payload::Pixels {
                key,
                target,
                informed,
                result,
            }) => (key, target, informed, result),
        };
        self.in_flight = None;
        self.in_flight_target = None;
        match result {
            Ok(decoded) => {
                sizes::remember(&self.source, decoded.original_size);
                let mut key = key;
                // Cached under what a box of this size asks for, so that the
                // picture finds it when it is mounted again.
                if target.0 == UNBOUNDED || target.1 == UNBOUNDED {
                    let fitted = decode_target(self.fit, target, decoded.original_size);
                    key = self.source.cache_key(Some(fitted)).unwrap_or(key);
                }
                self.media.insert_cached(key.clone(), decoded.clone());
                // The first decode guesses the size from the box alone. If the
                // crop needs more pixels, keep the placeholder and ask again
                // instead of showing a soft picture first.
                if self.image.is_none() && !informed {
                    let need = decode_target(self.fit, target, decoded.original_size);
                    if !sharp_enough(decoded.image.size, decoded.original_size, need) {
                        self.original_size = Some(decoded.original_size);
                        self.revision.update(|r| *r = r.wrapping_add(1));
                        return true;
                    }
                }
                // What was drawn holds the pixels this replaces, and stays
                // as long as nothing paints it again.
                if self.image.is_some() && self.bounds.get().is_none() {
                    self.draw_anew();
                }
                self.delivered_target = Some(target);
                let first_ready = !self.shown;
                self.image = Some(decoded.image);
                self.cached_as = Some(key);
                self.shown = true;
                self.original_size = Some(decoded.original_size);
                self.error_message = None;
                self.phase.set(LoadPhase::Ready);
                if first_ready && !self.fade_in.is_zero() {
                    self.pending_fade = true;
                    self.fade_start = None;
                }
            }
            Err(msg) => {
                if self.image.is_some() {
                    // It keeps the pixels it has, and does not ask for these
                    // again.
                    self.delivered_target = Some(target);
                } else {
                    // One that was shown keeps its box.
                    if !self.shown {
                        sizes::forget(&self.source);
                        self.original_size = None;
                    }
                    self.error_message = Some(msg);
                    self.phase.set(LoadPhase::Error);
                }
            }
        }
        self.revision.update(|r| *r = r.wrapping_add(1));
        true
    }

    pub(crate) fn ensure_loaded(&mut self, bounds: (u32, u32)) {
        if matches!(self.source, PictureSource::Image(_)) {
            return;
        }
        let mut target = match self.original_size {
            Some(original) => decode_target(self.fit, bounds, original),
            None => bounds,
        };
        if let (Some(img), Some(original)) = (&self.image, self.original_size)
            && (sharp_enough(img.size, original, target) || self.delivered_target == Some(target))
        {
            return;
        }
        if let Some(pending) = self.in_flight_target {
            let covers = (target.0 as f32) <= (pending.0 as f32) * REDECODE_GROWTH_FACTOR
                && (target.1 as f32) <= (pending.1 as f32) * REDECODE_GROWTH_FACTOR;
            if covers {
                return;
            }
        }

        let Some(mut key) = self.source.cache_key(Some(target)) else {
            return;
        };
        if let Some(cached) = self.media.get_cached(&key) {
            let need = decode_target(self.fit, bounds, cached.original_size);
            let enough =
                need == target || sharp_enough(cached.image.size, cached.original_size, need);
            self.learn_size(cached.original_size);
            if enough {
                self.cancel_in_flight();
                self.image = Some(cached.image);
                self.cached_as = Some(key);
                self.shown = true;
                self.delivered_target = Some(need);
                self.pending_fade = false;
                self.fade_start = None;
                self.error_message = None;
                self.phase.set(LoadPhase::Ready);
                return;
            }
            target = need;
            let Some(larger) = self.source.cache_key(Some(target)) else {
                return;
            };
            key = larger;
            if let Some(cached) = self.media.get_cached(&key) {
                self.cancel_in_flight();
                self.image = Some(cached.image);
                self.cached_as = Some(key);
                self.shown = true;
                self.delivered_target = Some(target);
                self.pending_fade = false;
                self.fade_start = None;
                self.error_message = None;
                self.phase.set(LoadPhase::Ready);
                return;
            }
        }
        if self.phase.get_untracked() == LoadPhase::Error && self.image.is_none() {
            return;
        }

        self.cancel_in_flight();
        self.in_flight_target = Some(target);
        let generation = self.generation;
        let sender = self.delivery.sender();
        let limits = self.limits;
        let cb_key = key.clone();
        let informed = self.original_size.is_some();
        let callback = move |res: Result<DecodedImage, mara_media::MediaError>| {
            let result = res.map_err(|err| SharedStr::from(err.to_string()));
            let pixels = Payload::Pixels {
                key: cb_key,
                target,
                informed,
                result,
            };
            sender.set(Some(DecodeDelivery::new(generation, pixels)));
        };
        let handle = match &self.source {
            PictureSource::Path(path) if !informed => {
                let early = self.delivery.sender();
                let on_size = move |size| {
                    early.set(Some(DecodeDelivery::new(generation, Payload::Size(size))));
                };
                self.media
                    .load_file_sized(path.clone(), Some(target), limits, on_size, callback)
            }
            PictureSource::Path(path) => {
                self.media
                    .load_file(path.clone(), Some(target), limits, callback)
            }
            PictureSource::Bytes(bytes) => {
                self.media
                    .load_bytes(Arc::clone(bytes), Some(target), limits, callback)
            }
            PictureSource::Image(_) => return,
        };
        self.in_flight = Some(handle);
    }
}
