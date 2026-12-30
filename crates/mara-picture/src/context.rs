//! Shared image cache and loader context for `mara-picture`.

use crate::loading::PictureInner;
use crate::residency::Residency;
use mara_media::{
    DEFAULT_CACHE_BYTES, DecodeLimits, DecodedImage, ImageCache, ImageKey, ImageLoader, LoadHandle,
    MediaError,
};
use mara_reactive::{Scope, provide_context, use_context};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// Shared decoded image cache and background decode pool provided via context.
///
/// The capacity of the cache is also the budget for the pixels of
/// [`picture`](crate::picture)s: when everything resident is more, those out of
/// view let go of theirs, the one seen longest ago first, and decode again when
/// they are seen. Pictures in view always stay, so the budget is a target and
/// not a hard limit.
#[derive(Clone)]
pub struct MediaContext {
    cache: Rc<RefCell<ImageCache>>,
    loader: Rc<ImageLoader>,
    residency: Rc<RefCell<Residency>>,
}

impl std::fmt::Debug for MediaContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cache = self.cache.borrow();
        f.debug_struct("MediaContext")
            .field("cache_len", &cache.len())
            .field("cache_bytes_used", &cache.bytes_used())
            .field("cache_capacity_bytes", &cache.capacity_bytes())
            .field("loader_active_threads", &self.loader.active_threads())
            .finish()
    }
}

impl Default for MediaContext {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaContext {
    /// Creates a context with the default 32 MB [`ImageCache`] and a lazy [`ImageLoader`].
    pub fn new() -> Self {
        Self::with_cache_bytes(DEFAULT_CACHE_BYTES)
    }

    /// Creates a context with a custom byte limit for its [`ImageCache`].
    pub fn with_cache_bytes(max_bytes: usize) -> Self {
        Self {
            cache: Rc::new(RefCell::new(ImageCache::new(max_bytes))),
            loader: Rc::new(ImageLoader::new()),
            residency: Rc::default(),
        }
    }

    /// Creates a context wrapping caller-supplied cache and loader instances.
    pub fn from_parts(cache: ImageCache, loader: ImageLoader) -> Self {
        Self {
            cache: Rc::new(RefCell::new(cache)),
            loader: Rc::new(loader),
            residency: Rc::default(),
        }
    }

    /// Pixel bytes currently held by the shared cache.
    pub fn cache_bytes_used(&self) -> usize {
        self.cache.borrow().bytes_used()
    }

    /// Byte limit configured on the shared cache.
    pub fn cache_capacity_bytes(&self) -> usize {
        self.cache.borrow().capacity_bytes()
    }

    /// Number of decoded entries currently cached.
    pub fn cache_len(&self) -> usize {
        self.cache.borrow().len()
    }

    /// Number of live background decode threads.
    pub fn active_threads(&self) -> usize {
        self.loader.active_threads()
    }

    /// Updates the byte budget, letting go of the least recently used images
    /// immediately if more is resident.
    pub fn set_cache_capacity_bytes(&self, max_bytes: usize) {
        self.cache.borrow_mut().set_capacity_bytes(max_bytes);
        self.trim();
    }

    /// Takes note of a picture that has asked for pixels, which count towards
    /// the budget.
    pub(crate) fn listed(&self, picture: &Rc<RefCell<PictureInner>>) {
        self.residency.borrow_mut().add(picture);
    }

    /// How many pictures a look at the budget goes through.
    #[cfg(test)]
    pub(crate) fn residency_len(&self) -> usize {
        self.residency.borrow().len()
    }

    /// See [`Residency::trim`].
    pub(crate) fn trim(&self) {
        if let (Ok(mut residency), Ok(mut cache)) =
            (self.residency.try_borrow_mut(), self.cache.try_borrow_mut())
        {
            residency.trim(&mut cache);
        }
    }

    /// Looks up a decoded image in the cache, marking it most recently used.
    pub fn get_cached(&self, key: &ImageKey) -> Option<DecodedImage> {
        self.cache.borrow_mut().get(key)
    }

    /// Stores a decoded image in the cache (subject to its byte limit).
    pub fn insert_cached(&self, key: ImageKey, image: DecodedImage) {
        self.cache.borrow_mut().insert(key, image);
    }

    /// Clears all cached decoded images.
    pub fn clear_cache(&self) {
        self.cache.borrow_mut().clear();
    }

    /// Queues an off-thread file decode on the shared loader.
    pub fn load_file<F>(
        &self,
        path: PathBuf,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
        callback: F,
    ) -> LoadHandle
    where
        F: FnOnce(Result<DecodedImage, MediaError>) + Send + 'static,
    {
        self.loader.load_file(path, target, limits, callback)
    }

    /// [`Self::load_file`] that tells the size from the header first.
    pub(crate) fn load_file_sized<S, F>(
        &self,
        path: PathBuf,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
        on_size: S,
        callback: F,
    ) -> LoadHandle
    where
        S: FnOnce((u32, u32)) + Send + 'static,
        F: FnOnce(Result<DecodedImage, MediaError>) + Send + 'static,
    {
        self.loader
            .load_file_sized(path, target, limits, on_size, callback)
    }

    /// Queues an off-thread byte decode on the shared loader.
    pub fn load_bytes<F>(
        &self,
        bytes: Arc<[u8]>,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
        callback: F,
    ) -> LoadHandle
    where
        F: FnOnce(Result<DecodedImage, MediaError>) + Send + 'static,
    {
        self.loader.load_bytes(bytes, target, limits, callback)
    }

    /// Returns a cloned handle to the underlying loader.
    pub fn loader(&self) -> Rc<ImageLoader> {
        Rc::clone(&self.loader)
    }
}

thread_local! {
    static DEFAULT_MEDIA: MediaContext = MediaContext::new();
}

/// Installs a [`MediaContext`] in the reactive context of the current scope.
pub fn provide_media_context(cx: Scope, ctx: MediaContext) {
    let _ = cx;
    provide_context(ctx);
}

/// Creates and installs a [`MediaContext`] whose shared [`ImageCache`] is capped
/// at `max_bytes`.
pub fn provide_image_cache(cx: Scope, max_bytes: usize) -> MediaContext {
    let ctx = MediaContext::with_cache_bytes(max_bytes);
    provide_media_context(cx, ctx.clone());
    ctx
}

/// Returns the nearest [`MediaContext`] from reactive context, or a thread-local
/// default (32 MB cache) if none was provided.
pub fn use_media_context() -> MediaContext {
    use_context::<MediaContext>().unwrap_or_else(|| DEFAULT_MEDIA.with(Clone::clone))
}
