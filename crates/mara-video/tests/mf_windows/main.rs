//! Media Foundation playback without a window or audible output.

#![cfg(windows)]

mod cases;
mod faults;
mod network;
mod support;

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn run(name: &str) {
    let Some(dir) = std::env::var_os("MARA_VIDEO_TEST_MEDIA").map(PathBuf::from) else {
        assert!(
            std::env::var_os("MARA_VIDEO_REQUIRE_MF").is_none(),
            "set MARA_VIDEO_TEST_MEDIA to the generated clips"
        );
        eprintln!("skipped: set MARA_VIDEO_TEST_MEDIA to the generated clips");
        return;
    };
    if std::env::var_os("MARA_VIDEO_TEST_CHILD").is_some_and(|child| child == name) {
        let scratch = std::env::temp_dir().join(format!("mara-mf-{}-{name}", std::process::id()));
        std::fs::create_dir(&scratch).expect("test scratch directory");
        let known = cases::CASES.iter().find(|(key, _)| *key == name);
        let case = match name {
            "no_device" => cases::no_device,
            "sound_clock" => faults::sound_clock,
            _ => known.expect("known test").1,
        };
        let result = std::panic::catch_unwind(|| case(&dir, &scratch));
        std::fs::remove_dir_all(scratch).expect("remove test scratch");
        match result {
            Ok(summary) => println!("{summary}"),
            Err(failure) => std::panic::resume_unwind(failure),
        }
        return;
    }
    let sink = match name {
        "no_device" => "none".into(),
        // The real device. The test sets the volume to 0 before it opens.
        "sound_clock" => "device".into(),
        _ => std::env::var_os("MARA_VIDEO_AUDIO_SINK")
            .filter(|sink| sink == "silent")
            .unwrap_or_else(|| "fakesink".into()),
    };
    let mut child = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--include-ignored"])
        .env("MARA_VIDEO_TEST_CHILD", name)
        .env("MARA_VIDEO_AUDIO_SINK", sink)
        .spawn()
        .expect("start test");
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(status) = child.try_wait().expect("test status") {
            assert!(status.success(), "{name}: {status}");
            return;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{name} timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

macro_rules! mf_test {
    ($($name:ident),* $(,)?) => { $(
        #[test]
        fn $name() {
            run(stringify!($name));
        }
    )* };
}

mf_test!(
    playback,
    audio_only,
    inputs,
    hostile_files,
    any_moment,
    hidden_and_loop,
    cancel_network_open,
    slow_network,
    network_without_ranges,
    trickling_network,
    installed_formats,
    transport_stream,
    uneven_tracks,
    many_players,
    no_device
);

#[test]
#[ignore = "plays a minute on the default sound device, at volume 0"]
fn sound_clock() {
    run("sound_clock");
}

#[test]
fn unopened_player_loads_no_media_modules() {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::core::w;

    let screen = support::Screen::new();
    // Media Foundation cannot tell licenses, so strict mode refuses before it loads.
    screen
        .player
        .set_strict_licenses(true)
        .expect("before open");
    let opened = screen.player.open(mara_video::MediaInput::path("clip.mp4"));
    assert!(
        matches!(opened, Err(mara_video::PlaybackError::Unsupported { .. })),
        "{opened:?}"
    );
    // SAFETY: queries existing module references without loading or retaining any.
    let loaded = unsafe {
        [w!("mfplat.dll"), w!("mfreadwrite.dll"), w!("d3d11.dll")]
            .into_iter()
            .any(|name| GetModuleHandleW(name).is_ok())
    };
    assert!(!loaded, "a playback library loaded before open");
}
