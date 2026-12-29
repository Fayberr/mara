//! Shared store for inline animated emoji and stickers at scale.
//!
//! One registered animation shown 200 times shares a single [`ImageId`],
//! decodes once on first visible use, and advances at most once per frame timestamp.
//! Off-screen instances are culled by `mara-ui` and never wake the loop.

use mara_media::{Animation, DecodeLimits, ImageFormat};
use mara_reactive::{Scope, provide_context, use_context};
use mara_scene::{Image, ImageId, ImageOp, Op, Scene, Shape};
use mara_types::{Rect, SharedStr, Size};
use mara_ui::{Element, Leaf, LeafCx, TextRun, inline, leaf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT_EMOJI_IMAGE_ID: AtomicU64 = AtomicU64::new(10_000_000);

/// Counters reported by [`EmojiStore::stats`] for testing and profiling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmojiStats {
    pub registered: usize,
    pub decoded: usize,
    pub total_decodes: u64,
    pub total_ticks: u64,
}

enum EmojiSource {
    Bytes(Arc<[u8]>),
    Path(PathBuf),
}

struct EmojiEntry {
    source: EmojiSource,
    target: Option<(u32, u32)>,
    limits: DecodeLimits,
    image_id: ImageId,
    anim: Option<Animation>,
    failed: bool,
    current_image: Option<Image>,
    current_next_due: Option<Duration>,
    elapsed: Duration,
    last_frame_now: Option<Instant>,
    last_active_now: Option<Instant>,
    decode_count: u64,
    tick_count: u64,
}

impl EmojiEntry {
    fn new(source: EmojiSource, target: Option<(u32, u32)>, limits: DecodeLimits) -> Self {
        Self {
            source,
            target,
            limits,
            image_id: ImageId(NEXT_EMOJI_IMAGE_ID.fetch_add(1, Ordering::Relaxed)),
            anim: None,
            failed: false,
            current_image: None,
            current_next_due: None,
            elapsed: Duration::ZERO,
            last_frame_now: None,
            last_active_now: None,
            decode_count: 0,
            tick_count: 0,
        }
    }

    fn ensure_decoded(&mut self) {
        if self.anim.is_some() || self.failed {
            return;
        }
        self.decode_count += 1;
        let result = match &self.source {
            EmojiSource::Bytes(bytes) => {
                // Support APNG, GIF, animated WebP, and static PNG/JPEG/WebP/GIF uniformly.
                match ImageFormat::detect(bytes) {
                    Some(ImageFormat::Png | ImageFormat::Gif | ImageFormat::Webp) => {
                        Animation::from_bytes(
                            Arc::clone(bytes),
                            self.image_id,
                            self.target,
                            self.limits,
                        )
                    }
                    _ => Err(mara_media::MediaError::UnsupportedFormat),
                }
            }
            EmojiSource::Path(path) => {
                Animation::from_file(path, self.image_id, self.target, self.limits)
            }
        };
        match result {
            Ok(anim) => {
                self.anim = Some(anim);
            }
            Err(_) => {
                self.failed = true;
            }
        }
    }

    /// Returns the shared image handle and next frame delay for `now`.
    /// When called multiple times with the same `now`, returns the cached frame
    /// without advancing or re-decoding.
    fn frame_for(&mut self, now: Instant, animate: bool) -> Option<(Image, Option<Duration>)> {
        self.ensure_decoded();
        let anim = self.anim.as_mut()?;

        if self.last_frame_now == Some(now)
            && let Some(img) = &self.current_image
        {
            return Some((
                img.clone(),
                if animate { self.current_next_due } else { None },
            ));
        }

        if animate {
            if let Some(prev) = self.last_active_now {
                let dt = now.saturating_duration_since(prev);
                // Avoid jumping far ahead after being scrolled out for a long time.
                let step = if !anim.total_duration().is_zero() {
                    dt.min(anim.total_duration())
                } else {
                    dt
                };
                self.elapsed = self.elapsed.saturating_add(step);
            }
            self.last_active_now = Some(now);
        } else {
            self.last_active_now = None;
        }

        let query = anim.frame_at(self.elapsed).ok()?;
        self.tick_count += 1;
        self.last_frame_now = Some(now);
        self.current_next_due = query.next_due;
        self.current_image = Some(query.image.clone());
        Some((query.image, if animate { query.next_due } else { None }))
    }
}

/// Shared texture-friendly store of animated emoji and sticker assets.
#[derive(Clone, Default)]
pub struct EmojiStore {
    entries: Rc<RefCell<HashMap<SharedStr, EmojiEntry>>>,
}

impl std::fmt::Debug for EmojiStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmojiStore")
            .field("stats", &self.stats())
            .finish()
    }
}

impl EmojiStore {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers encoded GIF, animated WebP, APNG, or static PNG/WebP/GIF bytes under `key`.
    pub fn register_bytes(
        &self,
        key: impl Into<SharedStr>,
        bytes: impl Into<Arc<[u8]>>,
        target: Option<(u32, u32)>,
    ) {
        self.register_bytes_with_limits(key, bytes, target, DecodeLimits::default());
    }

    /// Like [`Self::register_bytes`], with custom resource limits.
    pub fn register_bytes_with_limits(
        &self,
        key: impl Into<SharedStr>,
        bytes: impl Into<Arc<[u8]>>,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
    ) {
        self.entries.borrow_mut().insert(
            key.into(),
            EmojiEntry::new(EmojiSource::Bytes(bytes.into()), target, limits),
        );
    }

    /// Registers an emoji or sticker file on disk under `key`.
    pub fn register_file(
        &self,
        key: impl Into<SharedStr>,
        path: impl Into<PathBuf>,
        target: Option<(u32, u32)>,
    ) {
        self.entries.borrow_mut().insert(
            key.into(),
            EmojiEntry::new(
                EmojiSource::Path(path.into()),
                target,
                DecodeLimits::default(),
            ),
        );
    }

    /// Returns aggregate decode and tick counters.
    pub fn stats(&self) -> EmojiStats {
        let map = self.entries.borrow();
        let mut stats = EmojiStats {
            registered: map.len(),
            ..EmojiStats::default()
        };
        for entry in map.values() {
            if entry.anim.is_some() {
                stats.decoded += 1;
            }
            stats.total_decodes += entry.decode_count;
            stats.total_ticks += entry.tick_count;
        }
        stats
    }

    /// Decode and tick counts for a specific registered key.
    pub fn entry_counts(&self, key: &str) -> Option<(u64, u64)> {
        self.entries
            .borrow()
            .get(key)
            .map(|e| (e.decode_count, e.tick_count))
    }

    /// Stable shared [`ImageId`] assigned to `key`.
    pub fn image_id(&self, key: &str) -> Option<ImageId> {
        self.entries.borrow().get(key).map(|e| e.image_id)
    }

    fn frame_for(
        &self,
        key: &str,
        now: Instant,
        animate: bool,
    ) -> Option<(Image, Option<Duration>)> {
        self.entries
            .borrow_mut()
            .get_mut(key)?
            .frame_for(now, animate)
    }
}

thread_local! {
    static DEFAULT_EMOJIS: EmojiStore = EmojiStore::new();
}

/// Installs an [`EmojiStore`] in the reactive context of the current scope.
pub fn provide_emoji_store(cx: Scope, store: EmojiStore) {
    let _ = cx;
    provide_context(store);
}

/// Returns the nearest [`EmojiStore`] from context, or a thread-local default.
pub fn use_emoji_store() -> EmojiStore {
    use_context::<EmojiStore>().unwrap_or_else(|| DEFAULT_EMOJIS.with(Clone::clone))
}

struct EmojiLeaf {
    store: EmojiStore,
    key: SharedStr,
    size: f32,
}

impl Leaf for EmojiLeaf {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::new(self.size, self.size)
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        if rect.is_empty() {
            return;
        }
        let animate = !cx.window_occluded && !cx.reduced_motion;
        let Some((image, next_due)) = self.store.frame_for(&self.key, cx.now, animate) else {
            return;
        };
        let nat_w = image.size.0 as f32;
        let nat_h = image.size.1 as f32;
        if nat_w <= 0.0 || nat_h <= 0.0 {
            return;
        }
        let k = (rect.width / nat_w).min(rect.height / nat_h);
        let dw = nat_w * k;
        let dh = nat_h * k;
        let dest = Rect::new(
            rect.x + (rect.width - dw) * 0.5,
            rect.y + (rect.height - dh) * 0.5,
            dw,
            dh,
        );
        out.push(Op::Image(ImageOp::new(image, Shape::rect(dest))));
        if animate && let Some(due) = next_due {
            cx.wake_at(cx.now + due);
        }
    }
}

/// A lightweight single-node animated emoji drawn from the shared [`EmojiStore`].
pub fn emoji(key: impl Into<SharedStr>, size: f32) -> Element {
    let store = use_emoji_store();
    emoji_from(&store, key, size)
}

/// Like [`emoji`], using an explicit [`EmojiStore`].
pub fn emoji_from(store: &EmojiStore, key: impl Into<SharedStr>, size: f32) -> Element {
    leaf(
        EmojiLeaf {
            store: store.clone(),
            key: key.into(),
            size,
        },
        || (),
    )
}

/// An inline [`TextRun`] wrapping [`emoji`] for use inside `rich_text([...])`.
pub fn inline_emoji(key: impl Into<SharedStr>, size: f32) -> TextRun {
    inline(emoji(key, size))
}

/// Like [`inline_emoji`], using an explicit [`EmojiStore`].
pub fn inline_emoji_from(store: &EmojiStore, key: impl Into<SharedStr>, size: f32) -> TextRun {
    inline(emoji_from(store, key, size))
}

/// A larger sticker element backed by the same shared [`EmojiStore`].
pub fn sticker(key: impl Into<SharedStr>, size: f32) -> Element {
    emoji(key, size)
}
