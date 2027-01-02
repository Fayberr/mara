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
    assert!(
        player.has_audio().get_untracked(),
        "AAC track missing: {:?}",
        player.error().get_untracked()
    );
    if std::env::var_os("MARA_VIDEO_AUDIO_SINK").is_some_and(|sink| sink == "silent") {
        assert_eq!(player.error().get_untracked(), None, "WASAPI did not open");
    }
    assert!(matches!(
        first.cpu_frame().expect("CPU pixels").pixels(),
        VideoPixels::Nv12 { .. }
    ));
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

#[test]
fn audio_only_plays_pauses_and_ends() {
    let Some(dir) = std::env::var_os("MARA_VIDEO_TEST_MEDIA").map(PathBuf::from) else {
        return;
    };
    let clock = Clock::new(Instant::now);
    let scope = Scope::new_root();
    scope.provide_context(clock.clone());
    let player = VideoPlayer::new(scope);
    player.set_muted(true);
    player.set_speed(1.25);
    player
        .open(MediaInput::path(dir.join("audio_only.mp3")))
        .expect("queue open");
    player.play();
    assert!(
        until(|| {
            clock.run_due(Instant::now());
            player.position().get_untracked() > Duration::from_millis(350)
        }),
        "{:?}",
        player.error().get_untracked()
    );
    assert!(player.has_audio().get_untracked());
    assert!(player.source().latest().is_none());
    player.pause();
    assert!(until(
        || player.state().get_untracked() == PlaybackState::Paused
    ));
    let paused = player.position().get_untracked();
    thread::sleep(Duration::from_millis(100));
    clock.run_due(Instant::now());
    assert_eq!(player.position().get_untracked(), paused);
    player.play();
    assert!(
        until(|| player.state().get_untracked() == PlaybackState::Ended),
        "{:?}",
        player.error().get_untracked()
    );
    if std::env::var_os("MARA_VIDEO_AUDIO_SINK").is_some_and(|sink| sink == "silent") {
        assert_eq!(
            player.error().get_untracked(),
            None,
            "WASAPI did not open or stay active"
        );
    }
    player.close();
    scope.dispose();
}
