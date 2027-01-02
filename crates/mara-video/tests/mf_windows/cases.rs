//! The same media cases run under libtest and in the copyable Windows check.

use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mara_scene::VideoPixels;
use mara_video::{MediaInput, PlaybackError, PlaybackState};

use crate::network::Server;
use crate::support::{Screen, center, color};
use crate::{faults, network};

const CLIP: &str = "h264_aac.mp4";
type Case = (&'static str, fn(&Path, &Path) -> String);

pub const CASES: &[Case] = &[
    ("playback", playback),
    ("audio_only", audio_only),
    ("inputs", inputs),
    ("hostile_files", faults::hostile_files),
    ("any_moment", faults::any_moment),
    ("hidden_and_loop", hidden_and_loop),
    ("cancel_network_open", network::cancel_network_open),
    ("slow_network", network::slow_network),
    ("network_without_ranges", network::network_without_ranges),
    ("trickling_network", network::trickling_network),
    ("installed_formats", installed_formats),
    ("transport_stream", transport_stream),
    ("uneven_tracks", uneven_tracks),
    ("many_players", many_players),
];

pub fn playback(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    screen.clip(dir, CLIP);
    let first = screen.picture();
    assert_eq!(screen.state(), PlaybackState::Ready);
    assert_eq!(screen.player.video_size().get_untracked(), Some((320, 240)));
    assert_eq!(color(&first), "red");
    assert!(
        screen.player.has_audio().get_untracked(),
        "{}",
        screen.describe()
    );
    assert_eq!(screen.player.error().get_untracked(), None);
    let shared = matches!(first.pixels(), VideoPixels::Shared(_));
    if std::env::var_os("MARA_VIDEO_REQUIRE_SHARED").is_some() {
        assert!(shared, "no D3D11 texture: {:?}", first.pixels());
    }
    drop(first);
    screen.player.play();
    let start = Instant::now();
    for (ms, wanted) in [
        (500, "red"),
        (1500, "green"),
        (2500, "blue"),
        (3300, "yellow"),
    ] {
        let target = Duration::from_millis(ms);
        screen.require(
            || screen.position() >= target,
            "playback position did not advance",
        );
        let frame = screen.picture();
        let pts = frame.timestamp().expect("PTS");
        assert!(
            screen.position().abs_diff(pts) <= Duration::from_millis(160),
            "position {:?}, PTS {pts:?}",
            screen.position()
        );
        assert_eq!(color(&frame), wanted, "picture PTS {pts:?}");
    }
    let stats = screen.player.windows_stats().expect("Windows diagnostics");
    assert!(start.elapsed() > Duration::from_secs(3));
    screen.player.pause();
    screen.assert_state(PlaybackState::Paused);
    let previous = screen.source.revision();
    screen.player.seek(Duration::from_millis(2650));
    screen.player.seek(Duration::from_millis(1650));
    screen.require(
        || {
            screen.source.latest().is_some_and(|(revision, frame)| {
                revision > previous && frame.timestamp().is_some_and(|pts| pts.as_millis() == 1640)
            })
        },
        "seek did not show the frame covering 1.65 s",
    );
    assert_eq!(color(&screen.picture()), "green");
    screen.run_for(Duration::from_millis(250));
    let idle = screen
        .player
        .windows_stats()
        .expect("paused diagnostics")
        .wakeups;
    screen.run_for(Duration::from_secs(2));
    let paused_wakeups = screen
        .player
        .windows_stats()
        .expect("paused diagnostics")
        .wakeups
        - idle;
    assert_eq!(paused_wakeups, 0, "worker woke while paused");
    screen.player.stop();
    screen.assert_state(PlaybackState::Ready);
    screen.player.play();
    assert_eq!(color(&screen.picture()), "red");
    format!("shared={shared}, paused waits returned={paused_wakeups}, audio clock={stats:?}")
}

pub fn audio_only(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    screen.watch.set_visible(false);
    screen.player.set_speed(1.25);
    screen.clip(dir, "audio_only.mp3");
    screen.player.play();
    screen.require(
        || screen.position() > Duration::from_millis(350),
        "audio position stayed still",
    );
    assert!(screen.player.has_audio().get_untracked());
    assert!(screen.source.latest().is_none());
    screen.player.pause();
    screen.assert_state(PlaybackState::Paused);
    let paused = screen.position();
    screen.run_for(Duration::from_millis(150));
    assert!(screen.position().abs_diff(paused) < Duration::from_millis(40));
    screen.player.set_speed(1.75);
    screen.player.play();
    screen.assert_state(PlaybackState::Ended);
    assert_eq!(screen.player.error().get_untracked(), None);
    "played and ended at two speeds, paused without a video element".to_owned()
}

pub fn inputs(dir: &Path, scratch: &Path) -> String {
    let data: Arc<[u8]> = fs::read(dir.join(CLIP)).expect("fixture").into();
    let screen = Screen::new();
    let deeper = scratch
        .canonicalize()
        .expect("verbatim scratch path")
        .join(format!("{}long", "long segment # % ".repeat(7)))
        .join(format!("{}end", "another segment ".repeat(13)));
    fs::create_dir_all(&deeper).expect("long path directory");
    let name = std::ffi::OsString::from_wide(&[
        b'a' as u16,
        0xd800,
        b'.' as u16,
        b'm' as u16,
        b'p' as u16,
        b'4' as u16,
    ]);
    let path = deeper.join(name);
    fs::write(&path, &data).expect("long, non-Unicode path fixture");
    screen.open(path);
    assert_eq!(color(&screen.picture()), "red");
    screen.open(MediaInput::bytes(data.clone()));
    assert_eq!(color(&screen.picture()), "red");
    for name in [
        "network.mkv",
        "res_change.ts",
        "vp9_opus.webm",
        "audio_only.mp3",
    ] {
        screen.open(MediaInput::bytes(
            fs::read(dir.join(name)).expect("fixture"),
        ));
        screen.assert_state(PlaybackState::Ready);
    }
    let server = Server::new(Some(data), None);
    screen.open(MediaInput::url(server.url()));
    assert_eq!(color(&screen.picture()), "red");
    "long path with #, %, spaces and an unpaired UTF-16 surrogate, encoded bytes, and loopback HTTP"
        .to_owned()
}

pub fn hidden_and_loop(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    screen.clip(dir, "video_only.mp4");
    let _ = screen.picture();
    screen.player.play();
    screen.require(
        || screen.source.stats().pushed >= 4,
        "visible playback did not advance",
    );
    screen.watch.set_visible(false);
    screen.run_for(Duration::from_millis(100));
    let before = screen.source.revision();
    let waits = screen
        .player
        .windows_stats()
        .expect("hidden diagnostics")
        .wakeups;
    screen.run_for(Duration::from_millis(600));
    assert_eq!(
        screen.source.revision(),
        before,
        "hidden video delivered a frame"
    );
    let hidden = screen
        .player
        .windows_stats()
        .expect("hidden diagnostics")
        .wakeups
        - waits;
    screen.watch.set_visible(true);
    screen.require(
        || screen.source.revision() > before,
        "no frame after showing video again",
    );
    screen.clip(dir, "short_loop.mp4");
    screen.player.set_looping(true);
    screen.player.play();
    let mut revision = 0;
    let mut last_pts = Duration::ZERO;
    let mut last_wall = Instant::now();
    let mut laps = 0;
    let mut max_gap = Duration::ZERO;
    screen.require(
        || {
            let Some((new, frame)) = screen.source.latest() else {
                return false;
            };
            if new != revision {
                let pts = frame.timestamp().expect("loop PTS");
                if pts < last_pts {
                    laps += 1;
                    max_gap = max_gap.max(last_wall.elapsed());
                }
                (revision, last_pts, last_wall) = (new, pts, Instant::now());
            }
            laps >= 3
        },
        "clip did not loop three times",
    );
    format!(
        "zero hidden deliveries, {hidden} worker wait returns in 600 ms, {laps} loops, worst inter-loop gap {max_gap:?}"
    )
}

pub fn installed_formats(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    let mut results = Vec::new();
    for name in [
        "vp9_opus.webm",
        "av1.webm",
        "h265.mp4",
        "h265_10bit.mp4",
        "h264_10bit.mp4",
        "mpeg4_mp3.mkv",
        "missing_track.mp4",
        "res_change.ts",
        "rotated.mp4",
    ] {
        if !dir.join(name).is_file() {
            results.push(format!("{name} absent"));
            continue;
        }
        screen.clip(dir, name);
        screen.require(
            || {
                screen.state() == PlaybackState::Error
                    || screen.source.latest().is_some()
                    || (screen.state() == PlaybackState::Ready
                        && screen.player.has_audio().get_untracked()
                        && screen.player.video_size().get_untracked().is_none())
            },
            name,
        );
        if let Some((_, picture)) = screen.source.latest() {
            if name == "rotated.mp4" {
                assert_eq!(picture.display_size(), (240, 320), "rotation metadata");
            }
            if name == "res_change.ts" {
                assert_eq!(picture.display_size(), (160, 120));
                screen.player.play();
                screen.require(
                    || {
                        screen.player.video_size().get_untracked() == Some((320, 240))
                            && screen.source.latest().is_some_and(|(_, frame)| {
                                frame.display_size() == (320, 240) && color(&frame) == "blue"
                            })
                    },
                    "resolution change",
                );
            }
            results.push(format!(
                "{name} picture {:?}, warning {:?}",
                picture.display_size(),
                screen.player.error().get_untracked()
            ));
        } else {
            results.push(format!("{name} {}", screen.describe()));
        }
    }
    results.join("\n")
}

/// A stream without an index, which sources search by guessing. The luma of
/// each picture is 16 and twice its number.
pub fn transport_stream(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    screen.clip(dir, "timecode.ts");
    let mut found = Vec::new();
    for target in [0, 2500, 500, 3900, 1700, 0] {
        let before = screen.source.revision();
        screen.player.seek(Duration::from_millis(target));
        screen.require(|| screen.source.revision() > before, "seek");
        screen.run_for(Duration::from_millis(50));
        let frame = screen.picture();
        let pts = frame.timestamp().expect("PTS").as_millis() as u64;
        let number = (center(&frame)[0].saturating_sub(15) / 2) as u64;
        assert!(
            pts.abs_diff(number * 40) < 40,
            "picture {number} has PTS {pts}"
        );
        assert!(target.abs_diff(pts) <= 60, "{target} ms showed {pts} ms");
        found.push(format!("{target} -> {pts} ms"));
    }
    screen.player.set_looping(true);
    screen.player.seek(Duration::from_millis(3600));
    screen.player.play();
    screen.run_for(Duration::from_millis(700));
    let position = screen.position();
    assert!(
        position < Duration::from_secs(1),
        "no loop: {}",
        screen.describe()
    );
    found.join(", ")
}

/// Sound that ends before the picture, and sound that starts after it.
pub fn uneven_tracks(dir: &Path, _scratch: &Path) -> String {
    let mut results = Vec::new();
    for (name, seconds) in [("short_sound.ts", 3.0), ("late_sound.mp4", 3.0)] {
        let screen = Screen::new();
        screen.clip(dir, name);
        let _ = screen.picture();
        screen.player.play();
        let start = Instant::now();
        screen.assert_state(PlaybackState::Ended);
        let took = start.elapsed().as_secs_f64();
        assert!((took - seconds).abs() < 0.3, "{name} took {took} s");
        let pushed = screen.source.stats().pushed;
        assert!(pushed >= 70, "{name}: only {pushed} pictures");
        results.push(format!("{name}: {pushed} pictures in {took:.2} s"));
    }
    results.join(", ")
}

/// Six players share one graphics device, and each keeps textures of its own.
pub fn many_players(dir: &Path, _scratch: &Path) -> String {
    let screens: Vec<Screen> = (0..6).map(|_| Screen::new()).collect();
    for screen in &screens {
        screen.clip(dir, CLIP);
        let _ = screen.picture();
    }
    for screen in &screens {
        screen.player.play();
    }
    let ended = |screen: &Screen| screen.state() == PlaybackState::Ended;
    screens[0].require(|| screens.iter().all(ended), "six players");
    let mut memory = 0;
    for screen in &screens {
        let stats = screen.player.windows_stats().expect("Windows diagnostics");
        assert!(
            stats.shared_pictures + stats.memory_pictures > 90,
            "{stats:?}"
        );
        memory += stats.memory_pictures;
    }
    if std::env::var_os("MARA_VIDEO_REQUIRE_SHARED").is_some() {
        assert_eq!(memory, 0, "pictures went through memory");
    }
    format!("six clips at once, {memory} pictures through memory")
}

pub fn no_device(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    screen.clip(dir, CLIP);
    assert_eq!(color(&screen.picture()), "red");
    assert!(screen.player.has_audio().get_untracked());
    assert!(matches!(
        screen.player.error().get_untracked(),
        Some(PlaybackError::AudioUnavailable { .. })
    ));
    screen.player.play();
    screen.assert_state(PlaybackState::Ended);
    "simulated missing endpoint, clock and video reached end of stream".to_owned()
}
