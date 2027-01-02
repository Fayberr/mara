//! Damaged files, commands at every moment, and a minute with the sound device.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use mara_video::{MediaInput, PlaybackError, PlaybackState};

use crate::support::{Screen, WAIT};

const CLIP: &str = "h264_aac.mp4";

pub fn hostile_files(dir: &Path, _scratch: &Path) -> String {
    let clip = fs::read(dir.join(CLIP)).expect("clip");
    let stream = fs::read(dir.join("network.mp4")).expect("clip");
    let damaged = |from: usize, step: usize| {
        let mut bytes = stream.clone();
        for (i, byte) in bytes.iter_mut().enumerate().skip(from).step_by(step) {
            *byte ^= i as u8 | 1;
        }
        bytes
    };
    // The index is at the front, so the first damage breaks it and the second the pictures.
    let (index, pictures) = (damaged(64, 97), damaged(40_000, 211));
    let hostile: [(&str, &[u8]); 8] = [
        ("empty", b""),
        ("text", b"hello world, not a video"),
        ("one value", &[0xa5; 4096]),
        ("cut in the header", &clip[..512]),
        ("cut in the middle", &clip[..clip.len() / 2]),
        ("cut stream", &stream[..stream.len() / 8]),
        ("damaged index", &index),
        ("damaged pictures", &pictures[..pictures.len() / 5]),
    ];
    let mut results = Vec::new();
    for (name, bytes) in hostile {
        let screen = Screen::new();
        screen.player.open(MediaInput::bytes(bytes)).expect("open");
        screen.player.play();
        let done = || matches!(screen.state(), PlaybackState::Error | PlaybackState::Ended);
        assert!(
            screen.until(WAIT, done),
            "{name} hangs: {}",
            screen.describe()
        );
        let error = screen.player.error().get_untracked();
        results.push(format!("{name}: {:?} {error:?}", screen.state()));
    }
    for round in 0..10 {
        let screen = Screen::new();
        screen.open(MediaInput::bytes(&pictures[..]));
        screen.player.play();
        screen.require(|| screen.state() != PlaybackState::Loading, "open");
        for target in [9_000, 8_000, 9_500] {
            screen.player.seek(Duration::from_millis(target));
            thread::sleep(Duration::from_millis(round));
            screen.turn();
        }
        screen.require(
            || matches!(screen.state(), PlaybackState::Error | PlaybackState::Ended),
            "a seek in a damaged file hangs",
        );
    }
    results.join("\n")
}

pub fn any_moment(dir: &Path, _scratch: &Path) -> String {
    for round in 0..40u64 {
        let screen = Screen::new();
        screen.clip(dir, CLIP);
        // Falls into every phase of opening.
        thread::sleep(Duration::from_micros(round * 400));
        screen.player.play();
        screen.player.seek(Duration::from_millis(1500));
        screen
            .player
            .set_speed(if round % 2 == 0 { 1.0 } else { 1.5 });
        screen.assert_state(PlaybackState::Playing);
        let (from, until) = (Duration::from_millis(1480), Duration::from_millis(2400));
        screen.require(
            || {
                let latest = screen.source.latest();
                let pts = latest.and_then(|(_, frame)| frame.timestamp());
                pts.is_some_and(|pts| (from..until).contains(&pts))
            },
            "commands sent while opening were lost",
        );
    }
    let start = Instant::now();
    for round in 0..200u64 {
        let screen = Screen::new();
        screen.clip(dir, CLIP);
        screen.player.play();
        for step in 0..round % 7 {
            thread::sleep(Duration::from_micros(round * 137 % 9000));
            screen.turn();
            screen.player.seek(Duration::from_millis(step * 300));
            if step % 3 == 2 {
                screen.player.stop();
                screen.player.play();
            }
        }
        if round % 3 == 0 {
            screen.open(MediaInput::path(dir.join("missing.mp4")));
        }
        let close = Instant::now();
        drop(screen);
        assert!(
            close.elapsed() < Duration::from_millis(100),
            "close blocked"
        );
    }
    let closing = start.elapsed();

    let screen = Screen::new();
    screen.clip(dir, CLIP);
    let _ = screen.picture();
    screen.player.seek(Duration::from_secs(4));
    screen.require(
        || {
            let latest = screen.source.latest();
            let pts = latest.and_then(|(_, frame)| frame.timestamp());
            pts.is_some_and(|pts| pts.as_millis() == 3960)
        },
        "a seek to the end did not show the last picture",
    );
    screen.player.play();
    screen.assert_state(PlaybackState::Ended);
    screen.clip(dir, "missing.mp4");
    screen.assert_state(PlaybackState::Error);
    let error = screen.player.error().get_untracked().expect("error");
    let PlaybackError::OpenFailed { detail } = &error else {
        panic!("{error:?}");
    };
    format!("40 openings with commands, 200 closings in {closing:?}, {detail}")
}

/// Plays a minute on the real device at volume 0. The worker delivers each
/// picture when the sound clock reaches it, so a line through the arrivals is
/// the speed of that clock against the system's.
pub fn sound_clock(dir: &Path, _scratch: &Path) -> String {
    let screen = Screen::new();
    screen.player.set_volume(0.0);
    screen.clip(dir, "long.mp4");
    let _ = screen.picture();
    assert_eq!(
        screen.player.error().get_untracked(),
        None,
        "no sound device"
    );
    screen.player.play();
    let (start, mut revision) = (Instant::now(), screen.source.revision());
    let mut shown: Vec<(f64, f64)> = Vec::new();
    screen.until(Duration::from_secs(61), || {
        if let Some((new, frame)) = screen.source.latest()
            && new != revision
        {
            revision = new;
            let pts = frame.timestamp().expect("PTS");
            shown.push((start.elapsed().as_secs_f64(), pts.as_secs_f64()));
        }
        false
    });
    assert!(
        shown.len() > 1400,
        "only {} pictures: {}",
        shown.len(),
        screen.describe()
    );
    // The first second holds the start of the device.
    let shown = &shown[25..];
    let count = shown.len() as f64;
    let mean = |pick: fn(&(f64, f64)) -> f64| shown.iter().map(pick).sum::<f64>() / count;
    let (x, y) = (mean(|at| at.0), mean(|at| at.1));
    let slope = shown.iter().map(|at| (at.0 - x) * (at.1 - y)).sum::<f64>()
        / shown.iter().map(|at| (at.0 - x).powi(2)).sum::<f64>();
    let worst = shown
        .iter()
        .map(|at| (at.1 - y - slope * (at.0 - x)).abs())
        .fold(0.0, f64::max);
    let drift = (slope - 1.0) * 60_000.0;
    let stats = screen.player.windows_stats().expect("Windows diagnostics");
    assert!(
        stats.audio_clocked_pictures > 1400,
        "no sound clock: {stats:?}"
    );
    assert_eq!(stats.audio_gaps, 0, "{stats:?}");
    assert!(drift.abs() < 30.0, "{drift} ms in a minute");
    assert!(worst < 0.03, "{worst} s from the line");
    let offset = stats.total_offset.as_secs_f64() * 1000.0 / stats.audio_clocked_pictures as f64;
    format!(
        "{} pictures, the device drifts {drift:+.2} ms from the system clock in 60 s, \
         worst picture {:.2} ms off its line, mean offset to the sound {offset:.2} ms, \
         {} gaps, {} worker wakeups",
        shown.len(),
        worst * 1000.0,
        stats.audio_gaps,
        stats.wakeups
    )
}
