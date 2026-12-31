use crate::{DecodeLimits, DecodeOptions, DecodedImage, ImageKey, MediaError};
use mara_scene::ImageId;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Maximum number of decoder worker threads allowed by architecture contract.
pub const MAX_LOADER_THREADS: usize = 2;

/// Default idle timeout before worker threads terminate (5 seconds).
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(5);

type Callback = Box<dyn FnOnce(Result<DecodedImage, MediaError>) + Send + 'static>;
type SizeCallback = Box<dyn FnOnce((u32, u32)) + Send + 'static>;

/// Where one request stands.
const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

#[derive(Clone)]
enum Source {
    Bytes(Arc<[u8]>),
    File(PathBuf),
}

impl Source {
    fn same_content(&self, other: &Self) -> bool {
        match (self, other) {
            // Fast path: identical Arc allocation avoids scanning bytes.
            (Self::Bytes(a), Self::Bytes(b)) => Arc::ptr_eq(a, b) || a.as_ref() == b.as_ref(),
            (Self::File(a), Self::File(b)) => a == b,
            _ => false,
        }
    }
}

struct Subscriber {
    state: Arc<AtomicU8>,
    /// Told the size from the header of a file before it is decoded.
    on_size: Option<SizeCallback>,
    callback: Callback,
}

impl Subscriber {
    fn cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire) == CANCELLED
    }
}

struct Job {
    job_id: u64,
    key: ImageKey,
    source: Source,
    options: DecodeOptions,
}

struct InFlight {
    job_id: u64,
    /// A worker has taken it up.
    started: bool,
    source: Source,
    subscribers: Vec<Subscriber>,
}

struct State {
    queue: VecDeque<Job>,
    inflight: HashMap<ImageKey, Vec<InFlight>>,
    active_workers: usize,
    idle_workers: usize,
    shutting_down: bool,
    handles: Vec<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    notify: Condvar,
    max_workers: usize,
    idle_timeout: Duration,
}

/// Handle returned by [`ImageLoader`] to cancel a pending or in-flight request.
#[derive(Clone, Debug)]
pub struct LoadHandle {
    state: Arc<AtomicU8>,
}

impl LoadHandle {
    /// Marks this request cancelled.
    ///
    /// If all subscribers for a queued job cancel before decoding starts, the decode is skipped.
    /// If decoding is already running, this subscriber's callback will not be invoked.
    pub fn cancel(&self) {
        self.state.store(CANCELLED, Ordering::Release);
    }

    /// Cancels the request only if no worker has taken it up, so that no work
    /// is thrown away. Returns whether it did.
    pub fn cancel_if_queued(&self) -> bool {
        self.state
            .compare_exchange(QUEUED, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Whether [`Self::cancel`] has been called on this handle.
    pub fn is_cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire) == CANCELLED
    }
}

/// Asynchronous image loader backed by at most 2 lazily spawned worker threads.
///
/// No threads exist until the first request is submitted. Idle workers exit automatically
/// after the configured idle timeout (default 5 s). Equal in-flight requests are deduplicated.
pub struct ImageLoader {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for ImageLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        f.debug_struct("ImageLoader")
            .field("active_workers", &state.active_workers)
            .field("pending_jobs", &state.queue.len())
            .field("inflight_keys", &state.inflight.len())
            .field("max_workers", &self.shared.max_workers)
            .field("idle_timeout", &self.shared.idle_timeout)
            .finish()
    }
}

impl Default for ImageLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageLoader {
    /// Creates a loader with up to 2 worker threads and a 5 second idle timeout.
    /// Spawns no threads until the first load is submitted.
    pub fn new() -> Self {
        Self::with_config(MAX_LOADER_THREADS, DEFAULT_IDLE_TIMEOUT)
    }

    /// Creates a loader with custom thread cap (clamped to `1..=2`) and idle timeout.
    pub fn with_config(max_workers: usize, idle_timeout: Duration) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    queue: VecDeque::new(),
                    inflight: HashMap::new(),
                    active_workers: 0,
                    idle_workers: 0,
                    shutting_down: false,
                    handles: Vec::new(),
                }),
                notify: Condvar::new(),
                max_workers: max_workers.clamp(1, MAX_LOADER_THREADS),
                idle_timeout,
            }),
        }
    }

    /// Returns the number of live worker threads currently spawned.
    pub fn active_threads(&self) -> usize {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_workers
    }

    /// Returns the number of queued jobs waiting for a worker.
    pub fn pending_count(&self) -> usize {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .queue
            .len()
    }

    /// Queues decoding of encoded image bytes.
    ///
    /// Equal `(content hash, target)` requests share one decode and invoke all non-cancelled
    /// callbacks with cloned handles to the same pixel buffer.
    pub fn load_bytes<F>(
        &self,
        bytes: impl Into<Arc<[u8]>>,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
        callback: F,
    ) -> LoadHandle
    where
        F: FnOnce(Result<DecodedImage, MediaError>) + Send + 'static,
    {
        let bytes = bytes.into();
        let key = ImageKey::hash(fnv1a_64(&bytes), target);
        let options = self.make_options(target, limits);
        self.enqueue(key, Source::Bytes(bytes), options, None, Box::new(callback))
    }

    /// Queues decoding of an image file from disk.
    ///
    /// Equal `(path, target)` requests share one decode and invoke all non-cancelled callbacks.
    pub fn load_file<F>(
        &self,
        path: impl Into<PathBuf>,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
        callback: F,
    ) -> LoadHandle
    where
        F: FnOnce(Result<DecodedImage, MediaError>) + Send + 'static,
    {
        let path = path.into();
        let key = ImageKey::path(path.clone(), target);
        let options = self.make_options(target, limits);
        self.enqueue(key, Source::File(path), options, None, Box::new(callback))
    }

    /// Like [`Self::load_file`], but also calls `on_size` with the size read
    /// from the header, see [`probe_size`](crate::probe_size), before the
    /// pixels are decoded. It is not called if the header gives no size, or if
    /// the request joins one that is already past its header.
    pub fn load_file_sized<S, F>(
        &self,
        path: impl Into<PathBuf>,
        target: Option<(u32, u32)>,
        limits: DecodeLimits,
        on_size: S,
        callback: F,
    ) -> LoadHandle
    where
        S: FnOnce((u32, u32)) + Send + 'static,
        F: FnOnce(Result<DecodedImage, MediaError>) + Send + 'static,
    {
        let path = path.into();
        let key = ImageKey::path(path.clone(), target);
        let options = self.make_options(target, limits);
        let on_size: Option<SizeCallback> = Some(Box::new(on_size));
        self.enqueue(
            key,
            Source::File(path),
            options,
            on_size,
            Box::new(callback),
        )
    }

    fn make_options(&self, target: Option<(u32, u32)>, limits: DecodeLimits) -> DecodeOptions {
        DecodeOptions {
            target,
            limits,
            id: ImageId::unique(),
            revision: 1,
        }
    }

    fn enqueue(
        &self,
        key: ImageKey,
        source: Source,
        options: DecodeOptions,
        on_size: Option<SizeCallback>,
        callback: Callback,
    ) -> LoadHandle {
        let status = Arc::new(AtomicU8::new(QUEUED));
        let handle = LoadHandle {
            state: Arc::clone(&status),
        };
        let sub = Subscriber {
            state: status,
            on_size,
            callback,
        };

        let mut finished_handles = Vec::new();
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.shutting_down {
                drop(state);
                (sub.callback)(Err(MediaError::Cancelled));
                return handle;
            }
            if let Some(bucket) = state.inflight.get_mut(&key)
                && let Some(entry) = bucket.iter_mut().find(|e| e.source.same_content(&source))
            {
                if entry.started {
                    sub.state.store(STARTED, Ordering::Release);
                }
                entry.subscribers.push(sub);
                return handle;
            }
            let job_id = options.id.0;
            state
                .inflight
                .entry(key.clone())
                .or_default()
                .push(InFlight {
                    job_id,
                    started: false,
                    source: source.clone(),
                    subscribers: vec![sub],
                });
            state.queue.push_back(Job {
                job_id,
                key,
                source,
                options,
            });
            if state.idle_workers > 0 {
                self.shared.notify.notify_one();
            } else if state.active_workers < self.shared.max_workers {
                // Reap handles of previously exited idle workers before spawning new ones.
                if state.handles.len() >= self.shared.max_workers {
                    finished_handles = std::mem::take(&mut state.handles);
                }
                state.active_workers += 1;
                let shared = Arc::clone(&self.shared);
                match thread::Builder::new()
                    .name("mara-media".into())
                    .spawn(move || worker_loop(shared))
                {
                    Ok(join) => state.handles.push(join),
                    Err(err) => {
                        state.active_workers = state.active_workers.saturating_sub(1);
                        let subs = state
                            .queue
                            .pop_back()
                            .map(|j| take_inflight(&mut state.inflight, &j.key, j.job_id))
                            .unwrap_or_default();
                        drop(state);
                        for h in finished_handles {
                            let _ = h.join();
                        }
                        for s in subs {
                            if !s.cancelled() {
                                (s.callback)(Err(MediaError::Decode {
                                    format: None,
                                    message: format!("failed to spawn decode thread: {err}"),
                                }));
                            }
                        }
                        return handle;
                    }
                }
            }
        }
        for h in finished_handles {
            let _ = h.join();
        }
        handle
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        let handles = {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.shutting_down = true;
            let queued = std::mem::take(&mut state.queue);
            let mut cancelled_subs = Vec::new();
            for job in queued {
                cancelled_subs.extend(take_inflight(&mut state.inflight, &job.key, job.job_id));
            }
            self.shared.notify.notify_all();
            let handles = std::mem::take(&mut state.handles);
            drop(state);
            for sub in cancelled_subs {
                if !sub.cancelled() {
                    (sub.callback)(Err(MediaError::Cancelled));
                }
            }
            handles
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        let job = {
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(job) = state.queue.pop_front() {
                    break job;
                }
                if state.shutting_down {
                    state.active_workers = state.active_workers.saturating_sub(1);
                    return;
                }
                state.idle_workers += 1;
                let (guard, timeout) = shared
                    .notify
                    .wait_timeout(state, shared.idle_timeout)
                    .unwrap_or_else(|e| e.into_inner());
                state = guard;
                state.idle_workers = state.idle_workers.saturating_sub(1);
                if timeout.timed_out() && state.queue.is_empty() {
                    state.active_workers = state.active_workers.saturating_sub(1);
                    return;
                }
            }
        };

        let all_cancelled = {
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            let should_skip = state
                .inflight
                .get_mut(&job.key)
                .and_then(|bucket| bucket.iter_mut().find(|e| e.job_id == job.job_id))
                .is_none_or(|e| {
                    // Marked first: what is not cancelled by now stays wanted.
                    e.started = true;
                    for sub in &e.subscribers {
                        let _ = sub.state.compare_exchange(
                            QUEUED,
                            STARTED,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                    }
                    e.subscribers.iter().all(Subscriber::cancelled)
                });
            if should_skip {
                take_inflight(&mut state.inflight, &job.key, job.job_id);
                true
            } else {
                false
            }
        };
        if all_cancelled {
            continue;
        }

        let result = match &job.source {
            Source::Bytes(bytes) => crate::decode_bytes(bytes, &job.options),
            Source::File(path) => {
                crate::decode::read_file(path, &job.options.limits).and_then(|bytes| {
                    deliver_size(&shared, &job, &bytes);
                    crate::decode_bytes(&bytes, &job.options)
                })
            }
        };

        let subscribers = {
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            take_inflight(&mut state.inflight, &job.key, job.job_id)
        };

        // Invoke callbacks outside the mutex so callbacks may re-enter ImageLoader.
        let active_subs: Vec<Subscriber> = subscribers
            .into_iter()
            .filter(|sub| !sub.cancelled())
            .collect();
        let last_idx = active_subs.len().checked_sub(1);
        match (result, last_idx) {
            (Ok(img), Some(last)) => {
                for (i, sub) in active_subs.into_iter().enumerate() {
                    if i == last {
                        (sub.callback)(Ok(img));
                        break;
                    }
                    (sub.callback)(Ok(img.clone()));
                }
            }
            (Err(err), Some(last)) => {
                for (i, sub) in active_subs.into_iter().enumerate() {
                    if i == last {
                        (sub.callback)(Err(err));
                        break;
                    }
                    (sub.callback)(Err(clone_error(&err)));
                }
            }
            (_, None) => {}
        }
    }
}

/// Tells those who asked for it what the header says.
fn deliver_size(shared: &Shared, job: &Job, bytes: &[u8]) {
    let waiting: Vec<SizeCallback> = {
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state
            .inflight
            .get_mut(&job.key)
            .and_then(|bucket| bucket.iter_mut().find(|e| e.job_id == job.job_id))
            .map(|entry| {
                entry
                    .subscribers
                    .iter_mut()
                    .filter(|sub| !sub.cancelled())
                    .filter_map(|sub| sub.on_size.take())
                    .collect()
            })
            .unwrap_or_default()
    };
    if waiting.is_empty() {
        return;
    }
    if let Some(size) =
        crate::probe::probe_size_for_target(bytes, &job.options.limits, job.options.target)
    {
        for on_size in waiting {
            on_size(size);
        }
    }
}

fn clone_error(err: &MediaError) -> MediaError {
    match err {
        MediaError::Io(io_err) => {
            MediaError::Io(std::io::Error::new(io_err.kind(), io_err.to_string()))
        }
        MediaError::UnsupportedFormat => MediaError::UnsupportedFormat,
        MediaError::Decode { format, message } => MediaError::Decode {
            format: *format,
            message: message.clone(),
        },
        MediaError::LimitExceeded { message } => MediaError::LimitExceeded {
            message: message.clone(),
        },
        MediaError::EmptyAnimation => MediaError::EmptyAnimation,
        MediaError::Cancelled => MediaError::Cancelled,
    }
}

fn take_inflight(
    inflight: &mut HashMap<ImageKey, Vec<InFlight>>,
    key: &ImageKey,
    job_id: u64,
) -> Vec<Subscriber> {
    let Some(bucket) = inflight.get_mut(key) else {
        return Vec::new();
    };
    let Some(pos) = bucket.iter().position(|entry| entry.job_id == job_id) else {
        return Vec::new();
    };
    let entry = bucket.swap_remove(pos);
    if bucket.is_empty() {
        inflight.remove(key);
    }
    entry.subscribers
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn solid_png(r: u8, g: u8, b: u8) -> Arc<[u8]> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("png header");
            writer.write_image_data(&[r, g, b]).expect("png data");
        }
        out.into()
    }

    #[test]
    fn forced_hash_collision_decodes_distinct_bytes_separately() {
        let loader = ImageLoader::with_config(1, Duration::from_millis(200));
        let blocker = Arc::new((Mutex::new(false), Condvar::new()));
        let blocker_worker = Arc::clone(&blocker);

        // Hold the worker busy so colliding jobs coexist in the same inflight bucket.
        let (started_tx, started_rx) = mpsc::channel();
        loader.load_bytes(
            solid_png(0, 0, 0),
            None,
            DecodeLimits::default(),
            move |_| {
                let _ = started_tx.send(());
                let (lock, cvar) = &*blocker_worker;
                let mut ready = lock.lock().unwrap();
                while !*ready {
                    ready = cvar.wait(ready).unwrap();
                }
            },
        );
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        let forced_key = ImageKey::hash(0xDEAD_BEEF_CAFE_BABE, None);
        let red = solid_png(255, 0, 0);
        let blue = solid_png(0, 0, 255);
        let blue_copy: Arc<[u8]> = blue.as_ref().to_vec().into();
        assert!(!Arc::ptr_eq(&blue, &blue_copy));

        let (red_tx, red_rx) = mpsc::channel();
        let (blue1_tx, blue1_rx) = mpsc::channel();
        let (blue2_tx, blue2_rx) = mpsc::channel();
        let (blue3_tx, blue3_rx) = mpsc::channel();

        // Red and blue collide on the same hash key but have different bytes.
        let opts_r = loader.make_options(None, DecodeLimits::default());
        loader.enqueue(
            forced_key.clone(),
            Source::Bytes(red),
            opts_r,
            None,
            Box::new(move |res| red_tx.send(res.unwrap()).unwrap()),
        );

        let opts_b1 = loader.make_options(None, DecodeLimits::default());
        loader.enqueue(
            forced_key.clone(),
            Source::Bytes(Arc::clone(&blue)),
            opts_b1,
            None,
            Box::new(move |res| blue1_tx.send(res.unwrap()).unwrap()),
        );

        // Same Arc pointer deduplicates.
        let opts_b2 = loader.make_options(None, DecodeLimits::default());
        loader.enqueue(
            forced_key.clone(),
            Source::Bytes(blue),
            opts_b2,
            None,
            Box::new(move |res| blue2_tx.send(res.unwrap()).unwrap()),
        );

        // Different Arc with identical bytes also deduplicates.
        let opts_b3 = loader.make_options(None, DecodeLimits::default());
        loader.enqueue(
            forced_key.clone(),
            Source::Bytes(blue_copy),
            opts_b3,
            None,
            Box::new(move |res| blue3_tx.send(res.unwrap()).unwrap()),
        );

        {
            let state = loader.shared.state.lock().unwrap();
            let bucket = state.inflight.get(&forced_key).expect("collision bucket");
            assert_eq!(bucket.len(), 2, "expected distinct red and blue entries");
        }

        // Release blocker and check every callback got the exact right image.
        {
            let (lock, cvar) = &*blocker;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }

        let r = red_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let b1 = blue1_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let b2 = blue2_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let b3 = blue3_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        assert_eq!(r.image.pixels[0], 0xFFFF_0000);
        assert_eq!(b1.image.pixels[0], 0xFF00_00FF);
        assert_eq!(b2.image.pixels[0], 0xFF00_00FF);
        assert_eq!(b3.image.pixels[0], 0xFF00_00FF);
        assert!(r.image.opaque && b1.image.opaque);
        assert_ne!(r.image.id, b1.image.id);
        assert_eq!(b1.image.id, b2.image.id);
        assert_eq!(b1.image.id, b3.image.id);
    }

    #[test]
    fn cancelling_one_colliding_job_leaves_the_other_intact() {
        let loader = ImageLoader::with_config(1, Duration::from_millis(200));
        let blocker = Arc::new((Mutex::new(false), Condvar::new()));
        let blocker_worker = Arc::clone(&blocker);

        let (started_tx, started_rx) = mpsc::channel();
        loader.load_bytes(
            solid_png(0, 0, 0),
            None,
            DecodeLimits::default(),
            move |_| {
                let _ = started_tx.send(());
                let (lock, cvar) = &*blocker_worker;
                let mut ready = lock.lock().unwrap();
                while !*ready {
                    ready = cvar.wait(ready).unwrap();
                }
            },
        );
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        let forced_key = ImageKey::hash(0x1234_5678, None);
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancelled_cb = Arc::clone(&cancelled);
        let opts_a = loader.make_options(None, DecodeLimits::default());
        let h_a = loader.enqueue(
            forced_key.clone(),
            Source::Bytes(solid_png(255, 0, 0)),
            opts_a,
            None,
            Box::new(move |_| cancelled_cb.store(true, Ordering::Release)),
        );
        h_a.cancel();

        let (tx, rx) = mpsc::channel();
        let opts_b = loader.make_options(None, DecodeLimits::default());
        loader.enqueue(
            forced_key,
            Source::Bytes(solid_png(0, 255, 0)),
            opts_b,
            None,
            Box::new(move |res| tx.send(res.unwrap()).unwrap()),
        );

        {
            let (lock, cvar) = &*blocker;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }

        let green = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(green.image.pixels[0], 0xFF00_FF00);
        assert!(!cancelled.load(Ordering::Acquire));
    }
}
