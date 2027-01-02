//! What plays, and how the player reports it.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::time::{Duration, Instant};

use mara_scene::{VideoPixels, VideoRotation, VideoSource};
use mara_video::{MediaInput, PlaybackState, VideoPlayer};

use crate::support::{
    Recorder, Screen, WAIT, color_name, gst_test, pump_for, pump_until, turn, ui_scope,
    worker_wakeups,
};

gst_test!(colors_are_right_after_seeks, |dir| {
    let screen = Screen::open(dir.join("h264_aac.mp4"));
    screen.expect_state(PlaybackState::Ready);
    assert_eq!(color_name(&screen.expect_picture()), "red");
    let player = &screen.player;
    assert!(player.has_audio().get_untracked());
    let duration = player.duration().get_untracked().expect("duration");
    assert!(duration.abs_diff(Duration::from_secs(4)) < Duration::from_millis(100));
    for (ms, color) in [(1500, "green"), (2500, "blue"), (3500, "yellow")] {
        player.seek(Duration::from_millis(ms));
        assert!(
            pump_until(WAIT, || screen
                .picture()
                .is_some_and(|f| color_name(&f) == color)),
            "no {color} at {ms} ms: {}",
            screen.describe()
        );
    }
});

/// Plays to the end, so that a decoder that fails on its second picture is found too.
fn plays(path: std::path::PathBuf, color: &str) {
    let name = path.display().to_string();
    let screen = Screen::open(path);
    assert_eq!(color_name(&screen.expect_picture()), color, "{name}");
    screen.player.play();
    screen.expect_state(PlaybackState::Ended);
    assert_eq!(color_name(&screen.expect_picture()), color, "{name}");
    assert_eq!(screen.player.error().get_untracked(), None, "{name}");
    let pushed = screen.player.source().stats().pushed;
    assert!(pushed >= 20, "{name}: {pushed} pictures");
}

gst_test!(vp9_and_opus_play, |dir| plays(
    dir.join("vp9_opus.webm"),
    "green"
));
// With the packages of docs/TESTING.md: libde265 in "bad", libaom in "bad", FFmpeg in "libav".
gst_test!(h265_plays, |dir| plays(dir.join("h265.mp4"), "red"));
gst_test!(av1_plays, |dir| plays(dir.join("av1.webm"), "red"));
gst_test!(ten_bit_h264_plays, |dir| plays(
    dir.join("h264_10bit.mp4"),
    "green"
));
gst_test!(a_picture_without_sound_plays, |dir| {
    plays(dir.join("video_only.mp4"), "blue");
});
gst_test!(a_data_track_does_not_disturb, |dir| plays(
    dir.join("data.ts"),
    "green"
));

gst_test!(bytes_and_unusual_paths_open, |dir| {
    let bytes = fs::read(dir.join("h264_aac.mp4")).expect("clip");
    let screen = Screen::new();
    screen.player.open(MediaInput::bytes(bytes)).expect("open");
    assert_eq!(color_name(&screen.expect_picture()), "red");
    screen.player.seek(Duration::from_millis(2500));
    assert!(pump_until(WAIT, || {
        screen.picture().is_some_and(|f| color_name(&f) == "blue")
    }));

    let folder = std::env::temp_dir().join(format!("mara video #{}", std::process::id()));
    fs::create_dir_all(&folder).expect("folder");
    let path = folder.join(OsStr::from_bytes(b"my clip #1 %20 \xff.mp4"));
    fs::copy(dir.join("video_only.mp4"), &path).expect("copy");
    let screen = Screen::open(&path);
    let color = color_name(&screen.expect_picture());
    fs::remove_dir_all(&folder).expect("remove");
    assert_eq!(color, "blue");
});

gst_test!(sound_alone_moves_the_position, |dir| {
    // No element ever watches a music file, which does not make it hidden.
    let cx = ui_scope();
    let player = VideoPlayer::new(cx);
    player
        .open(MediaInput::path(dir.join("audio_only.mp3")))
        .expect("open");
    player.play();
    let position = player.position();
    let mut seen = Vec::new();
    assert!(pump_until(WAIT, || {
        let now = position.get_untracked();
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        player.ended().get_untracked()
    }));
    assert!(player.has_audio().get_untracked());
    assert_eq!(player.video_size().get_untracked(), None);
    assert!(seen.len() >= 15, "{seen:?}");
    assert!(seen.is_sorted(), "{seen:?}");
    cx.dispose();
});

gst_test!(pictures_keep_the_layout_of_the_decoder, |dir| {
    // FFmpeg decodes into buffers with spare rows. A sink that does not say that it
    // understands them gets a packed copy.
    let screen = Screen::open(dir.join("video_only.mp4"));
    let frame = screen.expect_picture();
    let VideoPixels::I420 { y, u, .. } = frame.pixels() else {
        panic!("converted: {:?}", frame.pixels());
    };
    let apart = u.bytes().as_ptr() as usize - y.bytes().as_ptr() as usize;
    eprintln!("chroma begins {apart} bytes after luma of {}", 320 * 240);
    assert!(apart > 320 * 240);
});

gst_test!(the_size_is_reported_after_rotation, |dir| {
    let screen = Screen::open(dir.join("video_only.mp4"));
    screen.expect_state(PlaybackState::Ready);
    assert_eq!(screen.player.video_size().get_untracked(), Some((320, 240)));

    let screen = Screen::open(dir.join("rotated.mp4"));
    screen.expect_state(PlaybackState::Ready);
    let turned = screen.expect_picture().rotation();
    assert!(matches!(turned, VideoRotation::Cw90 | VideoRotation::Cw270));
    assert_eq!(screen.player.video_size().get_untracked(), Some((240, 320)));
    // The very first picture stands upright too.
    assert_eq!(screen.player.source().stats().pushed, 1);
});

gst_test!(a_new_picture_size_is_reported, |dir| {
    let screen = Screen::open(dir.join("res_change.ts"));
    let size = screen.player.video_size();
    screen.expect_state(PlaybackState::Ready);
    assert_eq!(size.get_untracked(), Some((160, 120)));
    assert_eq!(screen.expect_picture().size(), (160, 120));
    assert_eq!(color_name(&screen.expect_picture()), "red");
    screen.player.play();
    screen.expect_state(PlaybackState::Ended);
    assert_eq!(size.get_untracked(), Some((320, 240)));
    assert_eq!(screen.expect_picture().size(), (320, 240));
    assert_eq!(color_name(&screen.expect_picture()), "blue");
});

/// Media time over wall time across half a second.
fn measured_speed(screen: &Screen) -> f64 {
    screen.expect_state(PlaybackState::Playing);
    let mut recorder = Recorder::new(screen);
    assert!(pump_until(WAIT, || {
        recorder.look(screen);
        // The first pictures arrive while the pipeline still starts.
        let settled = recorder.shown.get(3);
        settled.is_some_and(|s| s.at.elapsed() >= Duration::from_millis(600))
    }));
    let (first, last) = (recorder.shown[3], recorder.shown[recorder.shown.len() - 1]);
    (last.pts - first.pts).as_secs_f64() / (last.at - first.at).as_secs_f64()
}

gst_test!(speed_counts_from_the_first_picture, |dir| {
    let screen = Screen::new();
    screen.player.set_speed(2.0);
    let clip = MediaInput::path(dir.join("timecode.mkv"));
    screen.player.open(clip).expect("open");
    screen.player.play();
    let before_open = measured_speed(&screen);

    screen.player.stop();
    screen.player.play();
    let after_stop = measured_speed(&screen);

    screen.player.stop();
    screen.player.set_speed(0.5);
    screen.player.play();
    let while_stopped = measured_speed(&screen);

    screen.player.set_speed(1.5);
    pump_for(Duration::from_millis(300));
    let while_playing = measured_speed(&screen);

    let speeds = [before_open, after_stop, while_stopped, while_playing];
    eprintln!("asked for 2, 2, 0.5, 1.5, got {speeds:.2?}");
    for (got, asked) in speeds.into_iter().zip([2.0, 2.0, 0.5, 1.5]) {
        assert!((got / asked - 1.0).abs() < 0.15, "{speeds:?}");
    }
});

gst_test!(a_stopped_player_seeks_and_plays_again, |dir| {
    let screen = Screen::open(dir.join("timecode.mkv"));
    screen.player.play();
    screen.expect_picture();
    pump_for(Duration::from_millis(300));
    screen.player.stop();
    assert_eq!(screen.position(), Duration::ZERO);
    assert!(screen.picture().is_none());
    screen.player.seek(Duration::from_secs(2));
    let picture = screen.expect_picture();
    assert_eq!(picture.timestamp(), Some(Duration::from_secs(2)));
    screen.player.play();
    screen.expect_state(PlaybackState::Ended);
});

gst_test!(a_short_clip_loops, |dir| {
    let screen = Screen::new();
    screen.player.set_looping(true);
    let clip = MediaInput::path(dir.join("short_loop.mp4"));
    screen.player.open(clip).expect("open");
    screen.player.play();
    screen.expect_picture();
    let source: VideoSource = screen.player.source();
    let (mut revision, mut last) = (source.revision(), None::<(Instant, Duration)>);
    let mut gaps = Vec::new();
    assert!(
        pump_until(WAIT, || {
            if let Some((new, frame)) = source.latest()
                && new != revision
            {
                revision = new;
                let (at, pts) = (Instant::now(), frame.timestamp().expect("timestamp"));
                if let Some((before, earlier)) = last
                    && pts < earlier
                {
                    // The last picture is meant to stay for its 40 ms.
                    let gap = (at - before).as_secs_f64() * 1000.0 - 40.0;
                    gaps.push(gap);
                }
                last = Some((at, pts));
            }
            gaps.len() >= 6
        }),
        "{} loops: {}",
        gaps.len(),
        screen.describe()
    );
    assert_eq!(screen.state(), PlaybackState::Playing);
    eprintln!(
        "{} loops, the last picture stays longer by {gaps:.1?} ms",
        gaps.len()
    );
    gaps.sort_by(f64::total_cmp);
    assert!(gaps[gaps.len() / 2] < 120.0, "{gaps:?}");
});

fn wakeups_in_two_seconds() -> u64 {
    pump_for(Duration::from_millis(500));
    let before = worker_wakeups();
    pump_for(Duration::from_secs(2));
    worker_wakeups() - before
}

gst_test!(the_worker_sleeps_when_nothing_happens, |dir| {
    let screen = Screen::open(dir.join("timecode.mkv"));
    screen.expect_state(PlaybackState::Ready);
    let ready = wakeups_in_two_seconds();
    screen.player.play();
    pump_for(Duration::from_millis(200));
    screen.player.pause();
    let paused = wakeups_in_two_seconds();

    screen.player.seek(Duration::ZERO);
    screen.player.play();
    screen.watch.set_visible(false);
    let pushed = screen.player.source().stats().pushed;
    let hidden = wakeups_in_two_seconds();
    let delivered = screen.player.source().stats().pushed - pushed;
    screen.expect_state(PlaybackState::Ended);
    let ended = wakeups_in_two_seconds();

    let broken = dir.join("nothing here.mp4");
    screen.player.open(MediaInput::path(broken)).expect("open");
    screen.expect_state(PlaybackState::Error);
    let failed = wakeups_in_two_seconds();
    eprintln!(
        "ready {ready}, paused {paused}, hidden {hidden} with {delivered} pictures, \
         ended {ended}, failed {failed}"
    );
    assert_eq!([ready, paused, ended, failed], [0; 4]);
    assert!(hidden <= 2 && delivered <= 2, "{hidden} {delivered}");
});

gst_test!(showing_a_hidden_video_again_moves_the_position, |dir| {
    let screen = Screen::open(dir.join("timecode.mkv"));
    screen.player.play();
    screen.expect_picture();
    pump_for(Duration::from_millis(500));
    screen.watch.set_visible(false);
    pump_for(Duration::from_millis(300));
    let hidden = screen.position();
    pump_for(Duration::from_millis(700));
    assert_eq!(screen.position(), hidden);
    screen.watch.set_visible(true);
    assert!(pump_until(Duration::from_millis(300), || {
        screen.position() > hidden + Duration::from_millis(600)
    }));
    turn();
});
