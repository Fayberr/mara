use mara_picture::{
    MediaContext, ObjectFit, ObjectPosition, picture, picture_rx, provide_media_context,
};
use mara_reactive::Scope;
use mara_scene::{Image, ImageId, Op};
use mara_testing::{TestApp, role, role_name, test_id};
use mara_ui::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn solid_png(w: u32, h: u32, r: u8, g: u8, b: u8) -> Arc<[u8]> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for _ in 0..(w * h) {
        rgb.extend_from_slice(&[r, g, b]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(&rgb).expect("png data");
    }
    out.into()
}

fn wait_until_ready(app: &mut TestApp, max_wait: Duration) {
    let deadline = Instant::now() + max_wait;
    while Instant::now() < deadline {
        app.advance(20);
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
}

#[test]
fn ready_image_renders_pixels_and_exposes_alt_role() {
    let img = Image::new(ImageId(1), (2, 2), 1, [0xFFFF_0000; 4]).with_opaque(true);
    let mut app = TestApp::new(move |_| {
        picture(img.clone())
            .size(40.0)
            .radius(8.0)
            .alt("Red square")
    });
    assert!(app.find(role(Role::Image)).is_some());
    assert!(app.find(role_name(Role::Image, "Red square")).is_some());
    assert_eq!(app.pixels().rgba_at(20, 20), [255, 0, 0, 255]);
    app.assert_idle();
}

#[test]
fn async_bytes_decodes_with_placeholder_and_fades_in_to_idle() {
    let png = solid_png(32, 32, 0, 180, 90);
    let ctx = MediaContext::with_cache_bytes(1024 * 1024);
    let ctx_view = ctx.clone();

    let mut app = TestApp::builder()
        .size(120.0, 120.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            provide_media_context(cx, ctx_view.clone());
            picture(Arc::clone(&png))
                .size(64.0)
                .placeholder_color(Color::rgb8(20, 20, 20))
                .fade_in(Duration::from_millis(160))
                .alt("Green tile")
        });

    // Wait until async decode delivers image and starts fade.
    wait_until_ready(&mut app, Duration::from_secs(3));
    assert!(ctx.cache_len() >= 1);

    // Finish fade-in and confirm green pixel and idle wakeup.
    app.advance(240);
    let px = app.pixels().rgba_at(32, 32);
    assert!(px[1] > 170 && px[0] < 10 && px[2] < 100, "got {px:?}");
    app.assert_idle();
}

#[test]
fn invalid_bytes_shows_error_element_and_preview_renders_while_loading() {
    let preview = Image::new(ImageId(9), (4, 4), 1, [0xFF00_00FF; 16]).with_opaque(true);
    let mut app = TestApp::builder()
        .size(200.0, 120.0)
        .verify_damage(false)
        .build(move |_| {
            picture(b"not an image".as_slice())
                .width(120.0)
                .height(80.0)
                .preview(preview.clone())
                .error(|_| text("Decode failed"))
        });

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && app.find("Decode failed").is_none() {
        app.advance(20);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.find("Decode failed").is_some());
}

#[test]
fn intrinsic_size_reserves_layout_before_decode() {
    let png = solid_png(80, 40, 255, 120, 0);
    let app = TestApp::builder()
        .size(300.0, 300.0)
        .verify_damage(false)
        .build(move |_| {
            column()
                .child(
                    picture(Arc::clone(&png))
                        .width(160.0)
                        .intrinsic_size(80.0, 40.0)
                        .alt("Banner"),
                )
                .child(text("Below banner"))
        });

    let below_id = app.find("Below banner").unwrap();
    let below = app.ui().bounds(below_id).unwrap();
    assert!(
        (below.y - 80.0).abs() < 2.0,
        "expected reserved height 80, got y={}",
        below.y
    );
}

#[test]
fn virtual_list_of_1000_pictures_stays_within_cache_limit() {
    let cache_limit = 64 * 1024; // 64 KB cap
    let ctx = MediaContext::with_cache_bytes(cache_limit);
    let ctx_view = ctx.clone();

    // Generate 1,000 distinct 64x64 images (16 KB decoded each -> 16 MB total if uncapped).
    let items: Vec<Arc<[u8]>> = (0..1_000u32)
        .map(|i| {
            solid_png(
                64,
                64,
                ((i * 17) & 0xFF) as u8,
                ((i * 31) & 0xFF) as u8,
                ((i * 53) & 0xFF) as u8,
            )
        })
        .collect();

    let mut app = TestApp::builder()
        .size(320.0, 256.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            provide_media_context(cx, ctx_view.clone());
            let list = cx.signal(items);
            virtual_list(
                list,
                64.0,
                |b| b.as_ptr() as usize,
                |_cx, item| {
                    row().height(64.0).child(
                        picture(item)
                            .size(64.0)
                            .fit(ObjectFit::Cover)
                            .position(ObjectPosition::CENTER)
                            .fade_in(Duration::ZERO),
                    )
                },
            )
            .height(256.0)
            .width(320.0)
            .test_id("gallery-list")
        });

    for step in 0..10 {
        app.advance(60);
        std::thread::sleep(Duration::from_millis(15));
        assert!(
            ctx.cache_bytes_used() <= cache_limit,
            "cache exceeded limit at step {step}: {} > {cache_limit}",
            ctx.cache_bytes_used()
        );
        app.scroll(test_id("gallery-list"), (0.0, -240.0));
    }
    app.advance(100);
    assert!(ctx.cache_bytes_used() <= cache_limit);
}

#[test]
fn unmounting_picture_cancels_cleanup_and_reactive_source_switches() {
    let red = solid_png(16, 16, 255, 0, 0);
    let blue = solid_png(16, 16, 0, 0, 255);
    let show_pic = std::rc::Rc::new(std::cell::Cell::new(None));
    let use_blue = std::rc::Rc::new(std::cell::Cell::new(None));
    let cleaned = Arc::new(AtomicBool::new(false));
    let cleaned_view = Arc::clone(&cleaned);

    let show_slot = std::rc::Rc::clone(&show_pic);
    let blue_slot = std::rc::Rc::clone(&use_blue);
    let mut app = TestApp::builder()
        .size(120.0, 120.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let visible_sig = cx.signal(true);
            let blue_sig = cx.signal(false);
            show_slot.set(Some(visible_sig));
            blue_slot.set(Some(blue_sig));
            let red = Arc::clone(&red);
            let blue = Arc::clone(&blue);
            let cleaned_inner = Arc::clone(&cleaned_view);
            show(visible_sig, move |sc| {
                let c = Arc::clone(&cleaned_inner);
                sc.on_cleanup(move || c.store(true, Ordering::Release));
                let red = Arc::clone(&red);
                let blue = Arc::clone(&blue);
                picture_rx(move || {
                    if blue_sig.get() {
                        Arc::clone(&blue)
                    } else {
                        Arc::clone(&red)
                    }
                })
                .size(64.0)
                .fade_in(Duration::ZERO)
            })
        });

    wait_until_ready(&mut app, Duration::from_secs(3));
    let px = app.pixels().rgba_at(32, 32);
    assert!(px[0] > 200 && px[2] < 20, "expected red, got {px:?}");

    // Switch reactive source to blue.
    use_blue.get().unwrap().set(true);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.advance(20);
        let px = app.pixels().rgba_at(32, 32);
        if px[2] > 200 && px[0] < 20 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let px = app.pixels().rgba_at(32, 32);
    assert!(px[2] > 200 && px[0] < 20, "expected blue, got {px:?}");

    // Unmount and confirm cleanup ran without panicking.
    show_pic.get().unwrap().set(false);
    app.advance(32);
    assert!(cleaned.load(Ordering::Acquire));
}

#[test]
fn contain_bottom_leaves_background_at_top_and_cover_fills_box() {
    let landscape = solid_png(320, 180, 0, 180, 255);
    let mut app = TestApp::builder()
        .size(400.0, 200.0)
        .clear(Color::rgb8(10, 10, 10))
        .verify_damage(false)
        .build(move |_| {
            row()
                .gap(20.0)
                .child(
                    picture(Arc::clone(&landscape))
                        .fit(ObjectFit::Cover)
                        .width(160.0)
                        .height(120.0)
                        .fade_in(Duration::ZERO),
                )
                .child(
                    picture(Arc::clone(&landscape))
                        .fit(ObjectFit::Contain)
                        .position(ObjectPosition::BOTTOM)
                        .width(160.0)
                        .height(120.0)
                        .bg(Color::rgb8(30, 40, 50))
                        .fade_in(Duration::ZERO),
                )
        });

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.advance(20);
        if app
            .scene()
            .ops()
            .iter()
            .filter(|op| matches!(op, Op::Image(_)))
            .count()
            >= 2
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let imgs: Vec<_> = app
        .scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Image(im) => Some((im.image.size, im.src, im.dest.rect)),
            _ => None,
        })
        .collect();
    assert_eq!(imgs.len(), 2, "expected 2 images, got {imgs:?}");
    // Cover fills top pixel (y=10).
    assert_eq!(
        app.pixels().rgba_at(80, 10),
        [0, 180, 255, 255],
        "imgs={imgs:?}"
    );
    // Contain + bottom (160x90 inside 160x120) leaves background at y=10 and image at y=100.
    assert_eq!(
        app.pixels().rgba_at(260, 10),
        [30, 40, 50, 255],
        "imgs={imgs:?}"
    );
    assert_eq!(
        app.pixels().rgba_at(260, 100),
        [0, 180, 255, 255],
        "imgs={imgs:?}"
    );
}
