//! Media Foundation playback without a window or audible output.

#![cfg(windows)]

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use mara_reactive::{Clock, Runtime, Scope};
use mara_scene::VideoPixels;
use mara_video::{MediaInput, PlaybackState, VideoPlayer};

fn until(mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        Runtime::poll_tasks();
        Runtime::flush();
        if check() {
            return true;
        }
        thread::sleep(Duration::from_millis(1));
    }
    false
}

#[test]
fn opens_plays_and_seeks() {
    let Some(dir) = std::env::var_os("MARA_VIDEO_TEST_MEDIA").map(PathBuf::from) else {
        assert!(std::env::var_os("MARA_VIDEO_REQUIRE_MF").is_none());
        eprintln!("skipped: set MARA_VIDEO_TEST_MEDIA to the generated clips");
        return;
    };
    let scope = Scope::new_root();
    scope.provide_context(Clock::new(Instant::now));
    let player = VideoPlayer::new(scope);
    player.set_muted(true);
    let source = player.source();
    let watch = source.watch(|| {});
    watch.set_visible(true);
    player
        .open(MediaInput::path(dir.join("h264_aac.mp4")))
        .expect("queue open");
    assert!(
        until(|| source.latest().is_some()),
        "{:?}",
        player.error().get_untracked()
    );
    let first = source.latest().expect("preroll").1;
    assert_eq!(player.state().get_untracked(), PlaybackState::Ready);
    assert!(matches!(first.pixels(), VideoPixels::Nv12 { .. }));
    let revision = source.revision();
    player.play();
    assert!(
        until(|| source.revision() > revision + 3),
        "{:?}",
        player.error().get_untracked()
    );
    player.pause();
    let revision = source.revision();
    player.seek(Duration::from_millis(1500));
    assert!(
        until(|| source.latest().is_some_and(|(new, frame)| new > revision
            && frame
                .timestamp()
                .is_some_and(|pts| pts >= Duration::from_millis(1450)))),
        "{:?}",
        player.error().get_untracked()
    );
    player.close();
    scope.dispose();
}
