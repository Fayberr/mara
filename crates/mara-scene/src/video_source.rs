//! [`VideoSource`]: where an app pushes frames and elements pick them up.
//!
//! It holds one frame, never a queue: the newest wins. Elements register a
//! watcher and say whether they are on screen; a push wakes only watchers that
//! are, and only once until they have looked.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use crate::{VideoFrame, VideoId};

/// A timestamp this far behind the newest one is not a late frame but the
/// start of a new timeline, as when a clip loops.
const RESTART: Duration = Duration::from_secs(1);

/// What has happened to the frames pushed into a source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoStats {
    /// Frames accepted.
    pub pushed: u64,
    /// Different pictures an element painted.
    pub shown: u64,
    /// Accepted frames replaced by a newer one before a visible element
    /// painted them. Frames that arrive while nothing shows the video are not
    /// counted here.
    pub dropped: u64,
    /// Frames refused because a newer one had been pushed already.
    pub late: u64,
}

struct State {
    latest: Option<Arc<VideoFrame>>,
    revision: u64,
    shown_revision: u64,
    newest: Option<Duration>,
    watchers: Vec<Weak<VideoWatch>>,
    stats: VideoStats,
}

struct Inner {
    id: VideoId,
    state: Mutex<State>,
}

/// A stream of pictures, shared between the thread that decodes and the
/// elements that show it. Cheap to clone; every clone is the same stream.
///
/// ```
/// use mara_scene::{VideoFrame, VideoPlane, VideoSource};
///
/// let source = VideoSource::new();
/// let producer = source.clone();
/// std::thread::spawn(move || {
///     let frame = VideoFrame::bgra(2, 2, VideoPlane::new(vec![255; 16], 8)).expect("fits");
///     producer.push(frame);
/// })
/// .join()
/// .expect("thread");
/// assert_eq!(source.stats().pushed, 1);
/// ```
#[derive(Clone)]
pub struct VideoSource {
    inner: Arc<Inner>,
}

impl Default for VideoSource {
    fn default() -> Self {
        Self::new()
    }
}

/// One element's interest in a source.
pub struct VideoWatch {
    visible: AtomicBool,
    pending: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl VideoWatch {
    /// Say whether the picture can be seen. An unseen watcher is never woken.
    pub fn set_visible(&self, visible: bool) {
        if !self.visible.swap(visible, Ordering::SeqCst) && visible {
            self.pending.store(false, Ordering::SeqCst);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::SeqCst)
    }

    /// Call before reading the source after a wake-up, so that the next push
    /// wakes again.
    pub fn rearm(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }

    /// Whether a push since the last [`rearm`](Self::rearm) needs a wake-up.
    fn claim(&self) -> bool {
        self.is_visible() && !self.pending.swap(true, Ordering::SeqCst)
    }
}

impl fmt::Debug for VideoWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoWatch")
            .field("visible", &self.is_visible())
            .finish_non_exhaustive()
    }
}

fn lock(inner: &Inner) -> MutexGuard<'_, State> {
    // No user code runs under this lock, so poisoned data is still whole.
    inner.state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl VideoSource {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            inner: Arc::new(Inner {
                id: VideoId(NEXT.fetch_add(1, Ordering::Relaxed)),
                state: Mutex::new(State {
                    latest: None,
                    revision: 0,
                    shown_revision: 0,
                    newest: None,
                    watchers: Vec::new(),
                    stats: VideoStats::default(),
                }),
            }),
        }
    }

    pub fn id(&self) -> VideoId {
        self.inner.id
    }

    /// Makes `frame` the picture to show. Returns `false` when it came too
    /// late: its timestamp is up to a second older than one already pushed.
    pub fn push(&self, frame: VideoFrame) -> bool {
        let (wake, old) = {
            let mut state = lock(&self.inner);
            if let (Some(at), Some(newest)) = (frame.timestamp(), state.newest)
                && at < newest
                && newest - at <= RESTART
            {
                state.stats.late += 1;
                return false;
            }
            if let Some(at) = frame.timestamp() {
                state.newest = Some(at);
            }
            let unseen = state.latest.is_some() && state.shown_revision != state.revision;
            let wake = Self::claim_watchers(&mut state);
            if unseen
                && state
                    .watchers
                    .iter()
                    .any(|w| w.upgrade().is_some_and(|w| w.is_visible()))
            {
                state.stats.dropped += 1;
            }
            state.stats.pushed += 1;
            state.revision += 1;
            (wake, state.latest.replace(Arc::new(frame)))
        };
        // Outside the lock: dropping a frame may run the app's buffer return,
        // and waking takes the host's locks.
        drop(old);
        for watch in wake {
            (watch.wake)();
        }
        true
    }

    /// Forgets the picture, so elements show their placeholder again.
    pub fn clear(&self) {
        let (wake, old) = {
            let mut state = lock(&self.inner);
            state.newest = None;
            state.revision += 1;
            state.shown_revision = state.revision;
            (Self::claim_watchers(&mut state), state.latest.take())
        };
        drop(old);
        for watch in wake {
            (watch.wake)();
        }
    }

    /// Accept the next frame whatever its timestamp, as when a short clip
    /// starts over.
    pub fn rewind(&self) {
        lock(&self.inner).newest = None;
    }

    fn claim_watchers(state: &mut State) -> Vec<Arc<VideoWatch>> {
        let mut wake = Vec::new();
        state.watchers.retain(|weak| {
            let Some(watch) = weak.upgrade() else {
                return false;
            };
            if watch.claim() {
                wake.push(watch);
            }
            true
        });
        wake
    }

    /// Registers a watcher. It starts unseen; dropping it unregisters it.
    pub fn watch(&self, wake: impl Fn() + Send + Sync + 'static) -> Arc<VideoWatch> {
        let watch = Arc::new(VideoWatch {
            visible: AtomicBool::new(false),
            pending: AtomicBool::new(false),
            wake: Box::new(wake),
        });
        let mut state = lock(&self.inner);
        state.watchers.retain(|w| w.strong_count() > 0);
        state.watchers.push(Arc::downgrade(&watch));
        watch
    }

    /// Whether any element can be seen showing this source. A producer can
    /// pause, or ask a server for a smaller stream, while it is not.
    pub fn is_visible(&self) -> bool {
        lock(&self.inner)
            .watchers
            .iter()
            .any(|w| w.upgrade().is_some_and(|w| w.is_visible()))
    }

    /// The picture to show and its revision. Painters call
    /// [`show_latest`](Self::show_latest) instead.
    pub fn latest(&self) -> Option<(u64, Arc<VideoFrame>)> {
        let state = lock(&self.inner);
        state.latest.clone().map(|frame| (state.revision, frame))
    }

    /// The revision [`latest`](Self::latest) would return, which also changes
    /// when the picture is cleared.
    pub fn revision(&self) -> u64 {
        lock(&self.inner).revision
    }

    /// [`latest`](Self::latest) for a painter that will draw it: the picture
    /// counts as shown. Both happen under one lock, so a frame pushed in
    /// between cannot count the drawn one as dropped.
    pub fn show_latest(&self) -> Option<(u64, Arc<VideoFrame>)> {
        let mut state = lock(&self.inner);
        let frame = state.latest.clone()?;
        if state.shown_revision != state.revision {
            state.shown_revision = state.revision;
            state.stats.shown += 1;
        }
        Some((state.revision, frame))
    }

    pub fn stats(&self) -> VideoStats {
        lock(&self.inner).stats
    }
}

impl PartialEq for VideoSource {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for VideoSource {}

impl fmt::Debug for VideoSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoSource")
            .field("id", &self.inner.id)
            .field("stats", &self.stats())
            .finish()
    }
}

#[cfg(test)]
#[path = "video_source_tests.rs"]
mod tests;
