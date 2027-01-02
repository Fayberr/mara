use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mara_reactive::{Clock, Runtime};
use mara_scene::{VideoFrame, VideoPlane};

use super::*;
use crate::backend::{BackendEvent, BackendMeta, ClockSource, EventSender, SeekRequest};

#[derive(Clone, Debug, Default)]
struct FakeClock {
    now: Rc<Cell<Duration>>,
    origin: Option<Instant>,
    ui_clock: Option<Clock>,
}

impl FakeClock {
    fn new(cx: Scope) -> Self {
        let now = Rc::new(Cell::new(Duration::ZERO));
        let origin = Instant::now();
        let n = now.clone();
        let ui_clock = Clock::new(move || origin + n.get());
        cx.provide_context(ui_clock.clone());
        Self {
            now,
            origin: Some(origin),
            ui_clock: Some(ui_clock),
        }
    }

    fn advance(&self, delta: Duration) {
        self.now.set(self.now.get() + delta);
        if let (Some(origin), Some(ui_clock)) = (self.origin, self.ui_clock.as_ref()) {
            ui_clock.run_due(origin + self.now.get());
        }
    }

    fn step_by(&self, total: Duration, step: Duration) {
        let mut left = total;
        while !left.is_zero() {
            let d = left.min(step);
            left -= d;
            self.advance(d);
            drain();
        }
    }
}

impl ClockSource for FakeClock {
    fn now(&self) -> Duration {
        self.now.get()
    }
}

/// Drives all reactive tasks and flushes effects on the UI thread.
fn drain() {
    Runtime::poll_tasks();
    Runtime::flush();
}

#[derive(Debug, Default)]
struct SharedBackend {
    current_gen: AtomicU64,
    closed: AtomicBool,
    events: std::sync::Mutex<Option<EventSender>>,
}

impl SharedBackend {
    fn send(&self, event: BackendEvent) -> bool {
        let sender = self
            .events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        sender.is_some_and(|tx| tx.send(event))
    }

    fn current_gen(&self) -> u64 {
        self.current_gen.load(Ordering::SeqCst)
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Default)]
struct FakeState {
    opened: Vec<(MediaInput, u64)>,
    seeks: Vec<SeekRequest>,
    stops: Vec<u64>,
    play_calls: usize,
    pause_calls: usize,
    close_calls: usize,
    volume: f32,
    muted: bool,
    speed: f32,
    open_err: Option<PlaybackError>,
    play_err: Option<PlaybackError>,
    seek_err: Option<PlaybackError>,
}

#[derive(Clone, Debug)]
struct FakeBackend {
    state: Rc<RefCell<FakeState>>,
    shared: Arc<SharedBackend>,
}

impl FakeBackend {
    fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(FakeState {
                volume: 1.0,
                speed: 1.0,
                ..FakeState::default()
            })),
            shared: Arc::new(SharedBackend::default()),
        }
    }

    fn state(&self) -> std::cell::Ref<'_, FakeState> {
        self.state.borrow()
    }

    fn current_gen(&self) -> u64 {
        self.shared.current_gen()
    }

    fn send_on_thread(&self, events: Vec<BackendEvent>) {
        let shared = self.shared.clone();
        thread::spawn(move || {
            for ev in events {
                shared.send(ev);
            }
        })
        .join()
        .expect("worker thread");
        drain();
    }

    fn set_open_err(&self, err: PlaybackError) {
        self.state.borrow_mut().open_err = Some(err);
    }

    fn set_play_err(&self, err: PlaybackError) {
        self.state.borrow_mut().play_err = Some(err);
    }

    fn set_seek_err(&self, err: PlaybackError) {
        self.state.borrow_mut().seek_err = Some(err);
    }
}

impl PlaybackBackend for FakeBackend {
    fn open(
        &mut self,
        input: &MediaInput,
        generation: u64,
        _source: VideoSource,
        events: EventSender,
    ) -> Result<(), PlaybackError> {
        self.state
            .borrow_mut()
            .opened
            .push((input.clone(), generation));
        if let Some(err) = self.state.borrow().open_err.clone() {
            return Err(err);
        }
        self.shared.current_gen.store(generation, Ordering::SeqCst);
        *self.shared.events.lock().unwrap_or_else(|e| e.into_inner()) = Some(events);
        Ok(())
    }

    fn play(&mut self) -> Result<(), PlaybackError> {
        let mut s = self.state.borrow_mut();
        s.play_calls += 1;
        if let Some(err) = s.play_err.clone() {
            return Err(err);
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), PlaybackError> {
        self.state.borrow_mut().pause_calls += 1;
        Ok(())
    }

    fn stop(&mut self, generation: u64) {
        self.state.borrow_mut().stops.push(generation);
        self.shared.current_gen.store(generation, Ordering::SeqCst);
    }

    fn seek(&mut self, request: SeekRequest) -> Result<(), PlaybackError> {
        let mut s = self.state.borrow_mut();
        s.seeks.push(request);
        if let Some(err) = s.seek_err.clone() {
            return Err(err);
        }
        self.shared
            .current_gen
            .store(request.generation, Ordering::SeqCst);
        Ok(())
    }

    fn set_volume(&mut self, volume: f32) {
        self.state.borrow_mut().volume = volume;
    }

    fn set_muted(&mut self, muted: bool) {
        self.state.borrow_mut().muted = muted;
    }

    fn set_speed(&mut self, speed: f32) {
        self.state.borrow_mut().speed = speed;
    }

    fn close(&mut self) {
        self.state.borrow_mut().close_calls += 1;
        self.shared.closed.store(true, Ordering::SeqCst);
    }
}

fn solid_frame(tag: u8) -> VideoFrame {
    VideoFrame::bgra(2, 2, VideoPlane::new(vec![tag; 16], 8)).expect("valid frame")
}

fn first_pixel(player: &VideoPlayer) -> Option<u8> {
    let (_, frame) = player.source().latest()?;
    match frame.pixels() {
        mara_scene::VideoPixels::Bgra { data } => data.bytes().first().copied(),
        _ => None,
    }
}

fn setup(
    cx: Scope,
) -> (
    VideoPlayer,
    FakeBackend,
    FakeClock,
    Arc<mara_scene::VideoWatch>,
) {
    let backend = FakeBackend::new();
    let clock = FakeClock::new(cx);
    let player =
        VideoPlayer::new_with_backend(cx, Box::new(backend.clone()), Box::new(clock.clone()));
    let watch = player.source().watch(|| {});
    watch.set_visible(true);
    (player, backend, clock, watch)
}

fn open_ready(player: &VideoPlayer, backend: &FakeBackend, duration_ms: u64, has_audio: bool) {
    player.open(MediaInput::path("clip.mp4")).expect("open");
    drain();
    assert_eq!(player.state().get_untracked(), PlaybackState::Loading);
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Ready {
        generation: g,
        meta: BackendMeta {
            duration: Some(Duration::from_millis(duration_ms)),
            video_size: Some((1280, 720)),
            has_audio,
        },
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Ready);
    assert_eq!(
        player.duration().get_untracked(),
        Some(Duration::from_millis(duration_ms))
    );
    assert_eq!(player.video_size().get_untracked(), Some((1280, 720)));
    assert_eq!(player.has_audio().get_untracked(), has_audio);
}

#[test]
fn idle_player_has_no_backend() {
    let cx = Scope::new_root();
    let player = VideoPlayer::new(cx);
    assert_eq!(player.state().get_untracked(), PlaybackState::Idle);
    assert_eq!(player.position().get_untracked(), Duration::ZERO);
    assert_eq!(player.duration().get_untracked(), None);
    assert!(!player.ended().get_untracked());
    assert!(!player.buffering().get_untracked());
    assert_eq!(player.error().get_untracked(), None);
    assert!(!player.strict_licenses());
    player.set_strict_licenses(true).expect("before open");
    assert!(player.strict_licenses());

    #[cfg(not(target_os = "linux"))]
    {
        let err = player.open(MediaInput::path("clip.mp4")).unwrap_err();
        assert!(matches!(err, PlaybackError::Unsupported { .. }), "{err:?}");
        assert_eq!(player.state().get_untracked(), PlaybackState::Error);
        assert_eq!(player.error().get_untracked(), Some(err));
    }
    cx.dispose();
}

#[test]
fn effects_calling_every_player_method_do_not_panic() {
    // Call every control method inside reactive effects triggered by state/error.
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    let state = player.state();
    let error = player.error();
    let p = player.clone();
    let calls = Rc::new(Cell::new(0usize));
    let c = calls.clone();
    cx.effect(move || {
        let s = state.get();
        let _ = error.get();
        if s == PlaybackState::Ready && c.get() == 0 {
            c.set(1);
            p.play();
            p.pause();
            p.toggle_play();
            p.seek(Duration::from_millis(100));
            p.set_volume(0.5);
            p.set_muted(true);
            p.set_looping(true);
            p.set_speed(1.5);
            p.stop();
        } else if s == PlaybackState::Error {
            p.close();
        }
    });
    drain();
    open_ready(&player, &backend, 5_000, false);
    assert_eq!(calls.get(), 1);
    backend.send_on_thread(vec![BackendEvent::Error {
        generation: backend.current_gen(),
        error: PlaybackError::DecodeFailed {
            detail: "boom".into(),
        },
    }]);
    assert!(player.is_closed());
    cx.dispose();

    // Dropping the last handle from inside an effect must not panic.
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    backend.set_open_err(PlaybackError::OpenFailed {
        detail: "boom".into(),
    });
    let slot = Rc::new(RefCell::new(Some(player.clone())));
    let state = player.state();
    let s = slot.clone();
    cx.effect(move || {
        if state.get() == PlaybackState::Error {
            let _ = s.borrow_mut().take();
        }
    });
    drain();
    let _ = player.open(MediaInput::path("x.mp4"));
    drop(player);
    assert!(slot.borrow().is_none());
    cx.dispose();

    // Disposing the owning scope from inside an effect must not panic.
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    backend.set_open_err(PlaybackError::OpenFailed {
        detail: "boom".into(),
    });
    let state = player.state();
    cx.effect(move || {
        if state.get() == PlaybackState::Error {
            cx.dispose();
        }
    });
    drain();
    let _ = player.open(MediaInput::path("x.mp4"));
    assert!(player.is_closed());
    assert!(!cx.is_alive());
}

#[test]
fn real_thread_delivers_events_and_coalesces_wakeups() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = wakes.clone();
    Runtime::set_waker(Arc::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    }));

    let cx = Scope::new_root();
    let (player, backend, clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);
    player.play();
    drain();

    wakes.store(0, Ordering::SeqCst);
    let shared = backend.shared.clone();
    let g = backend.current_gen();
    thread::spawn(move || {
        for i in 0..20 {
            shared.send(BackendEvent::Frame {
                generation: g,
                pts: Duration::from_millis(i * 16),
                frame: solid_frame(i as u8 + 1),
            });
        }
    })
    .join()
    .expect("worker");
    // Twenty frames queued before the UI drained must coalesce to one wakeup.
    assert_eq!(wakes.load(Ordering::SeqCst), 1);

    let pos_updates = Rc::new(Cell::new(0usize));
    let pc = pos_updates.clone();
    let pos = player.position();
    cx.effect(move || {
        let _ = pos.get();
        pc.set(pc.get() + 1);
    });
    drain();
    let before = pos_updates.get();
    // Sending frames alone must not trigger position signal writes.
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::from_millis(400),
        frame: solid_frame(99),
    }]);
    assert_eq!(pos_updates.get(), before);
    assert_eq!(first_pixel(&player), Some(99));

    // Position updates only on the 100 ms ticker while playing and visible.
    clock.step_by(Duration::from_millis(250), Duration::from_millis(50));
    assert!(pos_updates.get() > before);
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(200)
    );
    clock.step_by(Duration::from_millis(50), Duration::from_millis(50));
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(300)
    );
    cx.dispose();
}

#[test]
fn seek_during_seek_coalesces_and_drops_old_generation_events() {
    let cx = Scope::new_root();
    let (player, backend, clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);

    player.play();
    let old_gen = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: old_gen,
        pts: Duration::ZERO,
        frame: solid_frame(10),
    }]);
    assert_eq!(first_pixel(&player), Some(10));

    // Issue three seeks before the first completes.
    player.seek(Duration::from_millis(2_000));
    let first_seek = backend.state().seeks[0];
    assert_ne!(first_seek.generation, old_gen);
    player.seek(Duration::from_millis(4_000));
    player.seek(Duration::from_millis(6_000));
    assert_eq!(backend.state().seeks.len(), 1);

    // Pictures from before the seeks are refused. The one of the running seek
    // is shown although newer seeks wait.
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: old_gen,
        pts: Duration::from_millis(100),
        frame: solid_frame(22),
    }]);
    backend.send_on_thread(vec![
        BackendEvent::Frame {
            generation: first_seek.generation,
            pts: Duration::from_millis(2_000),
            frame: solid_frame(33),
        },
        BackendEvent::Clock {
            generation: old_gen,
            position: Duration::from_millis(50),
        },
        BackendEvent::Buffering {
            generation: old_gen,
            active: true,
        },
        BackendEvent::AudioUnavailable {
            generation: old_gen,
            detail: "stale".into(),
        },
        BackendEvent::Error {
            generation: old_gen,
            error: PlaybackError::DecodeFailed {
                detail: "stale".into(),
            },
        },
        BackendEvent::EndOfStream {
            generation: old_gen,
        },
    ]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Playing);
    assert_eq!(player.error().get_untracked(), None);
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(6_000)
    );
    assert_eq!(first_pixel(&player), Some(33));
    assert_eq!(player.stale_dropped(), 1);

    // Completing the first seek dispatches only the latest coalesced target.
    backend.send_on_thread(vec![BackendEvent::SeekComplete {
        generation: first_seek.generation,
        position: Duration::from_millis(2_000),
    }]);
    assert_eq!(backend.state().seeks.len(), 2);
    let latest_seek = backend.state().seeks[1];
    assert_eq!(latest_seek.target, Duration::from_millis(6_000));

    backend.send_on_thread(vec![
        BackendEvent::SeekComplete {
            generation: latest_seek.generation,
            position: Duration::from_millis(6_000),
        },
        BackendEvent::Frame {
            generation: latest_seek.generation,
            pts: Duration::from_millis(6_000),
            frame: solid_frame(99),
        },
    ]);
    assert_eq!(first_pixel(&player), Some(99));
    clock.step_by(Duration::from_millis(500), Duration::from_millis(100));
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(6_500)
    );
    cx.dispose();
}

#[test]
fn opening_second_file_ignores_events_from_first() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);

    player
        .open(MediaInput::path("first.mp4"))
        .expect("open first");
    drain();
    let first_gen = backend.current_gen();
    let first_events = backend
        .shared
        .events
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .expect("events");

    player
        .open(MediaInput::path("second.mp4"))
        .expect("open second");
    drain();
    let second_gen = backend.current_gen();
    assert!(second_gen > first_gen);

    // First session's channel was closed and its generation is outdated.
    assert!(!first_events.send(BackendEvent::Ready {
        generation: first_gen,
        meta: BackendMeta {
            duration: Some(Duration::from_secs(1)),
            ..BackendMeta::default()
        },
    }));
    drain();
    assert_eq!(player.state().get_untracked(), PlaybackState::Loading);

    // Even sent through the new sender, old generation events are refused.
    backend.send_on_thread(vec![
        BackendEvent::Ready {
            generation: first_gen,
            meta: BackendMeta {
                duration: Some(Duration::from_secs(1)),
                ..BackendMeta::default()
            },
        },
        BackendEvent::Ready {
            generation: second_gen,
            meta: BackendMeta {
                duration: Some(Duration::from_secs(9)),
                video_size: Some((800, 600)),
                has_audio: true,
            },
        },
    ]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Ready);
    assert_eq!(
        player.duration().get_untracked(),
        Some(Duration::from_secs(9))
    );
    cx.dispose();
}

#[test]
fn clock_advances_between_clock_events_and_while_muted() {
    let cx = Scope::new_root();
    let (player, backend, clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, true);
    player.play();
    player.set_speed(2.0);
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Clock {
        generation: g,
        position: Duration::from_millis(1_000),
    }]);
    clock.step_by(Duration::from_millis(300), Duration::from_millis(100));
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(1_600)
    );

    // Backend clock continues to anchor position while muted.
    player.set_muted(true);
    backend.send_on_thread(vec![BackendEvent::Clock {
        generation: g,
        position: Duration::from_millis(3_000),
    }]);
    clock.step_by(Duration::from_millis(200), Duration::from_millis(100));
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(3_400)
    );
    cx.dispose();
}

#[test]
fn intents_while_loading_are_remembered() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    player.open(MediaInput::path("clip.mp4")).expect("open");
    drain();
    player.play();
    player.seek(Duration::from_millis(2_000));
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Ready {
        generation: g,
        meta: BackendMeta {
            duration: Some(Duration::from_millis(10_000)),
            video_size: Some((640, 360)),
            has_audio: true,
        },
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Playing);
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(2_000)
    );
    assert_eq!(backend.state().play_calls, 1);
    assert_eq!(backend.state().seeks.len(), 1);
    assert_eq!(
        backend.state().seeks[0].target,
        Duration::from_millis(2_000)
    );

    // toggle_play and pause while loading update intent.
    player.open(MediaInput::path("clip2.mp4")).expect("open2");
    drain();
    player.toggle_play();
    player.pause();
    let g2 = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Ready {
        generation: g2,
        meta: BackendMeta {
            duration: Some(Duration::from_millis(5_000)),
            ..BackendMeta::default()
        },
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Ready);
    cx.dispose();
}

#[test]
fn buffering_transitions_and_toggle_play() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);

    // toggle_play while buffering pauses and stays paused after buffering ends.
    player.play();
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Buffering {
        generation: g,
        active: true,
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Buffering);
    assert!(player.buffering().get_untracked());
    player.toggle_play();
    assert_eq!(player.state().get_untracked(), PlaybackState::Paused);
    backend.send_on_thread(vec![BackendEvent::Buffering {
        generation: g,
        active: false,
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Paused);

    // Buffering starting while paused followed by play resumes when done.
    backend.send_on_thread(vec![BackendEvent::Buffering {
        generation: g,
        active: true,
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Buffering);
    player.play();
    backend.send_on_thread(vec![BackendEvent::Buffering {
        generation: g,
        active: false,
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Playing);
    cx.dispose();
}

#[test]
fn hidden_keeps_audio_and_first_frame_with_zero_position_wakeups() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = wakes.clone();
    Runtime::set_waker(Arc::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    }));

    let cx = Scope::new_root();
    let (player, backend, clock, watch) = setup(cx);
    watch.set_visible(false);
    open_ready(&player, &backend, 5_000, true);
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::ZERO,
        frame: solid_frame(88),
    }]);
    // First frame arriving while hidden is preserved.
    assert_eq!(first_pixel(&player), Some(88));

    // Playing while visible first establishes that a video element exists.
    watch.set_visible(true);
    player.play();
    drain();
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::ZERO,
        frame: solid_frame(88),
    }]);
    assert_eq!(first_pixel(&player), Some(88));

    // Once hidden, the next tick disposes `tick_scope` so subsequent ticks
    // produce zero wakeups while audio continues.
    watch.set_visible(false);
    let pause_before = backend.state().pause_calls;
    clock.step_by(Duration::from_millis(100), Duration::from_millis(100));
    let pos_at_hide = player.position().get_untracked();
    wakes.store(0, Ordering::SeqCst);
    clock.step_by(Duration::from_millis(500), Duration::from_millis(100));
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert_eq!(backend.state().pause_calls, pause_before);
    assert_eq!(player.position().get_untracked(), pos_at_hide);

    // Becoming visible and receiving a frame restarts the ticker and catches up.
    watch.set_visible(true);
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::from_millis(600),
        frame: solid_frame(89),
    }]);
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(600)
    );
    player.pause();
    drain();
    wakes.store(0, Ordering::SeqCst);
    clock.step_by(Duration::from_millis(500), Duration::from_millis(100));
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(600)
    );
    player.play();
    drain();

    // EOS and looping still work while hidden.
    watch.set_visible(false);
    drain();
    player.set_looping(true);
    backend.send_on_thread(vec![BackendEvent::EndOfStream { generation: g }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Playing);
    assert_eq!(player.position().get_untracked(), Duration::ZERO);
    let loop_gen = backend.current_gen();
    assert_ne!(loop_gen, g);
    player.set_looping(false);
    backend.send_on_thread(vec![
        BackendEvent::SeekComplete {
            generation: loop_gen,
            position: Duration::ZERO,
        },
        BackendEvent::EndOfStream {
            generation: loop_gen,
        },
    ]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Ended);
    assert!(player.ended().get_untracked());
    cx.dispose();
}

#[test]
fn no_watcher_advances_position_and_paused_seek_shows_frame() {
    let cx = Scope::new_root();
    let backend = FakeBackend::new();
    let clock = FakeClock::new(cx);
    let player =
        VideoPlayer::new_with_backend(cx, Box::new(backend.clone()), Box::new(clock.clone()));
    player.open(MediaInput::path("song.mp3")).expect("open");
    assert!(player.set_strict_licenses(true).is_err());
    drain();
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Ready {
        generation: g,
        meta: BackendMeta {
            duration: Some(Duration::from_secs(60)),
            video_size: None,
            has_audio: true,
        },
    }]);
    player.play();
    drain();
    clock.step_by(Duration::from_millis(400), Duration::from_millis(100));
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(400)
    );

    // Seeking while paused accepts a preroll frame tagged with the in-flight seek generation.
    player.pause();
    player.seek(Duration::from_secs(10));
    let sg = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: sg,
        pts: Duration::from_secs(10),
        frame: solid_frame(73),
    }]);
    assert_eq!(first_pixel(&player), Some(73));
    cx.dispose();
}

#[test]
fn joined_seeks_while_paused_show_every_picture_that_arrives() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);
    let finish = |tag, ms| {
        let generation = backend.current_gen();
        let at = Duration::from_millis(ms);
        backend.send_on_thread(vec![
            BackendEvent::Frame {
                generation,
                pts: at,
                frame: solid_frame(tag),
            },
            BackendEvent::SeekComplete {
                generation,
                position: at,
            },
        ]);
    };
    // Dragged backwards: the second picture is older than the first.
    player.seek(Duration::from_millis(5_000));
    player.seek(Duration::from_millis(4_500));
    finish(1, 5_000);
    assert_eq!(first_pixel(&player), Some(1));
    finish(2, 4_500);
    assert_eq!(first_pixel(&player), Some(2));
    assert_eq!(player.source().stats().late, 0);
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(4_500)
    );
    cx.dispose();
}

#[test]
fn news_of_a_running_seek_count_while_a_newer_one_waits() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);
    player.seek(Duration::from_millis(5_000));
    let generation = backend.current_gen();
    player.seek(Duration::from_millis(4_500));
    let detail = "no sound".to_owned();
    backend.send_on_thread(vec![BackendEvent::AudioUnavailable { generation, detail }]);
    assert!(player.error().get_untracked().is_some());
    assert_ne!(player.state().get_untracked(), PlaybackState::Error);
    // Nothing follows an error, so the newer seek would wait for ever.
    let error = PlaybackError::DecodeFailed {
        detail: "broken".to_owned(),
    };
    backend.send_on_thread(vec![BackendEvent::Error { generation, error }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Error);
    cx.dispose();
}

#[test]
fn a_music_file_is_not_hidden_by_the_video_before_it() {
    let cx = Scope::new_root();
    let (player, backend, clock, watch) = setup(cx);
    open_ready(&player, &backend, 10_000, true);
    player.play();
    let generation = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation,
        pts: Duration::ZERO,
        frame: solid_frame(1),
    }]);
    open_ready(&player, &backend, 10_000, true);
    player.play();
    // Its element shows nothing and then goes away, and no picture will come.
    clock.step_by(Duration::from_millis(300), Duration::from_millis(100));
    watch.set_visible(false);
    clock.step_by(Duration::from_millis(300), Duration::from_millis(100));
    assert_eq!(
        player.position().get_untracked(),
        Duration::from_millis(600)
    );
    cx.dispose();
}

#[test]
fn size_and_streams_are_reported_when_known() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    player.open(MediaInput::path("live")).expect("open");
    let generation = backend.current_gen();
    let size = |size| BackendEvent::VideoSize { generation, size };
    // The first picture is decoded before the backend is ready.
    backend.send_on_thread(vec![
        size((640, 360)),
        BackendEvent::Ready {
            generation,
            meta: BackendMeta::default(),
        },
    ]);
    assert_eq!(player.video_size().get_untracked(), Some((640, 360)));
    assert!(!player.has_audio().get_untracked());
    backend.send_on_thread(vec![
        size((1280, 720)),
        BackendEvent::Streams {
            generation,
            duration: Some(Duration::from_secs(5)),
            has_audio: true,
        },
    ]);
    assert_eq!(player.video_size().get_untracked(), Some((1280, 720)));
    assert_eq!(
        player.duration().get_untracked(),
        Some(Duration::from_secs(5))
    );
    assert!(player.has_audio().get_untracked());
    cx.dispose();
}

#[test]
fn late_frames_drop_but_never_starve_and_early_frames_pass_through() {
    let cx = Scope::new_root();
    let (player, backend, clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);
    player.play();
    let g = backend.current_gen();

    // Advance to 1000 ms, then feed frames that are always >40 ms late.
    clock.step_by(Duration::from_millis(1_000), Duration::from_millis(100));
    // Establish a recent shown frame so subsequent late frames are initially dropped.
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::from_millis(1_000),
        frame: solid_frame(1),
    }]);
    assert_eq!(first_pixel(&player), Some(1));

    // Within 250 ms, late frames drop.
    clock.advance(Duration::from_millis(50));
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::from_millis(900),
        frame: solid_frame(2),
    }]);
    assert_eq!(player.late_dropped(), 1);
    assert_eq!(first_pixel(&player), Some(1));

    // After >=250 ms without a shown frame, one late frame is forced through.
    clock.advance(Duration::from_millis(250));
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::from_millis(1_100),
        frame: solid_frame(3),
    }]);
    assert_eq!(first_pixel(&player), Some(3));

    // Early frame passes straight through (backend paces delivery).
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::from_millis(5_000),
        frame: solid_frame(4),
    }]);
    assert_eq!(first_pixel(&player), Some(4));
    cx.dispose();
}

#[test]
fn state_table_stop_and_error_transitions() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);

    // Idle -> stop -> Idle
    player.stop();
    assert_eq!(player.state().get_untracked(), PlaybackState::Idle);

    // Loading -> stop -> Idle
    player.open(MediaInput::path("clip.mp4")).expect("open");
    drain();
    player.stop();
    assert_eq!(player.state().get_untracked(), PlaybackState::Idle);

    // Error -> stop -> Idle
    player.open(MediaInput::path("clip.mp4")).expect("open");
    drain();
    backend.send_on_thread(vec![BackendEvent::Error {
        generation: backend.current_gen(),
        error: PlaybackError::OpenFailed {
            detail: "bad".into(),
        },
    }]);
    assert_eq!(player.state().get_untracked(), PlaybackState::Error);
    player.stop();
    assert_eq!(player.state().get_untracked(), PlaybackState::Idle);

    // Ready / Playing / Paused / Buffering / Ended -> stop -> Ready at 0.
    open_ready(&player, &backend, 5_000, false);
    player.play();
    player.stop();
    assert_eq!(player.state().get_untracked(), PlaybackState::Ready);
    assert_eq!(player.position().get_untracked(), Duration::ZERO);
    assert!(player.source().latest().is_none());

    // Open, play, and seek errors move cleanly to Error.
    let (p2, b2, _, _) = setup(cx);
    b2.set_open_err(PlaybackError::OpenFailed {
        detail: "missing".into(),
    });
    assert!(p2.open(MediaInput::path("missing.mp4")).is_err());
    assert_eq!(p2.state().get_untracked(), PlaybackState::Error);

    let (p3, b3, _, _) = setup(cx);
    open_ready(&p3, &b3, 1_000, false);
    b3.set_play_err(PlaybackError::DecodeFailed {
        detail: "fail".into(),
    });
    p3.play();
    assert_eq!(p3.state().get_untracked(), PlaybackState::Error);

    let (p4, b4, _, _) = setup(cx);
    open_ready(&p4, &b4, 1_000, false);
    b4.set_seek_err(PlaybackError::InvalidSeek {
        target: Duration::from_secs(99),
    });
    p4.seek(Duration::from_millis(500));
    assert_eq!(p4.state().get_untracked(), PlaybackState::Error);
    cx.dispose();
}

#[test]
fn close_does_not_block_on_stalled_worker_and_blocks_late_events() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    let source = player.source();
    open_ready(&player, &backend, 10_000, false);
    player.play();
    let g = backend.current_gen();
    let shared = backend.shared.clone();
    let finished = Arc::new(AtomicBool::new(false));
    let f = finished.clone();

    // Worker sleeps after close, then tries to push a frame and error.
    let worker = thread::spawn(move || {
        while !shared.is_closed() {
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(300));
        shared.send(BackendEvent::Frame {
            generation: g,
            pts: Duration::from_millis(100),
            frame: solid_frame(77),
        });
        shared.send(BackendEvent::Error {
            generation: g,
            error: PlaybackError::DecodeFailed {
                detail: "after close".into(),
            },
        });
        f.store(true, Ordering::SeqCst);
    });

    let start = Instant::now();
    player.close();
    assert!(
        start.elapsed() < Duration::from_millis(100),
        "close() must not block waiting for the worker thread"
    );
    assert!(player.is_closed());
    assert!(source.latest().is_none());

    worker.join().expect("stalled worker exits cleanly");
    drain();
    assert!(finished.load(Ordering::SeqCst));
    assert!(source.latest().is_none());
    assert_eq!(player.error().get_untracked(), None);
    cx.dispose();
}

#[test]
fn scope_disposal_and_drop_close_backend_once() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);
    player.play();
    drop(player);
    assert_eq!(backend.state().close_calls, 1);
    cx.dispose();

    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    let survivor = player.clone();
    open_ready(&player, &backend, 10_000, false);
    player.play();
    cx.dispose();
    assert!(survivor.is_closed());
    assert_eq!(backend.state().close_calls, 1);
    assert_eq!(
        survivor.open(MediaInput::path("again.mp4")),
        Err(PlaybackError::Closed)
    );
    drop(survivor);
    assert_eq!(backend.state().close_calls, 1);
}

#[test]
fn frame_and_eos_delivered_together_preserve_order() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 800, false);
    player.set_looping(true);
    player.play();
    let g = backend.current_gen();

    // Last frame and EOS arrive in one batch: frame must push BEFORE rewind.
    backend.send_on_thread(vec![
        BackendEvent::Frame {
            generation: g,
            pts: Duration::from_millis(700),
            frame: solid_frame(55),
        },
        BackendEvent::EndOfStream { generation: g },
    ]);
    assert_eq!(first_pixel(&player), Some(55));
    let loop_gen = backend.current_gen();
    assert_ne!(loop_gen, g);
    backend.send_on_thread(vec![
        BackendEvent::SeekComplete {
            generation: loop_gen,
            position: Duration::ZERO,
        },
        BackendEvent::Frame {
            generation: loop_gen,
            pts: Duration::from_millis(16),
            frame: solid_frame(66),
        },
    ]);
    // Because rewind ran after pts=700ms, the short clip accepts pts=16ms.
    assert_eq!(first_pixel(&player), Some(66));
    cx.dispose();
}

#[test]
fn failed_open_clears_previous_media_state() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, true);
    let g = backend.current_gen();
    backend.send_on_thread(vec![BackendEvent::Frame {
        generation: g,
        pts: Duration::ZERO,
        frame: solid_frame(42),
    }]);
    assert_eq!(first_pixel(&player), Some(42));

    backend.set_open_err(PlaybackError::OpenFailed {
        detail: "corrupt".into(),
    });
    assert!(player.open(MediaInput::path("bad.mp4")).is_err());
    assert_eq!(player.state().get_untracked(), PlaybackState::Error);
    assert!(player.source().latest().is_none());
    assert_eq!(player.duration().get_untracked(), None);
    assert_eq!(player.video_size().get_untracked(), None);
    assert!(!player.has_audio().get_untracked());
    assert_eq!(player.position().get_untracked(), Duration::ZERO);
    cx.dispose();
}

#[test]
fn command_error_does_not_clobber_newly_opened_file() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 10_000, false);

    // Effect reacts to Playing by opening a second file while play() fails for file 1.
    backend.set_play_err(PlaybackError::DecodeFailed {
        detail: "file 1 failed".into(),
    });
    let switched = Rc::new(Cell::new(false));
    let sw = switched.clone();
    let state = player.state();
    let p = player.clone();
    cx.effect(move || {
        if state.get() == PlaybackState::Playing && !sw.get() {
            sw.set(true);
            let _ = p.open(MediaInput::path("second.mp4"));
        }
    });
    drain();
    player.play();
    assert!(switched.get());
    assert_eq!(player.state().get_untracked(), PlaybackState::Loading);
    assert_eq!(player.error().get_untracked(), None);
    cx.dispose();
}

#[test]
fn thousand_frames_while_ui_idle_keep_at_most_one_alive() {
    let cx = Scope::new_root();
    let (player, backend, _clock, _watch) = setup(cx);
    open_ready(&player, &backend, 60_000, false);
    player.play();
    let g = backend.current_gen();

    let alive = Arc::new(AtomicUsize::new(0));
    struct Tracked(Arc<AtomicUsize>, [u8; 16]);
    impl Drop for Tracked {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    impl AsRef<[u8]> for Tracked {
        fn as_ref(&self) -> &[u8] {
            &self.1
        }
    }

    let shared = backend.shared.clone();
    let counter = alive.clone();
    thread::spawn(move || {
        for i in 0..1_000u64 {
            counter.fetch_add(1, Ordering::SeqCst);
            let plane = VideoPlane::new(Tracked(counter.clone(), [i as u8; 16]), 8);
            let frame = VideoFrame::bgra(2, 2, plane).expect("valid");
            shared.send(BackendEvent::Frame {
                generation: g,
                pts: Duration::from_millis(i * 16),
                frame,
            });
        }
    })
    .join()
    .expect("producer");

    // UI thread has not run yet: only the single newest waiting frame may stay alive.
    assert!(
        alive.load(Ordering::SeqCst) <= 1,
        "expected at most 1 queued frame alive, got {}",
        alive.load(Ordering::SeqCst)
    );
    drain();
    assert_eq!(first_pixel(&player), Some(999u64 as u8));
    cx.dispose();
}
