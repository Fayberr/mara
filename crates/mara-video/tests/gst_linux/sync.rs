//! Pictures, position and sound against each other and the wall clock.

use std::fs::File;
use std::io::Read;
use std::os::fd::FromRawFd;
use std::thread;
use std::time::{Duration, Instant};

use mara_video::PlaybackState;

use crate::support::{Recorder, Screen, WAIT, gst_test, pump_until, turn};

fn apart(a: Duration, b: Duration) -> Duration {
    a.abs_diff(b)
}

gst_test!(three_seconds_match_the_position, |dir| {
    let screen = Screen::open(dir.join("timecode.mkv"));
    screen.expect_picture();
    let mut recorder = Recorder::new(&screen);
    screen.player.play();
    let (mut checks, mut worst) = (0, Duration::ZERO);
    let mut position = screen.position();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        turn();
        recorder.look(&screen);
        let now = screen.position();
        // Only the moment `position` changes says what it means by now.
        if now != position {
            position = now;
            if let Some(shown) = recorder.shown.last() {
                checks += 1;
                worst = worst.max(apart(shown.pts, position));
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
    let shown = &recorder.shown;
    for picture in shown {
        assert!(
            apart(picture.pts, picture.code) <= Duration::from_millis(1),
            "the pixels tell another time than the timestamp: {picture:?}"
        );
    }
    let gap = shown.windows(2).map(|w| w[1].at - w[0].at).max();
    eprintln!(
        "{} pictures in 3 s, longest gap {gap:?}, {checks} position checks, worst {worst:?}",
        shown.len(),
    );
    assert!(shown.len() >= 65, "only {} pictures", shown.len());
    assert!(checks >= 20, "only {checks} position updates");
    assert!(worst <= Duration::from_millis(100), "off by {worst:?}");
});

const PIPE: i32 = 200;
const RATE: f64 = 48_000.0;

/// Reads the sound the sink plays and returns when each tone began.
fn tone_starts(mut pipe: File) -> Vec<Instant> {
    let (mut starts, mut quiet) = (Vec::new(), 0usize);
    let mut bytes = vec![0u8; 1 << 16];
    while let Ok(n) = pipe.read(&mut bytes) {
        if n == 0 {
            break;
        }
        let arrived = Instant::now();
        for (i, sample) in bytes[..n].as_chunks::<2>().0.iter().enumerate() {
            if i16::from_le_bytes(*sample).unsigned_abs() < 3000 {
                quiet += 1;
            } else {
                if quiet > RATE as usize / 2 {
                    starts.push(arrived + Duration::from_secs_f64(i as f64 / RATE));
                }
                quiet = 0;
            }
        }
    }
    starts
}

gst_test!(
    sound_and_pictures_reach_their_sinks_together,
    ["MARA_VIDEO_AUDIO_SINK" = "audioconvert ! audioresample ! \
        audio/x-raw,format=S16LE,channels=1,rate=48000 ! fdsink fd=200 sync=true"],
    |dir| {
        let mut ends = [0; 2];
        // SAFETY: makes a pipe, and moves its writing end to the number the sink is told.
        let reader = unsafe {
            assert_eq!(libc::pipe(ends.as_mut_ptr()), 0);
            assert_eq!(libc::dup2(ends[1], PIPE), PIPE);
            libc::close(ends[1]);
            File::from_raw_fd(ends[0])
        };
        let listener = thread::spawn(move || tone_starts(reader));

        let screen = Screen::open(dir.join("timecode.mkv"));
        screen.expect_picture();
        let mut recorder = Recorder::new(&screen);
        screen.player.play();
        assert!(pump_until(WAIT, || {
            recorder.look(&screen);
            screen.state() == PlaybackState::Ended
        }));
        drop(screen);
        // SAFETY: the sink is gone, so the reader sees the end.
        unsafe { libc::close(PIPE) };
        let tones = listener.join().expect("listener");

        let mut offsets = Vec::new();
        for (second, tone) in (1..).zip(&tones) {
            let due = Duration::from_secs(second);
            let picture = recorder.shown.iter().find(|p| p.code >= due);
            let picture = picture.expect("a picture after the tone");
            let at = picture.at - (picture.code - due);
            let late = at.saturating_duration_since(*tone).as_secs_f64();
            let early = tone.saturating_duration_since(at).as_secs_f64();
            offsets.push((late - early) * 1000.0);
        }
        eprintln!("pictures after their sound by {offsets:.1?} ms");
        assert_eq!(offsets.len(), 3, "tones at 1, 2 and 3 s");
        offsets.sort_by(f64::total_cmp);
        assert!(offsets[1].abs() <= 40.0, "{offsets:?}");
    }
);

gst_test!(the_time_of_a_trimmed_clip_counts_from_zero, |dir| {
    let cut = Duration::from_millis(500);
    let screen = Screen::open(dir.join("trimmed.mp4"));
    let first = screen.expect_picture().timestamp();
    assert!(first <= Some(Duration::from_millis(20)), "{first:?}");
    let mut recorder = Recorder::new(&screen);
    screen.player.play();
    assert!(pump_until(WAIT, || {
        recorder.look(&screen);
        recorder.shown.len() >= 25
    }));
    for shown in &recorder.shown {
        let code = shown.pts + cut;
        assert!(
            apart(code, shown.code) <= Duration::from_millis(40),
            "{shown:?}"
        );
    }
});

gst_test!(no_picture_from_before_a_seek_appears_after_it, |dir| {
    let screen = Screen::open(dir.join("timecode.mkv"));
    screen.expect_picture();
    screen.player.play();
    let mut recorder = Recorder::new(&screen);
    for round in 0..60 {
        let target = Duration::from_millis(if round % 2 == 0 { 2800 } else { 400 });
        screen.player.seek(target);
        let seeked = recorder.shown.len();
        assert!(
            pump_until(WAIT, || {
                recorder.look(&screen);
                recorder.shown.len() >= seeked + 2
            }),
            "round {round}: {}",
            screen.describe()
        );
        for picture in &recorder.shown[seeked..] {
            assert!(
                apart(picture.code, target) < Duration::from_millis(600),
                "round {round}: {picture:?} after a seek to {target:?}"
            );
        }
    }
});

gst_test!(seeks_while_paused_show_their_picture, |dir| {
    let screen = Screen::open(dir.join("timecode.mkv"));
    screen.expect_picture();
    screen.expect_state(PlaybackState::Ready);
    for round in 0..20u32 {
        // A dragged slider: many targets, and only the last one counts.
        let last = Duration::from_millis(40) * (10 + 37 * round % 80);
        for step in (0..5).rev() {
            screen.player.seek(last + Duration::from_millis(120) * step);
            turn();
        }
        let mut recorder = Recorder::new(&screen);
        assert!(
            pump_until(WAIT, || {
                recorder.look(&screen);
                screen
                    .picture()
                    .is_some_and(|f| f.timestamp() == Some(last))
            }),
            "round {round} to {last:?} showed {:?}: {}",
            screen.picture().and_then(|f| f.timestamp()),
            screen.describe()
        );
        assert_eq!(screen.position(), last);
    }
});
