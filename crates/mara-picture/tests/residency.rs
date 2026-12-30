//! Pictures off screen do not pin memory: beyond the budget of the media
//! context their pixels go, and come back when they are seen again. Their size
//! and place never change.

use mara_media::{DecodeLimits, ImageCache, ImageLoader};
use mara_picture::{MediaContext, PictureSource, picture, picture_rx};
use mara_reactive::{Scope, Signal};
use mara_scene::host::Wakeup;
use mara_scene::{Image, ImageId, Op};
use mara_testing::TestApp;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

/// Every picture is 100 by 60, so 24,000 bytes decoded and five to a view.
const EACH: usize = 100 * 60 * 4;
const HEIGHT: f32 = 60.0;
const VIEW: f32 = 300.0;

fn png_bytes(index: usize) -> Arc<[u8]> {
    let rgb = [
        (index % 8 * 30) as u8,
        (index / 8 % 8 * 30) as u8,
        (index / 64 * 60) as u8,
    ];
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 100, 60);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    let data: Vec<u8> = (0..100 * 60).flat_map(|_| rgb).collect();
    writer.write_image_data(&data).expect("png data");
    writer.finish().expect("png end");
    out.into()
}

fn sources(count: usize) -> Vec<PictureSource> {
    (0..count).map(|i| png_bytes(i).into()).collect()
}

struct Page {
    app: TestApp,
    scroll: ScrollHandle,
}

/// A page that is not virtual: every picture stays mounted. `height` fixes the
/// height of each, or leaves it to the picture.
fn page(media: &MediaContext, sources: Vec<PictureSource>, height: Option<f32>) -> Page {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let media = media.clone();
    let app = TestApp::builder()
        .size(200.0, VIEW)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let scroll = cx.scroll_handle();
            handle.set(Some(scroll));
            column()
                .height(VIEW)
                .overflow(Overflow::Scroll)
                .scrollbar(false)
                .scroll_handle(scroll)
                .children(sources.into_iter().map(|source| {
                    let one = picture(source).context(media.clone()).shrink(0.0);
                    match height {
                        Some(height) => one.height(height),
                        None => one,
                    }
                }))
        });
    Page {
        app,
        scroll: out.get().expect("mounted"),
    }
}

/// The pictures drawn by the current frame, with their opacity.
fn drawn(app: &TestApp) -> Vec<(Image, f32)> {
    app.scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Image(op) => Some((op.image.clone(), op.opacity)),
            _ => None,
        })
        .collect()
}

/// Every decode that was ever drawn, without keeping any of them alive.
#[derive(Default)]
struct Decodes {
    pixels: HashMap<*const u32, Weak<[u32]>>,
    ids: HashSet<ImageId>,
}

impl Decodes {
    fn note(&mut self, app: &TestApp) {
        for (image, _) in drawn(app) {
            self.ids.insert(image.id);
            self.pixels
                .insert(image.pixels.as_ptr(), Arc::downgrade(&image.pixels));
        }
    }

    /// The bytes of drawn pictures that something still holds.
    fn resident(&self) -> usize {
        self.pixels
            .values()
            .filter_map(Weak::upgrade)
            .map(|pixels| pixels.len() * 4)
            .sum()
    }
}

/// Runs frames until `count` pictures show at full strength, giving the decoder
/// threads time.
fn wait_for(page: &mut Page, decodes: &mut Decodes, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let shown = drawn(&page.app);
        if shown.len() == count && shown.iter().all(|(_, opacity)| *opacity == 1.0) {
            decodes.note(&page.app);
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{} of {count} pictures",
            shown.len()
        );
        page.app.advance(50);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn jump(page: &mut Page, y: f32) {
    page.scroll.jump_to(Point::new(0.0, y));
    page.app.advance(16);
}

fn pixels_of(app: &mut TestApp) -> Vec<[u8; 4]> {
    let pixels = app.render();
    (0..VIEW as u32)
        .flat_map(|y| (0..200).map(move |x| (x, y)))
        .map(|(x, y)| pixels.rgba_at(x, y))
        .collect()
}

#[test]
fn two_hundred_pictures_stay_within_the_budget_down_and_back() {
    const BUDGET: usize = 12 * EACH;
    let media = MediaContext::with_cache_bytes(BUDGET);
    let mut page = page(&media, sources(200), None);
    let end = 200.0 * HEIGHT - VIEW;
    assert_eq!(
        page.scroll.info().max.y,
        end,
        "sizes are known from the first frame"
    );
    let mut decodes = Decodes::default();
    let mut most = 0;
    let check = |page: &Page, decodes: &Decodes, most: &mut usize| {
        let resident = decodes.resident();
        *most = resident.max(*most);
        assert!(
            resident <= BUDGET + 5 * EACH,
            "{resident} bytes resident at {}",
            page.scroll.info().offset.y
        );
        assert!(media.cache_bytes_used() <= BUDGET);
        assert_eq!(page.scroll.info().max.y, end, "nothing moves");
    };
    wait_for(&mut page, &mut decodes, 5);
    for step in 1..40 {
        jump(&mut page, step as f32 * VIEW);
        wait_for(&mut page, &mut decodes, 5);
        check(&page, &decodes, &mut most);
    }
    assert_eq!(decodes.ids.len(), 200);

    for step in (0..39).rev() {
        jump(&mut page, step as f32 * VIEW);
        // What comes back comes back as it was: no fading in a second time.
        assert!(drawn(&page.app).iter().all(|(_, opacity)| *opacity == 1.0));
        if step == 38 {
            assert_eq!(drawn(&page.app).len(), 5, "still cached: at once");
        }
        wait_for(&mut page, &mut decodes, 5);
        check(&page, &decodes, &mut most);
        assert_eq!(page.scroll.info().offset.y, step as f32 * VIEW);
    }
    assert!(decodes.ids.len() > 300, "what went was decoded again");
    eprintln!(
        "200 pictures: at most {most} bytes resident, budget {BUDGET}, all {}",
        200 * EACH
    );

    page.app.advance(3000);
    let fresh_media = MediaContext::new();
    let mut fresh = page_at_top(&fresh_media);
    assert_eq!(pixels_of(&mut page.app), pixels_of(&mut fresh.app));
    page.app.assert_idle();
}

fn page_at_top(media: &MediaContext) -> Page {
    let mut fresh = page(media, sources(200), None);
    wait_for(&mut fresh, &mut Decodes::default(), 5);
    fresh.app.advance(3000);
    fresh
}

#[test]
fn under_the_budget_every_picture_is_decoded_once() {
    let media = MediaContext::new();
    let mut page = page(&media, sources(60), None);
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 5);
    for step in 1..12 {
        jump(&mut page, step as f32 * VIEW);
        wait_for(&mut page, &mut decodes, 5);
    }
    for step in (0..11).rev() {
        jump(&mut page, step as f32 * VIEW);
        assert_eq!(drawn(&page.app).len(), 5, "in the first frame");
        decodes.note(&page.app);
    }
    assert_eq!(decodes.ids.len(), 60);
    assert_eq!(decodes.resident(), 60 * EACH);
}

#[test]
fn pictures_that_are_all_in_view_stay_beyond_the_budget() {
    let media = MediaContext::with_cache_bytes(EACH);
    let mut page = page(&media, sources(10), None);
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 5);
    for _ in 0..30 {
        page.app.advance(16);
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(drawn(&page.app).len(), 5);
        decodes.note(&page.app);
    }
    assert_eq!(decodes.ids.len(), 5, "no loading over and over");
    assert_eq!(decodes.resident(), 5 * EACH);
    page.app.assert_idle();
}

/// The first picture is read from a named pipe, which holds up the one decoder
/// thread until it is written to.
#[cfg(unix)]
#[test]
fn a_fast_scroll_cancels_what_was_queued() {
    let pipe = std::env::temp_dir().join(format!("mara-queue-{}.png", std::process::id()));
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo");
    assert!(made.success());
    let media = MediaContext::from_parts(
        ImageCache::default(),
        ImageLoader::with_config(1, Duration::from_secs(5)),
    );
    let mut all = sources(200);
    all[0] = PictureSource::Path(pipe.clone());
    let mut page = page(&media, all, Some(HEIGHT));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(media.loader().pending_count(), 4, "behind the pipe");

    let end = 200.0 * HEIGHT - VIEW;
    jump(&mut page, end);
    assert_eq!(media.loader().pending_count(), 9);
    // Anything that looks at the budget also drops what nobody waits for; in an
    // app that is the next picture to arrive.
    media.set_cache_capacity_bytes(media.cache_capacity_bytes());

    let writer = {
        let pipe = pipe.clone();
        std::thread::spawn(move || std::fs::write(pipe, png_bytes(0)))
    };
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 5);
    writer.join().expect("writer").expect("written");
    assert_eq!(media.cache_len(), 6, "the pipe and the five at the end");

    // Seen again, they are asked for again.
    jump(&mut page, 0.0);
    std::fs::remove_file(&pipe).expect("remove the pipe");
    let deadline = Instant::now() + Duration::from_secs(5);
    while drawn(&page.app).len() < 5 {
        assert!(Instant::now() < deadline, "the first view never came back");
        page.app.advance(50);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(media.cache_len(), 10);
}

#[test]
fn pictures_the_app_made_are_never_dropped() {
    let images: Vec<Image> = (0..30)
        .map(|i| {
            Image::new(
                ImageId(1000 + i),
                (100, 60),
                1,
                vec![0xFF00_0000 + i as u32; 6000],
            )
        })
        .collect();
    let media = MediaContext::with_cache_bytes(1);
    let sources = images.iter().cloned().map(PictureSource::from).collect();
    let mut page = page(&media, sources, None);
    for step in [1, 2, 3, 4, 5, 3, 0] {
        jump(&mut page, step as f32 * VIEW);
        let shown = drawn(&page.app);
        assert_eq!(shown.len(), 5);
        for (image, _) in shown {
            let own = &images[(image.id.0 - 1000) as usize];
            assert!(Arc::ptr_eq(&image.pixels, &own.pixels));
        }
    }
    page.app.advance(3000);
    page.app.assert_idle();
}

#[test]
fn after_scrolling_nothing_wakes_and_the_decoder_threads_leave() {
    let media = MediaContext::from_parts(
        ImageCache::new(8 * EACH),
        ImageLoader::with_config(2, Duration::from_millis(100)),
    );
    let mut page = page(&media, sources(60), None);
    let mut decodes = Decodes::default();
    for step in [0, 4, 8, 11, 2, 0] {
        jump(&mut page, step as f32 * VIEW);
        wait_for(&mut page, &mut decodes, 5);
    }
    page.app.advance(3000);
    page.app.assert_idle();
    assert_eq!(page.app.wakeup(), Wakeup::Idle);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(media.active_threads(), 0);
    assert_eq!(page.app.wakeup(), Wakeup::Idle);
}

/// A file cut off after its header: the size it names is used until the decode
/// fails, and nothing is kept of it.
#[test]
fn a_header_that_lies_or_asks_too_much_does_not_break_the_layout() {
    let whole = png_bytes(3);
    let data = whole
        .windows(4)
        .position(|w| w == b"IDAT")
        .expect("image data");
    let cut: Arc<[u8]> = whole[..data + 8].into();
    let mut huge = b"GIF89a".to_vec();
    huge.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0]);
    for (bytes, first) in [(cut, HEIGHT), (huge.into(), 1.0)] {
        let media = MediaContext::new();
        let mut page = page(&media, vec![bytes.into(), png_bytes(1).into()], None);
        assert_eq!(page.scroll.info().max.y, 0.0);
        let second = |page: &Page| {
            page.app.scene().ops().iter().find_map(|op| match op {
                Op::Image(op) => Some(op.dest.rect.y),
                _ => None,
            })
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while second(&page) != Some(0.0) {
            // Until then the second picture sits under the first one's box.
            if let Some(y) = second(&page) {
                assert_eq!(y, first);
            }
            assert!(Instant::now() < deadline, "the broken one kept its box");
            page.app.advance(50);
            std::thread::sleep(Duration::from_millis(1));
        }
        page.app.advance(3000);
        assert_eq!(media.cache_len(), 1, "only the good one");
        page.app.assert_idle();
    }
}

/// Its file is gone by the time it is seen again: the box stays as it was.
#[test]
fn a_dropped_picture_that_cannot_come_back_keeps_its_box() {
    let path = std::env::temp_dir().join(format!("mara-gone-{}.png", std::process::id()));
    std::fs::write(&path, png_bytes(0)).expect("write");
    let media = MediaContext::with_cache_bytes(6 * EACH);
    let mut all = sources(30);
    all[0] = PictureSource::Path(path.clone());
    let mut page = page(&media, all, None);
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 5);
    let end = 30.0 * HEIGHT - VIEW;
    assert_eq!(page.scroll.info().max.y, end);
    for step in 1..5 {
        jump(&mut page, step as f32 * VIEW);
        wait_for(&mut page, &mut decodes, 5);
    }
    std::fs::remove_file(&path).expect("remove");
    jump(&mut page, 0.0);
    for _ in 0..40 {
        page.app.advance(16);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(drawn(&page.app).len(), 4, "the first one is gone");
    assert_eq!(page.scroll.info().max.y, end);
    page.app.advance(3000);
    page.app.assert_idle();
}

/// A source that changes while the picture is out of view: nothing paints it,
/// so what it drew before must not keep the old pixels.
#[test]
fn a_new_source_out_of_view_lets_go_of_the_old_pixels() {
    let media = MediaContext::new();
    let source: Rc<Cell<Option<Signal<usize>>>> = Rc::default();
    let out = Rc::new(Cell::new(None));
    let (handle, chosen, context) = (out.clone(), source.clone(), media.clone());
    let app = TestApp::builder()
        .size(200.0, VIEW)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let scroll = cx.scroll_handle();
            handle.set(Some(scroll));
            let which = cx.signal(0usize);
            chosen.set(Some(which));
            column()
                .height(VIEW)
                .overflow(Overflow::Scroll)
                .scrollbar(false)
                .scroll_handle(scroll)
                .child(
                    picture_rx(move || PictureSource::from(png_bytes(which.get())))
                        .context(context.clone())
                        .shrink(0.0),
                )
                .child(column().height(2000.0).shrink(0.0))
        });
    let mut page = Page {
        app,
        scroll: out.get().expect("mounted"),
    };
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 1);
    jump(&mut page, 1000.0);
    media.clear_cache();
    assert_eq!(decodes.resident(), EACH, "the picture still holds them");

    source.get().expect("source").set(1);
    page.app.advance(16);
    assert_eq!(decodes.resident(), 0);
    jump(&mut page, 0.0);
    wait_for(&mut page, &mut decodes, 1);
}

/// The file is gone when a larger box asks for more pixels: the picture keeps
/// what it has and does not ask again and again.
#[test]
fn a_decode_that_fails_for_a_larger_box_is_not_asked_for_again() {
    let path = std::env::temp_dir().join(format!("mara-grow-{}.png", std::process::id()));
    std::fs::write(&path, png_bytes(0)).expect("write");
    let media = MediaContext::new();
    let height: Rc<Cell<Option<Signal<f32>>>> = Rc::default();
    let (chosen, context, file) = (height.clone(), media.clone(), path.clone());
    let mut app = TestApp::builder()
        .size(200.0, VIEW)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let tall = cx.signal(30.0f32);
            chosen.set(Some(tall));
            column().child(
                picture(file.clone())
                    .context(context.clone())
                    .width(50.0)
                    .height_rx(tall),
            )
        });
    let deadline = Instant::now() + Duration::from_secs(10);
    while drawn(&app)
        .first()
        .is_none_or(|(_, opacity)| *opacity < 1.0)
    {
        assert!(Instant::now() < deadline, "never loaded");
        app.advance(50);
        std::thread::sleep(Duration::from_millis(1));
    }
    std::fs::remove_file(&path).expect("remove");
    media.clear_cache();
    height.get().expect("height").set(60.0);
    for _ in 0..40 {
        app.advance(16);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(drawn(&app).len(), 1, "what it had stays");
    app.assert_idle();
}

/// Keeps the only decoder thread busy until the sender is used.
fn hold_the_decoder(media: &MediaContext) -> mpsc::Sender<()> {
    let (started_tx, started) = mpsc::channel();
    let (release, wait) = mpsc::channel::<()>();
    media.load_bytes(png_bytes(199), None, DecodeLimits::default(), move |_| {
        started_tx.send(()).expect("started");
        let _ = wait.recv();
    });
    started
        .recv_timeout(Duration::from_secs(5))
        .expect("the decoder is held");
    release
}

/// Dropped and seen again, a picture is loading once more and shows what it
/// showed while it first did.
#[test]
fn a_dropped_picture_shows_its_placeholder_until_it_is_back() {
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    let media = MediaContext::from_parts(
        ImageCache::new(EACH),
        ImageLoader::with_config(1, Duration::from_secs(5)),
    );
    let out = Rc::new(Cell::new(None));
    let (handle, context) = (out.clone(), media.clone());
    let app = TestApp::builder()
        .size(200.0, VIEW)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let scroll = cx.scroll_handle();
            handle.set(Some(scroll));
            column()
                .height(VIEW)
                .overflow(Overflow::Scroll)
                .scrollbar(false)
                .scroll_handle(scroll)
                .children(sources(20).into_iter().map(|source| {
                    picture(source)
                        .context(context.clone())
                        .placeholder(|_| row().height(90.0).bg(Color::hex(0x00FF00)))
                        .shrink(0.0)
                }))
        });
    let mut page = Page {
        app,
        scroll: out.get().expect("mounted"),
    };
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 5);
    // Down to the end, each a view further than it has loaded.
    for step in 1..6 {
        jump(&mut page, step as f32 * VIEW);
        wait_for(&mut page, &mut decodes, 5);
    }
    let end = 20.0 * HEIGHT - VIEW;
    assert_eq!(page.scroll.info().max.y, end);
    let release = hold_the_decoder(&media);
    jump(&mut page, 0.0);
    assert!(drawn(&page.app).is_empty(), "the first ones were dropped");
    assert_eq!(page.app.render().rgba_at(50, 30), GREEN);
    assert_eq!(
        page.scroll.info().max.y,
        end,
        "a taller placeholder does not move a picture that has a size"
    );
    release.send(()).expect("release");
    wait_for(&mut page, &mut decodes, 5);
}

/// The box grows, and the larger decode arrives after the picture has been
/// scrolled away: nothing paints it, so the smaller pixels must not stay.
#[cfg(unix)]
#[test]
fn a_larger_decode_that_arrives_out_of_view_replaces_the_smaller_one() {
    let file = std::env::temp_dir().join(format!("mara-swap-{}.png", std::process::id()));
    std::fs::write(&file, png_bytes(0)).expect("write");
    let media = MediaContext::new();
    let out = Rc::new(Cell::new(None));
    let width: Rc<Cell<Option<Signal<f32>>>> = Rc::default();
    let (handle, chosen, context, path) = (out.clone(), width.clone(), media.clone(), file.clone());
    let app = TestApp::builder()
        .size(200.0, VIEW)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let scroll = cx.scroll_handle();
            handle.set(Some(scroll));
            let wide = cx.signal(50.0f32);
            chosen.set(Some(wide));
            column()
                .height(VIEW)
                .overflow(Overflow::Scroll)
                .scrollbar(false)
                .scroll_handle(scroll)
                .child(
                    picture(path.clone())
                        .context(context.clone())
                        .width_rx(wide)
                        .height_rx(move || wide.get() * 0.6)
                        .shrink(0.0),
                )
                .child(column().height(2000.0).shrink(0.0))
        });
    let mut page = Page {
        app,
        scroll: out.get().expect("mounted"),
    };
    let mut decodes = Decodes::default();
    wait_for(&mut page, &mut decodes, 1);
    assert_eq!(decodes.resident(), EACH / 4);

    // A pipe in the file's place holds the second decode back.
    std::fs::remove_file(&file).expect("remove");
    let made = std::process::Command::new("mkfifo")
        .arg(&file)
        .status()
        .expect("mkfifo");
    assert!(made.success());
    width.get().expect("width").set(100.0);
    page.app.advance(16);
    jump(&mut page, 1000.0);
    std::fs::write(&file, png_bytes(0)).expect("feed the pipe");
    let deadline = Instant::now() + Duration::from_secs(5);
    while media.cache_len() < 2 {
        assert!(Instant::now() < deadline, "the larger one never came");
        page.app.advance(50);
        std::thread::sleep(Duration::from_millis(1));
    }
    page.app.advance(50);
    media.clear_cache();
    assert_eq!(decodes.resident(), 0, "only the larger one is left");
    std::fs::remove_file(&file).expect("remove");
}
