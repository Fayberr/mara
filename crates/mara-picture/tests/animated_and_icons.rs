use mara_picture::{animated_picture, icon, svg_icon};
use mara_reactive::Scope;
use mara_scene::Op;
use mara_scene::host::{Wakeup, WindowContent};
use mara_testing::{TestApp, test_id};
use mara_types::{Color, WindowEvent};
use mara_ui::prelude::*;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn two_frame_gif(delay_cs: u16) -> Arc<[u8]> {
    // Palette 0 = red, 1 = green.
    let palette = [255, 0, 0, 0, 255, 0];
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, 2, 2, &palette).expect("gif header");
        enc.set_repeat(gif::Repeat::Infinite).expect("gif repeat");
        for idx in [0u8, 1u8] {
            let frame = gif::Frame {
                delay: delay_cs,
                dispose: gif::DisposalMethod::Keep,
                width: 2,
                height: 2,
                buffer: Cow::Owned(vec![idx; 4]),
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).expect("gif frame");
        }
    }
    out.into()
}

fn wait_for_image(app: &mut TestApp) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.advance(16);
        if app
            .scene()
            .ops()
            .iter()
            .any(|op| matches!(op, Op::Image(_)))
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("animated picture never loaded");
}

#[test]
fn animated_picture_uses_wakeup_at_and_pauses_on_occlusion_and_hidden() {
    let gif_bytes = two_frame_gif(12); // 120 ms per frame
    let visible_slot = std::rc::Rc::new(std::cell::Cell::new(None));
    let vs = std::rc::Rc::clone(&visible_slot);

    let mut app = TestApp::builder()
        .size(100.0, 100.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let vis = cx.signal(true);
            vs.set(Some(vis));
            animated_picture(Arc::clone(&gif_bytes))
                .size(64.0)
                .visible_rx(vis)
                .alt("Red-green blinker")
        });

    wait_for_image(&mut app);

    // Must schedule an exact Wakeup::At, never NextFrame.
    match app.wakeup() {
        Wakeup::At(_) => {}
        other => panic!("expected Wakeup::At, got {other:?}"),
    }
    assert_eq!(app.pixels().rgba_at(32, 32), [255, 0, 0, 255]);

    // Advance past one frame delay -> green frame.
    app.advance(130);
    assert_eq!(app.pixels().rgba_at(32, 32), [0, 255, 0, 255]);
    assert!(matches!(app.wakeup(), Wakeup::At(_)));

    // Occlude window -> animation pauses and window becomes Idle.
    app.ui_mut().handle(WindowEvent::Occluded(true));
    app.advance(16);
    assert_eq!(app.wakeup(), Wakeup::Idle);

    // Un-occlude window -> animation resumes with Wakeup::At.
    app.ui_mut().handle(WindowEvent::Occluded(false));
    app.advance(16);
    assert!(matches!(app.wakeup(), Wakeup::At(_)));

    // Hide element -> animation pauses immediately and becomes Idle.
    visible_slot.get().unwrap().set(false);
    app.advance(16);
    assert_eq!(app.wakeup(), Wakeup::Idle);
}

#[test]
fn animated_picture_pauses_when_scrolled_out_of_view() {
    let gif_bytes = two_frame_gif(10); // 100 ms per frame
    let mut app = TestApp::builder()
        .size(120.0, 120.0)
        .verify_damage(false)
        .build(move |_| {
            column()
                .width(120.0)
                .height(120.0)
                .overflow(Overflow::Scroll)
                .test_id("scroll-area")
                .child(
                    animated_picture(Arc::clone(&gif_bytes))
                        .size(64.0)
                        .shrink(0.0),
                )
                .child(column().height(600.0).shrink(0.0))
        });

    wait_for_image(&mut app);
    assert!(matches!(app.wakeup(), Wakeup::At(_)));

    // Scroll far past the animated picture (negative y scrolls down).
    app.scroll(test_id("scroll-area"), (0.0, -400.0));
    // Advance past the scrollbar auto-hide timer; the animation itself must stay paused.
    app.advance(1500);
    assert!(
        !app.scene()
            .ops()
            .iter()
            .any(|op| matches!(op, Op::Image(_)))
    );
    assert_eq!(app.wakeup(), Wakeup::Idle);

    // Scroll back into view -> resumes waking with Wakeup::At.
    app.scroll(test_id("scroll-area"), (0.0, 400.0));
    app.advance(16);
    assert!(
        app.scene()
            .ops()
            .iter()
            .any(|op| matches!(op, Op::Image(_)))
    );
    assert!(matches!(app.wakeup(), Wakeup::At(_)));
}

#[test]
fn animated_picture_honors_reduced_motion_and_plays_on_click() {
    let gif_bytes = two_frame_gif(10); // 100 ms per frame
    let mut app = TestApp::builder()
        .size(100.0, 100.0)
        .reduced_motion(true)
        .verify_damage(false)
        .build(move |_| {
            animated_picture(Arc::clone(&gif_bytes))
                .size(64.0)
                .alt("Reduced motion gif")
        });

    wait_for_image(&mut app);
    // First frame shown, paused (Idle).
    assert_eq!(app.wakeup(), Wakeup::Idle);
    assert_eq!(app.pixels().rgba_at(10, 10), [255, 0, 0, 255]);

    // Click to play -> wakes with Wakeup::At and advances to frame 1 (green).
    app.click_at(32.0, 32.0);
    app.advance(16);
    assert!(matches!(app.wakeup(), Wakeup::At(_)));
    app.advance(120);
    assert_eq!(app.pixels().rgba_at(10, 10), [0, 255, 0, 255]);
}

#[test]
fn icon_and_svg_icon_render_real_colored_pixels() {
    let svg = r##"
        <svg viewBox="0 0 24 24" fill="currentColor">
            <rect x="2" y="2" width="20" height="20" rx="2" />
        </svg>
    "##;
    let app = TestApp::builder().size(120.0, 60.0).build(move |_| {
        row()
            .gap(8.0)
            .padding(8.0)
            .child(svg_icon(svg).size(32.0).color(Color::rgb8(255, 0, 0)))
            .child(
                icon("M2 2 L22 2 L22 22 L2 22 Z")
                    .view_box(0.0, 0.0, 24.0, 24.0)
                    .size(32.0)
                    .color(Color::rgb8(0, 0, 255)),
            )
    });

    // Left icon uses currentColor red.
    assert_eq!(app.pixels().rgba_at(24, 24), [255, 0, 0, 255]);
    // Right icon uses currentColor blue.
    assert_eq!(app.pixels().rgba_at(64, 24), [0, 0, 255, 255]);
}
