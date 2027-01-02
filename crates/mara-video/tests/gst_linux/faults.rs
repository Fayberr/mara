//! Broken files, broken sinks, and threads that race each other.

use std::fs;
use std::thread;
use std::time::Duration;

use mara_video::{MediaInput, PlaybackError, PlaybackState};

use crate::support::{Recorder, Screen, WAIT, gst_test, pump_for, pump_until, turn};

gst_test!(hostile_files_end_in_an_error_or_play, |dir| {
    let clip = fs::read(dir.join("h264_aac.mp4")).expect("clip");
    let stream = fs::read(dir.join("network.mkv")).expect("clip");
    let mut noise = stream.clone();
    for (i, byte) in noise.iter_mut().enumerate().skip(2000) {
        if i % 97 == 0 {
            *byte = byte.wrapping_mul(31).wrapping_add(i as u8);
        }
    }
    let hostile: [(&str, &[u8]); 7] = [
        ("empty", b""),
        ("text", b"hello world, not a video"),
        ("one value", &[0xa5; 4096]),
        ("cut in the header", &clip[..512]),
        ("cut in the middle", &clip[..clip.len() / 2]),
        ("cut stream", &stream[..stream.len() / 8]),
        ("damaged stream", &noise[..noise.len() / 4]),
    ];
    for (name, bytes) in hostile {
        let screen = Screen::new();
        screen.player.open(MediaInput::bytes(bytes)).expect("open");
        screen.player.play();
        assert!(
            pump_until(WAIT * 2, || matches!(
                screen.state(),
                PlaybackState::Error | PlaybackState::Ended
            )),
            "{name} hangs: {}",
            screen.describe()
        );
        eprintln!("{name}: {:?}", screen.player.error().get_untracked());
    }
});

gst_test!(commands_during_opening_are_not_lost, |dir| {
    for round in 0..60u64 {
        let screen = Screen::open(dir.join("timecode.mkv"));
        // Falls into every phase of building the pipeline.
        thread::sleep(Duration::from_micros(round * 150));
        screen.player.set_volume(0.5);
        screen.player.play();
        screen.player.seek(Duration::from_secs(1));
        screen.expect_state(PlaybackState::Playing);
        let mut recorder = Recorder::new(&screen);
        assert!(
            pump_until(WAIT, || {
                recorder.look(&screen);
                recorder.shown.len() >= 3
            }),
            "round {round}: {}",
            screen.describe()
        );
        assert!(recorder.shown[0].code >= Duration::from_millis(960));
    }
});

gst_test!(closing_at_any_moment_is_safe, |dir| {
    for round in 0..300u64 {
        let screen = Screen::open(dir.join("h264_aac.mp4"));
        screen.player.play();
        for step in 0..round % 7 {
            thread::sleep(Duration::from_micros(round * 37 % 2500));
            turn();
            screen.player.seek(Duration::from_millis(step * 300));
            screen.player.set_volume(0.1 * step as f32);
        }
        if round % 3 == 0 {
            let broken = MediaInput::path(dir.join("missing.mp4"));
            screen.player.open(broken).expect("open");
        }
    }
    pump_for(Duration::from_millis(300));
});

/// Plays to the end silently, and says what the sink reported.
fn plays_silently(dir: &std::path::Path) {
    for clip in ["timecode.mkv", "audio_only.mp3"] {
        let screen = Screen::open(dir.join(clip));
        screen.player.play();
        let mut last = Duration::ZERO;
        let mut recorder = Recorder::new(&screen);
        assert!(
            pump_until(WAIT, || {
                if clip == "timecode.mkv" {
                    recorder.look(&screen);
                }
                let back = last.saturating_sub(screen.position());
                assert!(back < Duration::from_millis(500), "jumped back by {back:?}");
                last = screen.position();
                matches!(screen.state(), PlaybackState::Ended | PlaybackState::Error)
            }),
            "{clip}: {}",
            screen.describe()
        );
        assert_eq!(
            screen.state(),
            PlaybackState::Ended,
            "{}",
            screen.describe()
        );
        let error = screen.player.error().get_untracked();
        assert!(
            matches!(error, Some(PlaybackError::AudioUnavailable { .. })),
            "{clip}: {error:?}"
        );
        assert!(screen.player.has_audio().get_untracked());
        if clip == "timecode.mkv" {
            let shown = &recorder.shown;
            assert!(shown.len() >= 80, "only {} pictures", shown.len());
            let hole = shown
                .windows(2)
                .map(|w| w[1].code.abs_diff(w[0].code))
                .max();
            let took = shown[shown.len() - 1].at - shown[0].at;
            eprintln!(
                "{} pictures in {took:?}, largest step {hole:?}",
                shown.len()
            );
            assert!(took.abs_diff(Duration::from_millis(3960)) < Duration::from_millis(700));
        }
    }
}

gst_test!(
    a_sink_that_cannot_open_plays_silently,
    ["MARA_VIDEO_AUDIO_SINK" = "fakesink state-error=null-to-ready"],
    plays_silently
);
gst_test!(
    a_sink_that_cannot_prepare_plays_silently,
    ["MARA_VIDEO_AUDIO_SINK" = "fakesink state-error=ready-to-paused"],
    plays_silently
);
gst_test!(
    a_sink_that_cannot_start_plays_silently,
    ["MARA_VIDEO_AUDIO_SINK" = "fakesink state-error=paused-to-playing"],
    plays_silently
);
gst_test!(
    a_sink_that_fails_while_playing_plays_on_silently,
    ["MARA_VIDEO_AUDIO_SINK" = "identity error-after=30 ! fakesink sync=true"],
    plays_silently
);
gst_test!(
    a_missing_sink_plays_silently,
    ["MARA_VIDEO_AUDIO_SINK" = "nosuchsink"],
    plays_silently
);

gst_test!(a_thread_that_cannot_start_is_an_error, |dir| {
    // SAFETY: plain limits of this test's own process.
    let limited = unsafe {
        let none = libc::rlimit {
            rlim_cur: 0,
            rlim_max: libc::RLIM_INFINITY,
        };
        let mut old = none;
        libc::getrlimit(libc::RLIMIT_NPROC, &mut old);
        let none = libc::rlimit { rlim_cur: 0, ..old };
        libc::setrlimit(libc::RLIMIT_NPROC, &none) == 0 && libc::geteuid() != 0
    };
    if !limited {
        eprintln!("skipped: threads cannot be limited for this user");
        return;
    }
    let screen = Screen::new();
    let clip = MediaInput::path(dir.join("timecode.mkv"));
    let result = screen.player.open(clip);
    pump_for(Duration::from_millis(50));
    assert!(result.is_err());
    assert_eq!(
        screen.state(),
        PlaybackState::Error,
        "{}",
        screen.describe()
    );
    assert_eq!(screen.player.error().get_untracked(), result.err());
});

// `decodebin` loses the error of a demuxer that fails while it is being connected.
gst_test!(an_error_at_the_last_moment_of_opening_arrives, |dir| {
    for clip in ["h264_aac.mp4", "av1.webm"] {
        let clip = fs::read(dir.join(clip)).expect("clip");
        for round in 0..100 {
            let screen = Screen::new();
            let half = MediaInput::bytes(&clip[..clip.len() / 2]);
            screen.player.open(half).expect("open");
            screen.player.play();
            assert!(
                pump_until(WAIT, || screen.state() != PlaybackState::Loading),
                "round {round}: {}",
                screen.describe()
            );
        }
    }
});

gst_test!(an_error_during_a_seek_arrives, |dir| {
    let mut bytes = fs::read(dir.join("network.mkv")).expect("clip");
    for (i, byte) in bytes.iter_mut().enumerate().skip(1500).step_by(211) {
        *byte ^= i as u8 | 1;
    }
    for round in 0..20 {
        let screen = Screen::new();
        let damaged = MediaInput::bytes(&bytes[..]);
        screen.player.open(damaged).expect("open");
        screen.player.play();
        screen.expect_state(PlaybackState::Playing);
        // Also when the worker reads a seek after it gave up.
        for target in [9_000, 8_000, 9_500] {
            screen.player.seek(Duration::from_millis(target));
            thread::sleep(Duration::from_millis(round));
            turn();
        }
        assert!(
            pump_until(WAIT, || matches!(
                screen.state(),
                PlaybackState::Error | PlaybackState::Ended
            )),
            "round {round}: {}",
            screen.describe()
        );
    }
});
