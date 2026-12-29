//! A video tile: frames pushed from a thread, a placeholder while the camera
//! is off, and a border as the speaking line.

use mara::prelude::*;
use mara::ui::{ImageFit, VideoFrame, VideoPlane, VideoSource};
use std::thread;
use std::time::Duration;

/// One gray picture, as a decoder would hand it over: NV12 planes.
pub fn frame(level: u8) -> Option<VideoFrame> {
    let (width, height) = (320, 180);
    let luma = VideoPlane::new(vec![level; 320 * 180], 320);
    let chroma = VideoPlane::new(vec![128; 320 * 90], 320);
    VideoFrame::nv12(width, height, luma, chroma).ok()
}

pub fn view(cx: Scope) -> Element {
    let camera = VideoSource::new();
    let speaking = cx.signal(false);
    let source = camera.clone();
    let off = camera.clone();

    column()
        .padding(24.0)
        .gap(12.0)
        .child(
            video(&camera)
                .fit(ImageFit::Cover)
                .width(320.0)
                .height(180.0)
                .radius(12.0)
                .bg(Color::hex(0xe2e8f0))
                .mirror(true)
                .placeholder(column().grow(1.0).center().child("Camera off"))
                .border_rx(move || match speaking.get() {
                    true => (2.0, Color::hex(0x2fd39a)),
                    false => (2.0, Color::TRANSPARENT),
                }),
        )
        .child(button("Start camera").primary().on_click(move || {
            let producer = source.clone();
            speaking.set(true);
            thread::spawn(move || {
                // Pushing never blocks on the screen: the newest picture wins.
                for level in (40..200).step_by(4) {
                    let Some(picture) = frame(level) else { return };
                    producer.push(picture);
                    thread::sleep(Duration::from_millis(33));
                }
            });
        }))
        .child(button("Turn camera off").on_click(move || {
            speaking.set(false);
            off.clear();
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Video").size(368.0, 320.0), view)
        .run()
}
