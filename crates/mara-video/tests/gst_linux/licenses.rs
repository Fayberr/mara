//! Strict mode, and files of which only a part can be decoded.

use mara_video::{MediaInput, PlaybackError, PlaybackState};

use crate::support::{Screen, color_name, gst_test};

fn open_strict(path: std::path::PathBuf) -> Screen {
    let screen = Screen::new();
    screen
        .player
        .set_strict_licenses(true)
        .expect("not open yet");
    screen.player.open(MediaInput::path(path)).expect("open");
    screen
}

fn format_error(screen: &Screen) -> String {
    match screen.player.error().get_untracked() {
        Some(PlaybackError::UnsupportedFormat { detail }) => detail,
        other => panic!("expected a missing format, got {other:?}"),
    }
}

gst_test!(strict_mode_plays_what_free_decoders_can, |dir| {
    let screen = open_strict(dir.join("vp9_opus.webm"));
    assert_eq!(color_name(&screen.expect_picture()), "green");
    screen.player.play();
    screen.expect_state(PlaybackState::Ended);
    assert_eq!(screen.player.error().get_untracked(), None);
});

gst_test!(strict_mode_leaves_out_gpl_sound, |dir| {
    for clip in ["vp9_aac.mkv", "h264_aac.mp4"] {
        let screen = open_strict(dir.join(clip));
        // One picture from the decoder for VP9, and one from OpenH264.
        screen.expect_picture();
        screen.player.play();
        screen.expect_state(PlaybackState::Ended);
        let detail = format_error(&screen);
        eprintln!("{clip}: {detail}");
        assert!(
            detail.contains("AAC") && detail.contains("license"),
            "{detail}"
        );
    }
});

gst_test!(strict_mode_leaves_out_a_gpl_picture, |dir| {
    let screen = open_strict(dir.join("mpeg4_mp3.mkv"));
    screen.player.play();
    screen.expect_state(PlaybackState::Ended);
    assert!(screen.picture().is_none());
    assert!(format_error(&screen).contains("MPEG-4"));
});

gst_test!(strict_mode_fails_when_nothing_is_left, |dir| {
    let screen = open_strict(dir.join("mpeg4.mkv"));
    screen.expect_state(PlaybackState::Error);
    let detail = format_error(&screen);
    eprintln!("{detail}");
    assert!(
        detail.contains("MPEG-4") && detail.contains("license"),
        "{detail}"
    );
    // The same file plays without the restriction.
    let screen = Screen::open(dir.join("mpeg4.mkv"));
    assert_eq!(color_name(&screen.expect_picture()), "green");
});

// Another kind of pipeline, whose choice of decoders nobody could refuse.
gst_test!(
    strict_mode_refuses_a_pipeline_it_cannot_control,
    ["USE_PLAYBIN3" = "1"],
    |dir| {
        let screen = open_strict(dir.join("mpeg4.mkv"));
        screen.expect_state(PlaybackState::Error);
        assert!(screen.picture().is_none());
    }
);

gst_test!(strict_mode_cannot_change_after_opening, |dir| {
    let screen = Screen::open(dir.join("vp9_opus.webm"));
    assert!(screen.player.set_strict_licenses(true).is_err());
    assert!(!screen.player.strict_licenses());
    screen.player.close();
    assert!(screen.player.set_strict_licenses(true).is_err());
});

gst_test!(a_subtitle_track_without_decoder_is_a_warning, |dir| {
    let screen = Screen::open(dir.join("subtitle.mkv"));
    assert_eq!(color_name(&screen.expect_picture()), "green");
    screen.player.play();
    screen.expect_state(PlaybackState::Ended);
    eprintln!("{:?}", screen.player.error().get_untracked());
});
