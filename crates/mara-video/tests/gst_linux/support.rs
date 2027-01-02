//! Child processes, media files and small measuring helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use mara_reactive::{Clock, Runtime, Scope};
use mara_scene::{VideoFrame, VideoPixels, VideoWatch};
use mara_video::{MediaInput, PlaybackState, VideoPlayer};

pub const WAIT: Duration = Duration::from_secs(10);
const CHILD: &str = "MARA_VIDEO_TEST_CHILD";

/// Defines a test that runs in a process of its own with the given environment.
macro_rules! gst_test {
    ($name:ident, [$($key:literal = $value:expr),*], $body:expr) => {
        #[test]
        fn $name() {
            $crate::support::isolated(
                concat!(module_path!(), "::", stringify!($name)),
                &[$(($key, $value)),*],
                $body,
            );
        }
    };
    ($name:ident, $body:expr) => {
        gst_test!($name, [], $body);
    };
}
pub(crate) use gst_test;

pub fn isolated(path: &str, env: &[(&str, &str)], body: impl FnOnce(&Path)) {
    let test = path.split_once("::").map_or(path, |(_, test)| test);
    let Some(dir) = media_dir() else { return };
    if std::env::var(CHILD).is_ok_and(|name| name == test) {
        body(&dir);
        return;
    }
    let mut child = Command::new(std::env::current_exe().expect("test binary"));
    child
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("MARA_VIDEO_AUDIO_SINK", "fakesink")
        .envs(env.iter().copied())
        .env(CHILD, test);
    let status = child.status().expect("start the test's process");
    assert!(status.success(), "{test}: {status}");
}

/// The clips, or `None` with a note when GStreamer or the clips are missing.
fn media_dir() -> Option<PathBuf> {
    // SAFETY: loads a library and releases it again.
    let found = unsafe {
        let lib = libc::dlopen(c"libgstreamer-1.0.so.0".as_ptr(), libc::RTLD_LAZY);
        !lib.is_null() && libc::dlclose(lib) == 0
    };
    let dir = std::env::var_os("MARA_VIDEO_TEST_MEDIA").map(PathBuf::from);
    let missing = match dir {
        _ if !found => "libgstreamer-1.0.so.0 cannot be loaded",
        Some(dir) if dir.join("timecode.mkv").exists() => return Some(dir),
        _ => "MARA_VIDEO_TEST_MEDIA does not name the output of scripts/make-video-test-media",
    };
    assert!(
        std::env::var_os("MARA_VIDEO_REQUIRE_GST").is_none(),
        "{missing}"
    );
    eprintln!("skipped: {missing}");
    None
}

thread_local!(static CLOCK: Clock = Clock::new(Instant::now));

/// A window's scope, whose timers run with [`turn`].
pub fn ui_scope() -> Scope {
    let cx = Scope::new_root();
    cx.provide_context(CLOCK.with(Clock::clone));
    cx
}

/// One turn of a UI thread.
pub fn turn() {
    CLOCK.with(Clock::clone).run_due(Instant::now());
    Runtime::poll_tasks();
    Runtime::flush();
}

/// Turns the UI loop until `done`, or gives up.
pub fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        turn();
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

pub fn pump_for(time: Duration) {
    pump_until(time, || false);
}

/// A player with an element's interest in its pictures.
pub struct Screen {
    pub player: VideoPlayer,
    pub watch: Arc<VideoWatch>,
    pub cx: Scope,
}

impl Screen {
    pub fn new() -> Self {
        let cx = ui_scope();
        let player = VideoPlayer::new(cx);
        let watch = player.source().watch(|| {});
        watch.set_visible(true);
        Self { player, watch, cx }
    }

    pub fn open(path: impl AsRef<Path>) -> Self {
        let screen = Self::new();
        screen
            .player
            .open(MediaInput::path(path.as_ref()))
            .expect("open");
        screen
    }

    pub fn state(&self) -> PlaybackState {
        self.player.state().get_untracked()
    }

    pub fn position(&self) -> Duration {
        self.player.position().get_untracked()
    }

    pub fn expect_state(&self, state: PlaybackState) {
        assert!(
            pump_until(WAIT, || self.state() == state),
            "waited for {state:?}: {}",
            self.describe()
        );
    }

    pub fn expect_picture(&self) -> Arc<VideoFrame> {
        assert!(
            pump_until(WAIT, || self.player.source().latest().is_some()),
            "no picture: {}",
            self.describe()
        );
        self.picture().expect("picture")
    }

    pub fn picture(&self) -> Option<Arc<VideoFrame>> {
        self.player.source().latest().map(|(_, frame)| frame)
    }

    pub fn describe(&self) -> String {
        format!(
            "state {:?}, position {:?}, error {:?}, stats {:?}",
            self.state(),
            self.position(),
            self.player.error().get_untracked(),
            self.player.source().stats()
        )
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.player.close();
        self.cx.dispose();
    }
}

/// A picture as the UI thread received it.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub at: Instant,
    pub pts: Duration,
    /// The time its pixels tell, in `timecode.mkv`.
    pub code: Duration,
}

/// Collects new pictures of `timecode.mkv` while the UI loop turns.
pub struct Recorder {
    revision: u64,
    pub shown: Vec<Shown>,
}

impl Recorder {
    pub fn new(screen: &Screen) -> Self {
        Self {
            revision: screen.player.source().revision(),
            shown: Vec::new(),
        }
    }

    /// Looks for a new picture. Call once per turn.
    pub fn look(&mut self, screen: &Screen) -> Option<Shown> {
        let (revision, frame) = screen.player.source().latest()?;
        if revision == self.revision {
            return None;
        }
        self.revision = revision;
        let shown = Shown {
            at: Instant::now(),
            pts: frame.timestamp().expect("timestamp"),
            code: time_code(&frame),
        };
        self.shown.push(shown);
        Some(shown)
    }
}

/// Luma of the middle pixel.
pub fn luma(frame: &VideoFrame) -> u8 {
    let (w, h) = frame.size();
    let (x, y) = ((w / 2) as usize, (h / 2) as usize);
    match frame.pixels() {
        VideoPixels::Nv12 { y: plane, .. } | VideoPixels::I420 { y: plane, .. } => {
            plane.bytes()[y * plane.stride() + x]
        }
        other => panic!("expected YUV pixels, got {other:?}"),
    }
}

/// The time the pixels of `timecode.mkv` tell: luma is 16 + 2 per frame.
pub fn time_code(frame: &VideoFrame) -> Duration {
    let number = u32::from(luma(frame)).saturating_sub(16).div_ceil(2);
    Duration::from_millis(40) * number
}

pub fn color_name(frame: &VideoFrame) -> &'static str {
    let (w, h) = frame.size();
    let (x, y) = ((w / 2) as usize, (h / 2) as usize);
    let yuv = |luma, u, v| {
        let px = frame.color().fixed().pixel(luma, u, v);
        [(px >> 16) as u8, (px >> 8) as u8, px as u8]
    };
    let rgb = match frame.pixels() {
        VideoPixels::Nv12 { uv, .. } => {
            let at = (y / 2) * uv.stride() + (x / 2) * 2;
            yuv(luma(frame), uv.bytes()[at], uv.bytes()[at + 1])
        }
        VideoPixels::I420 { u, v, .. } => yuv(
            luma(frame),
            u.bytes()[(y / 2) * u.stride() + x / 2],
            v.bytes()[(y / 2) * v.stride() + x / 2],
        ),
        VideoPixels::Bgra { data } => {
            let at = y * data.stride() + x * 4;
            let px = &data.bytes()[at..at + 3];
            [px[2], px[1], px[0]]
        }
        other => panic!("expected pixels in memory, got {other:?}"),
    };
    match rgb {
        [r, g, b] if r > 150 && g > 150 && b < 100 => "yellow",
        [r, g, b] if r > 100 && g < 60 && b < 60 => "red",
        [r, g, b] if g > 100 && r < 60 && b < 60 => "green",
        [r, g, b] if b > 100 && r < 60 && g < 60 => "blue",
        _ => "other",
    }
}

fn status_number(path: &Path, field: &str) -> Option<u64> {
    let text = fs::read_to_string(path).ok()?;
    let line = text.lines().find_map(|line| line.strip_prefix(field))?;
    line.split_whitespace().next()?.parse().ok()
}

pub fn process_status(field: &str) -> u64 {
    status_number(Path::new("/proc/self/status"), field).expect("field of /proc/self/status")
}

/// Memory of the process that is its own, in KB.
pub fn private_kb() -> u64 {
    let rollup = Path::new("/proc/self/smaps_rollup");
    ["Private_Clean:", "Private_Dirty:"]
        .iter()
        .filter_map(|field| status_number(rollup, field))
        .sum()
}

/// How often the threads Mara started went to sleep and woke up again.
pub fn worker_wakeups() -> u64 {
    fs::read_dir("/proc/self/task")
        .expect("threads")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = fs::read_to_string(path.join("comm")).ok()?;
            name.starts_with("mara-video")
                .then(|| status_number(&path.join("status"), "voluntary_ctxt_switches:"))?
        })
        .sum()
}
