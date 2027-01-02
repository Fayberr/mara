//! Headless reactive loop and assertions shared with the portable check.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use mara_reactive::{Clock, Runtime, Scope};
use mara_scene::{VideoFrame, VideoPixels, VideoSource, VideoWatch};
use mara_video::{MediaInput, PlaybackState, VideoPlayer};

pub const WAIT: Duration = Duration::from_secs(8);

pub struct Screen {
    pub player: VideoPlayer,
    pub source: VideoSource,
    pub watch: Arc<VideoWatch>,
    clock: Clock,
    scope: Scope,
}

impl Screen {
    pub fn new() -> Self {
        let current = thread::current();
        Runtime::set_waker(Arc::new(move || current.unpark()));
        let scope = Scope::new_root();
        let clock = Clock::new(Instant::now);
        scope.provide_context(clock.clone());
        let player = VideoPlayer::new(scope);
        player.set_muted(true);
        let source = player.source();
        let watch = source.watch(|| {});
        watch.set_visible(true);
        Self {
            player,
            source,
            watch,
            clock,
            scope,
        }
    }

    pub fn open(&self, input: impl Into<MediaInput>) {
        self.player.open(input.into()).expect("queue input");
    }

    pub fn state(&self) -> PlaybackState {
        self.player.state().get_untracked()
    }

    pub fn turn(&self) {
        self.clock.run_due(Instant::now());
        Runtime::poll_tasks();
        Runtime::flush();
    }

    pub fn wait(&self, deadline: Instant) {
        let next = self
            .clock
            .next_deadline()
            .map_or(deadline, |timer| timer.min(deadline));
        thread::park_timeout(next.saturating_duration_since(Instant::now()));
    }

    pub fn until(&self, timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            self.turn();
            if check() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            self.wait(deadline);
        }
    }

    pub fn run_for(&self, duration: Duration) {
        self.until(duration, || false);
    }

    pub fn position(&self) -> Duration {
        self.player.position().get_untracked()
    }

    pub fn assert_state(&self, state: PlaybackState) {
        self.require(|| self.state() == state, &format!("expected {state:?}"));
    }

    pub fn require(&self, check: impl FnMut() -> bool, message: &str) {
        assert!(self.until(WAIT, check), "{message}: {}", self.describe());
    }

    pub fn describe(&self) -> String {
        format!(
            "state {:?}, position {:?}, error {:?}, pictures {:?}",
            self.state(),
            self.position(),
            self.player.error().get_untracked(),
            self.source.stats()
        )
    }

    pub fn picture(&self) -> Arc<VideoFrame> {
        self.require(|| self.source.latest().is_some(), "no decoded picture");
        self.source.latest().expect("decoded picture").1
    }

    pub fn clip(&self, directory: &Path, name: &str) {
        self.open(MediaInput::Path(directory.join(name)));
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.player.close();
        self.scope.dispose();
    }
}

/// Luma and chroma in the middle of the picture.
pub fn center(frame: &VideoFrame) -> [u8; 3] {
    let (width, height) = frame.size();
    let (x, y) = (width as usize / 2, height as usize / 2);
    let frame = frame.cpu_frame().expect("CPU path for this picture");
    let VideoPixels::Nv12 { y: luma, uv } = frame.pixels() else {
        panic!("expected NV12")
    };
    let chroma = y / 2 * uv.stride() + x / 2 * 2;
    let luma = luma.bytes()[y * luma.stride() + x];
    [luma, uv.bytes()[chroma], uv.bytes()[chroma + 1]]
}

pub fn color(frame: &VideoFrame) -> &'static str {
    let [y, u, v] = center(frame);
    let pixel = frame.color().fixed().pixel(y, u, v);
    match [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8] {
        [r, g, b] if r > 150 && g > 150 && b < 80 => "yellow",
        [r, g, b] if r > 100 && g < 60 && b < 60 => "red",
        [r, g, b] if g > 100 && r < 60 && b < 60 => "green",
        [r, g, b] if b > 100 && r < 60 && g < 60 => "blue",
        _ => "other",
    }
}
