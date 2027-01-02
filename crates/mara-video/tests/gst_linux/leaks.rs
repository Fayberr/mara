//! Opening and closing many times.

use std::collections::BTreeMap;
use std::fs;
use std::os::fd::AsRawFd;
use std::time::Duration;

use mara_video::{MediaInput, PlaybackState};

use crate::support::{Screen, gst_test, private_kb, process_status, pump_for};

fn open_files() -> u64 {
    fs::read_dir("/proc/self/fd").expect("files").count() as u64
}

// One arena, because the allocator otherwise keeps memory for every thread there was.
gst_test!(
    a_thousand_rounds_stay_flat,
    ["MALLOC_ARENA_MAX" = "1"],
    |dir| {
        let rounds: usize = std::env::var("MARA_VIDEO_TEST_ROUNDS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(1000);
        let mut memory = Vec::new();
        let (mut threads, mut files) = (0, 0);
        for round in 1..=rounds {
            let screen = Screen::open(dir.join("timecode.mkv"));
            screen.expect_state(PlaybackState::Ready);
            drop(screen);
            if round % (rounds / 10) == 0 {
                pump_for(Duration::from_millis(200));
                memory.push(private_kb());
                if memory.len() == 1 {
                    (threads, files) = (process_status("Threads:"), open_files());
                }
            }
        }
        eprintln!("private KB at every tenth: {memory:?}");
        // GLib keeps some finished threads for reuse.
        assert!(process_status("Threads:") <= threads + 3);
        assert_eq!(open_files(), files);
        // The heap grows in steps of up to 4 MB, as it does for the same rounds without Mara. A
        // pipeline or picture lost per round would be far more.
        let least = |part: &[u64]| part.iter().copied().min().unwrap_or(0);
        let growth = least(&memory[7..]).saturating_sub(least(&memory[3..6]));
        assert!(growth < 6 * 1024, "{growth} KB more: {memory:?}");
    }
);

gst_test!(
    every_object_is_released,
    [
        "GST_TRACERS" = "leaks",
        "GST_LEAKS_TRACER_SIG" = "1",
        "GST_DEBUG" = "GST_TRACER:7",
        "GST_DEBUG_NO_COLOR" = "1"
    ],
    |dir| {
        // The tracer writes to standard error, which is ours alone in this process.
        let path = std::env::temp_dir().join(format!("mara-leaks-{}", std::process::id()));
        let file = fs::File::create(&path).expect("file");
        // SAFETY: keeps the old descriptor to restore it, and both stay open.
        let old = unsafe {
            let old = libc::dup(2);
            libc::dup2(file.as_raw_fd(), 2);
            old
        };
        let bytes = fs::read(dir.join("h264_aac.mp4")).expect("clip");
        let clips = [
            MediaInput::path(dir.join("rotated.mp4")),
            MediaInput::bytes(bytes),
            MediaInput::path(dir.join("mpeg4_mp3.mkv")),
        ];
        let twice = [0, 1].map(|_| {
            for round in 0..12 {
                let screen = Screen::new();
                let strict = round % 4 == 3;
                screen.player.set_strict_licenses(strict).expect("closed");
                screen.player.open(clips[round % 3].clone()).expect("open");
                screen.player.play();
                pump_for(Duration::from_millis(150));
                screen.player.seek(Duration::from_millis(900));
                screen.player.set_speed(1.5);
                pump_for(Duration::from_millis(50 * (round as u64 % 4)));
                let kept = screen.picture();
                drop(screen);
                pump_for(Duration::from_millis(50));
                drop(kept);
            }
            pump_for(Duration::from_millis(500));
            let before = fs::read_to_string(&path).expect("log").len();
            // SAFETY: the tracer handles this signal by listing what is alive.
            unsafe { libc::raise(libc::SIGUSR1) };
            pump_for(Duration::from_millis(500));
            let log = fs::read_to_string(&path).expect("log");
            let mut alive = BTreeMap::<String, usize>::new();
            for line in log[before..].lines() {
                if let Some((_, rest)) = line.split_once("object-alive, type-name=(string)") {
                    let kind = rest.split(',').next().unwrap_or(rest);
                    *alive.entry(kind.to_owned()).or_default() += 1;
                }
            }
            alive
        });
        // SAFETY: undoes the redirection above.
        unsafe { libc::dup2(old, 2) };
        fs::remove_file(&path).expect("remove");
        eprintln!("alive after 12 rounds: {:?}", twice[0]);
        assert!(twice[0].contains_key("GstCaps"), "the tracer is silent");
        assert_eq!(twice[0], twice[1], "after 12 and after 24 rounds");
        for kind in [
            "GstPlayBin",
            "GstBus",
            "GstBuffer",
            "GstSample",
            "GstMessage",
            "GstEvent",
        ] {
            assert!(!twice[0].contains_key(kind), "{kind}");
        }
    }
);
