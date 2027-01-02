//! Minimal video player example using `mara::video`.
//!
//! Run with a file path as argument (or `MARA_VIDEO_FILE`):
//! `cargo run -p mara --features video --example video_player -- clip.mp4`

use std::time::Duration;

use mara::prelude::*;
use mara::video::{MediaInput, PlaybackState, VideoPlayer};

fn format_time(d: Duration) -> String {
    let secs = d.as_secs();
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn find_media_arg() -> Option<String> {
    if let Ok(path) = std::env::var("MARA_VIDEO_FILE")
        && !path.is_empty()
    {
        return Some(path);
    }
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg.starts_with("--") {
            // Skip known flag values when run under mara-headless.
            if !arg.contains('=')
                && matches!(
                    arg.as_str(),
                    "--snap" | "--size" | "--at" | "--frames" | "--fps" | "--backend" | "--scale"
                )
            {
                let _ = args.next();
            }
            continue;
        }
        return Some(arg);
    }
    None
}

fn view(cx: Scope) -> Element {
    let player = VideoPlayer::new(cx);
    if let Some(path) = find_media_arg() {
        let _ = player.open(MediaInput::path(path));
        if std::env::var_os("MARA_VIDEO_AUTOPLAY").is_some_and(|v| v != "0") {
            player.play();
        }
    }
    if let Ok(ms) = std::env::var("MARA_VIDEO_SEEK_MS")
        && let Ok(ms) = ms.parse::<u64>()
    {
        player.seek(Duration::from_millis(ms));
    }

    let state = player.state();
    let position = player.position();
    let duration = player.duration();
    let error = player.error();
    let toggle_play = player.clone();
    let toggle_pause = player.clone();

    column()
        .grow(1.0)
        .bg(Color::hex(0x0f172a))
        .padding(16.0)
        .gap(12.0)
        .child(
            video(&player.source())
                .grow(1.0)
                .width(pct(100.0))
                .fit(ImageFit::Contain)
                .radius(8.0)
                .bg(Color::hex(0x020617))
                .placeholder(
                    column()
                        .grow(1.0)
                        .center()
                        .child(text("No video frame").color(Color::hex(0x94a3b8))),
                ),
        )
        .child(
            row()
                .gap(12.0)
                .align(Align::Center)
                .child(show_else(
                    move || state.get() == PlaybackState::Playing,
                    move |_| {
                        let p = toggle_pause.clone();
                        button("Pause").on_click(move || p.pause())
                    },
                    move |_| {
                        let p = toggle_play.clone();
                        button("Play").on_click(move || p.play())
                    },
                ))
                .child(
                    text_rx(move || {
                        let pos = format_time(position.get());
                        match duration.get() {
                            Some(dur) => format!("{pos} / {}", format_time(dur)),
                            None => pos,
                        }
                    })
                    .color(Color::hex(0xe2e8f0)),
                )
                .child(
                    text_rx(move || match error.get() {
                        Some(err) => err.to_string(),
                        None => String::new(),
                    })
                    .color(Color::hex(0xf87171)),
                ),
        )
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Video Player").size(680.0, 460.0), view)
        .run()
}
