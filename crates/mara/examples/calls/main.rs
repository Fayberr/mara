//! A test load for the framework, not what Mara is for (see `docs/VISION.md`).
//!
//! A call screen: tiles of moving test pictures with names and a speaking
//! line, one large picture with a strip, and controls on glass over them.
//!
//! `cargo run --release -p mara --example calls` opens it. Options:
//! `--dark`, `--tiles 1|4|9|25`, `--speaker`, and
//! `--snapshot calls.png [scale]` to render without a window.
//! `--bench` measures both tiers without a window, see `bench.rs`.

mod bench;
mod feed;
mod icons;
mod view;

#[cfg(test)]
mod tests;

use mara::prelude::*;
use mara_testing::TestApp;
use std::error::Error;
use std::time::Duration;

const WIDTH: f32 = 1280.0;
const HEIGHT: f32 = 800.0;
/// Test pictures are generated at this size.
const PICTURE: (u32, u32) = (640, 360);
/// Pictures in one loop.
const LOOP: u32 = 48;

/// The command line.
struct Options {
    dark: bool,
    layout: usize,
}

fn options(args: &[String]) -> Options {
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    let tiles = after("--tiles").and_then(|v| v.parse::<usize>().ok());
    let layout = if args.iter().any(|a| a == "--speaker") {
        view::SPEAKER_VIEW
    } else {
        view::GRIDS
            .iter()
            .position(|&(count, _)| Some(count) == tiles)
            .unwrap_or(2)
    };
    Options {
        dark: args.iter().any(|a| a == "--dark"),
        layout,
    }
}

fn theme(dark: bool) -> Theme {
    if dark { Theme::dark() } else { Theme::light() }
}

/// The screen without a window, showing the picture of `tick`.
fn still(dark: bool, layout: usize, scale: f32) -> (TestApp, feed::Feed) {
    let feed = view::feed(feed::loops(PICTURE.0, PICTURE.1, LOOP));
    let shown = feed.clone();
    let mut app = TestApp::builder()
        .size(WIDTH, HEIGHT)
        .scale(scale)
        .build(move |cx| {
            let call = view::Call::new(cx, &shown, layout);
            let theme = cx.signal(theme(dark));
            themed(theme, move |cx| view::view(cx, call.clone()))
        });
    feed.push(9, Duration::from_millis(150));
    app.advance(16);
    (app, feed)
}

fn snapshot(path: &str, options: &Options, scale: f32) -> Result<(), Box<dyn Error>> {
    let (mut app, _feed) = still(options.dark, options.layout, scale);
    app.render();
    app.pixels().save(std::path::Path::new(path))?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = options(&args);
    if args.first().is_some_and(|a| a == "--snapshot") {
        let path = args.get(1).ok_or("--snapshot needs a path")?;
        let scale = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(1.0);
        return snapshot(path, &options, scale);
    }
    if args.first().is_some_and(|a| a == "--bench") {
        return bench::run(&args[1..]);
    }
    let feed = view::feed(feed::loops(PICTURE.0, PICTURE.1, LOOP));
    feed.clone().spawn();
    let window = Window::new("Calls")
        .size(WIDTH, HEIGHT)
        .min_size(720.0, 480.0);
    App::new()
        .window(window, move |cx| {
            let call = view::Call::new(cx, &feed, options.layout);
            let theme = cx.signal(theme(options.dark));
            themed(theme, move |cx| view::view(cx, call.clone()))
        })
        .run()?;
    Ok(())
}
