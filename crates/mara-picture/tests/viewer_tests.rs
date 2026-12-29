use mara_picture::{ImageViewer, image_viewer};
use mara_reactive::Scope;
use mara_scene::host::WindowContent;
use mara_scene::{Brush, Image, ImageId, Op};
use mara_testing::{TestApp, role, role_name};
use mara_types::{
    Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, Rect, WindowEvent,
};
use mara_ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn test_image(w: u32, h: u32) -> Image {
    let pixels = vec![0xFF22_88EE; (w * h) as usize];
    Image::new(ImageId(500), (w, h), 1, pixels).with_opaque(true)
}

#[test]
fn viewer_opens_zooms_pans_and_closes_with_motion() {
    let slot: Rc<RefCell<Option<ImageViewer>>> = Rc::new(RefCell::new(None));
    let slot_view = Rc::clone(&slot);
    let mut app = TestApp::builder()
        .size(400.0, 300.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let v = ImageViewer::new(cx);
            *slot_view.borrow_mut() = Some(v.clone());
            column().full().child(image_viewer(v))
        });

    let viewer = slot.borrow_mut().take().unwrap();
    assert!(!viewer.is_open());

    // Open with a thumbnail rect; animates over 150 ms then settles Idle.
    viewer.open(
        test_image(800, 600),
        Some(Rect::new(20.0, 20.0, 80.0, 60.0)),
    );
    app.advance(16);
    assert!(viewer.is_open());
    app.advance(250);
    app.assert_idle();
    // Fit zoom for 800x600 inside 400x300 is 0.5.
    assert!((viewer.zoom() - 0.5).abs() < 0.01);
    // Center pixel is the opened image (0x22, 0x88, 0xEE).
    let center = app.pixels().rgba_at(200, 150);
    assert_eq!((center[0], center[1], center[2]), (0x22, 0x88, 0xEE));

    // Pinch zoom around pointer keeps focal point stable and raises zoom.
    viewer.pinch(2.0, Point::new(200.0, 150.0));
    app.advance(16);
    assert!((viewer.zoom() - 1.0).abs() < 0.01);

    // Drag pan moves the image and inertia settles back to Idle.
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Down(PointerButton::Primary),
        PointerType::Mouse,
        Point::new(200.0, 150.0),
        Default::default(),
    )));
    std::thread::sleep(std::time::Duration::from_millis(8));
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Move,
        PointerType::Mouse,
        Point::new(160.0, 130.0),
        Default::default(),
    )));
    app.ui_mut().handle(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        PointerEventKind::Up(PointerButton::Primary),
        PointerType::Mouse,
        Point::new(160.0, 130.0),
        Default::default(),
    )));
    app.advance(16);
    assert!(viewer.pan().x < -20.0);
    app.advance(1200);
    app.assert_idle();

    // Double-click resets back to fit zoom.
    app.double_click(role(Role::Dialog));
    app.advance(16);
    assert!((viewer.zoom() - 0.5).abs() < 0.01);

    // Keyboard zoom in, 100%, fit, Escape close.
    app.key("=");
    app.advance(16);
    assert!(viewer.zoom() > 0.55);
    app.key("1");
    app.advance(16);
    assert!((viewer.zoom() - 1.0).abs() < 0.01);
    app.key("ArrowLeft");
    app.advance(16);
    assert!(viewer.pan().x > 0.0);
    app.key("0");
    app.advance(16);
    assert!((viewer.zoom() - 0.5).abs() < 0.01);

    // Escape closes with close motion back to thumbnail and settles Idle.
    app.key("Escape");
    app.advance(250);
    assert!(!viewer.is_open());
    app.assert_idle();
}

const COLOR: [u8; 3] = [0x22, 0x88, 0xEE];

fn png_bytes(w: u32, h: u32) -> Arc<[u8]> {
    let rgb = COLOR.repeat((w * h) as usize);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(&rgb).expect("png data");
    drop(writer);
    out.into()
}

fn viewer_app() -> (TestApp, ImageViewer) {
    let slot: Rc<RefCell<Option<ImageViewer>>> = Rc::default();
    let slot_view = Rc::clone(&slot);
    let app = TestApp::builder()
        .size(400.0, 300.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let viewer = ImageViewer::new(cx);
            *slot_view.borrow_mut() = Some(viewer.clone());
            column().full().bg(Color::WHITE).child(image_viewer(viewer))
        });
    let viewer = slot.borrow_mut().take().expect("viewer");
    (app, viewer)
}

fn wait_for(app: &mut TestApp, mut done: impl FnMut(&TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.advance(20);
        if done(app) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn rgb_at(app: &TestApp, x: u32, y: u32) -> [u8; 3] {
    let [r, g, b, _] = app.pixels().rgba_at(x, y);
    [r, g, b]
}

#[test]
fn viewer_decodes_bytes_and_paths_itself() {
    let (mut app, viewer) = viewer_app();
    viewer.open(png_bytes(200, 100), None);
    assert!(viewer.is_loading());
    wait_for(&mut app, |_| !viewer.is_loading());
    app.advance(300);
    assert_eq!(viewer.error(), None);
    // 200x100 fits at its own size: blue in the middle, scrim above it.
    assert_eq!(rgb_at(&app, 200, 150), COLOR);
    assert_ne!(rgb_at(&app, 200, 60), COLOR);
    app.assert_idle();

    let path = std::env::temp_dir().join(format!("mara-viewer-{}.png", std::process::id()));
    std::fs::write(&path, &png_bytes(100, 100)[..]).expect("write");
    viewer.close();
    app.advance(300);
    viewer.open(path.clone(), Some(Rect::new(10.0, 10.0, 20.0, 20.0)));
    wait_for(&mut app, |_| !viewer.is_loading());
    app.advance(400);
    assert_eq!(rgb_at(&app, 200, 150), COLOR);
    app.assert_idle();
    std::fs::remove_file(&path).ok();
}

#[test]
fn viewer_says_when_the_picture_cannot_be_opened_and_can_be_left() {
    let (mut app, viewer) = viewer_app();
    viewer.open(Arc::<[u8]>::from(&b"not a picture"[..]), None);
    wait_for(&mut app, |_| viewer.error().is_some());
    app.advance(300);
    assert!(app.tree().contains("Could not open the picture"));
    app.click_at(100.0, 100.0);
    app.advance(300);
    assert!(!viewer.is_open());
}

#[test]
fn the_close_button_and_a_click_beside_the_picture_close_the_viewer() {
    let (mut app, viewer) = viewer_app();
    viewer.open(test_image(100, 100), None);
    app.advance(300);
    // A click on the picture stays.
    app.click_at(200.0, 150.0);
    app.advance(300);
    assert!(viewer.is_open());
    // A drag across the scrim pans and stays.
    app.drag((20.0, 20.0), (60.0, 60.0));
    app.advance(300);
    assert!(viewer.is_open());
    app.click_at(20.0, 280.0);
    app.advance(300);
    assert!(!viewer.is_open());

    viewer.open(test_image(400, 300), None);
    app.advance(300);
    app.click(role_name(Role::Button, "Close"));
    app.advance(300);
    assert!(!viewer.is_open());

    // The keyboard reaches the button too.
    viewer.open(test_image(400, 300), None);
    app.advance(300);
    app.key("Tab");
    app.key("Enter");
    app.advance(300);
    assert!(!viewer.is_open());
}

/// A named pipe holds the decoder until something is written into it.
#[cfg(unix)]
#[test]
fn a_slow_decode_shows_a_turning_spinner_after_a_moment_and_stays_usable() {
    let (mut app, viewer) = viewer_app();
    let pipe = std::env::temp_dir().join(format!("mara-viewer-pipe-{}", std::process::id()));
    std::fs::remove_file(&pipe).ok();
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.is_ok_and(|status| status.success()), "mkfifo");

    viewer.open(pipe.clone(), None);
    app.advance(16);
    let dots = |app: &TestApp| -> Vec<f32> {
        app.scene()
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Rect(r) if r.shape.rect.width == 6.0 => match &r.brush {
                    Brush::Solid(color) => Some(color.a),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    };
    assert_eq!(dots(&app), [], "nothing flashes for a quick decode");
    app.advance(250);
    let first = dots(&app);
    assert_eq!(first.len(), 8);
    app.advance(95);
    assert_ne!(dots(&app), first, "the bright dot moves on");
    viewer.pinch(2.0, Point::new(200.0, 150.0));
    assert!(viewer.is_loading());
    app.key("Escape");
    app.advance(300);
    assert!(!viewer.is_open());
    app.assert_idle();

    // Let the decoder go: it reads an empty file.
    drop(std::fs::OpenOptions::new().write(true).open(&pipe));
    std::fs::remove_file(&pipe).ok();
}
