//! Pictures and GIFs without an intrinsic size, in rows as tall as their
//! content: they load once they can be seen, and only then.

use mara_picture::{MediaContext, animated_picture, picture};
use mara_reactive::Scope;
use mara_scene::Op;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{NodeId, Point, Rect};
use std::borrow::Cow;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn png_bytes(width: u32, height: u32) -> Arc<[u8]> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    let data: Vec<u8> = (0..width * height).flat_map(|_| [200, 30, 30]).collect();
    writer.write_image_data(&data).expect("png data");
    writer.finish().expect("png end");
    out.into()
}

/// A PNG file of this size. The name must be used by one test alone.
fn png_file(name: &str, width: u32, height: u32) -> PathBuf {
    let path = temp_file(name);
    std::fs::write(&path, png_bytes(width, height)).expect("write the picture");
    path
}

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("mara-{name}-{}.png", std::process::id()))
}

fn gif_bytes(width: u16, height: u16) -> Arc<[u8]> {
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, width, height, &[200, 30, 30, 30, 200, 30])
            .expect("gif header");
        enc.set_repeat(gif::Repeat::Infinite).expect("gif repeat");
        for index in [0u8, 1] {
            let frame = gif::Frame {
                delay: 50,
                width,
                height,
                buffer: Cow::Owned(vec![index; usize::from(width) * usize::from(height)]),
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).expect("gif frame");
        }
    }
    out.into()
}

#[derive(Clone, PartialEq)]
enum Content {
    /// A plain row of this height.
    Plain(f32),
    Stripe,
    Picture(Arc<[u8]>),
    Gif(Arc<[u8]>),
    GifFile(PathBuf),
    PicturePath(PathBuf),
    /// 30 pixels of text with a picture under them, from a file, so that its
    /// size is not known before it is asked for.
    Captioned(PathBuf),
}

#[derive(Clone, PartialEq)]
struct Item {
    id: u32,
    content: Content,
}

struct List {
    app: TestApp,
    items: Signal<Vec<Item>>,
    media: MediaContext,
    scroll: ScrollHandle,
}

/// A 200 by 300 list with an estimate of 30.
fn list(items: Vec<Item>) -> List {
    let media = MediaContext::new();
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let context = media.clone();
    let app = TestApp::builder()
        .size(200.0, 300.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let items = cx.signal(items);
            let scroll = cx.scroll_handle();
            handle.set(Some((items, scroll)));
            virtual_list(
                items,
                30.0,
                |i| i.id,
                move |_, item| {
                    let context = context.clone();
                    let id = item.get_untracked().id;
                    column()
                        .test_id(format!("row-{id}"))
                        .child(dynamic(move |_| {
                            let row = column();
                            match item.get().content {
                                Content::Plain(height) => row.child(mara_ui::row().height(height)),
                                Content::Stripe => {
                                    row.child(mara_ui::row().height(1.0).bg(Color::hex(0xf1255d)))
                                }
                                Content::Picture(bytes) => {
                                    row.child(picture(bytes).context(context.clone()))
                                }
                                Content::Gif(bytes) => {
                                    row.child(animated_picture(bytes).playing(|| false))
                                }
                                Content::GifFile(path) => {
                                    row.child(animated_picture(path).playing(|| false))
                                }
                                Content::PicturePath(path) => {
                                    row.child(picture(path).context(context.clone()))
                                }
                                Content::Captioned(path) => row
                                    .child(mara_ui::row().height(30.0))
                                    .child(picture(path).context(context.clone())),
                            }
                        }))
                },
            )
            .test_id("list")
            .scroll_handle(scroll)
        });
    let (items, scroll) = out.get().expect("mounted");
    List {
        app,
        items,
        media,
        scroll,
    }
}

impl List {
    fn node(&self, row: u32) -> Option<NodeId> {
        self.app.ui().find(&format!("row-{row}"))
    }

    fn bounds(&self, row: u32) -> Rect {
        let node = self
            .node(row)
            .unwrap_or_else(|| panic!("row {row} not mounted\n{}", self.app.tree()));
        self.app.ui().bounds(node).expect("bounds")
    }
}

/// Runs frames until `done`, giving decoder threads time.
fn wait(app: &mut TestApp, what: &str, mut done: impl FnMut(&mut TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.advance(16);
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("{what} never happened\n{}", app.tree());
}

/// Time for a decode that should not have been asked for to show up.
fn linger(app: &mut TestApp) {
    for _ in 0..40 {
        app.advance(16);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn drawn_images(app: &TestApp) -> Vec<(u32, u32)> {
    app.scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Image(image) => Some(image.image.size),
            _ => None,
        })
        .collect()
}

fn plain(id: u32) -> Item {
    Item {
        id,
        content: Content::Plain(30.0),
    }
}

#[test]
fn an_unsized_picture_row_loads_and_takes_its_natural_height() {
    let mut l = list(vec![
        plain(0),
        Item {
            id: 1,
            content: Content::Picture(png_bytes(800, 320)),
        },
        plain(2),
    ]);
    wait(&mut l.app, "the picture", |app| {
        !drawn_images(app).is_empty()
    });
    l.app.advance(400);
    assert_eq!(l.bounds(1).height, 80.0, "{}", l.app.tree());
    assert_eq!(l.bounds(2).y, 110.0);
    assert_eq!(
        drawn_images(&l.app),
        [(200, 80)],
        "decoded for the width it is shown at, not natively"
    );
    assert_eq!(l.media.cache_len(), 1, "one decode");
}

#[test]
fn an_unsized_gif_row_takes_its_natural_height() {
    let mut l = list(vec![
        plain(0),
        Item {
            id: 1,
            content: Content::Gif(gif_bytes(100, 60)),
        },
        plain(2),
    ]);
    wait(&mut l.app, "the animation", |app| {
        !drawn_images(app).is_empty()
    });
    assert_eq!(l.bounds(1).height, 60.0, "{}", l.app.tree());
    assert_eq!(l.bounds(2).y, 90.0);
}

#[test]
fn an_unsized_picture_below_the_view_or_hidden_is_not_loaded() {
    let media = MediaContext::new();
    let context = media.clone();
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder()
        .size(200.0, 300.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            let scroll = cx.scroll_handle();
            handle.set(Some(scroll));
            column()
                .height(300.0)
                .overflow(Overflow::Scroll)
                .scroll_handle(scroll)
                .child(
                    column()
                        .visible(false)
                        .child(picture(png_bytes(40, 40)).context(context.clone())),
                )
                .child(mara_ui::row().height(1000.0).shrink(0.0))
                .child(
                    picture(png_bytes(50, 50))
                        .context(context.clone())
                        .shrink(0.0),
                )
                .child(mara_ui::row().height(1000.0).shrink(0.0))
        });
    linger(&mut app);
    assert_eq!(media.cache_len(), 0, "nothing in view, nothing decoded");

    out.get().expect("mounted").jump_to(Point::new(0.0, 900.0));
    wait(&mut app, "the picture", |app| !drawn_images(app).is_empty());
    assert_eq!(media.cache_len(), 1, "the hidden one still waits");
}

#[test]
fn a_mounted_row_below_the_view_does_not_load_its_picture() {
    // Rows 0 to 9 fill the view, row 10 is mounted ahead of it.
    let mut items: Vec<Item> = (0..10).map(plain).collect();
    items.push(Item {
        id: 10,
        content: Content::Picture(png_bytes(40, 40)),
    });
    let mut l = list(items);
    assert!(l.node(10).is_some(), "{}", l.app.tree());
    linger(&mut l.app);
    assert_eq!(l.media.cache_len(), 0);
}

/// Row 2 is `content`, `height` tall once loaded: scrolled away and back, it is
/// that tall in the first frame and the end of the list has not moved.
/// `returning` runs just before it comes back, and `returned` right after that
/// frame.
fn comes_back_at_its_height(
    content: Content,
    height: f32,
    returning: impl FnOnce(),
    returned: impl FnOnce(),
) {
    let items = (0..200)
        .map(|id| match id {
            2 => Item {
                id,
                content: content.clone(),
            },
            _ => plain(id),
        })
        .collect();
    let mut l = list(items);
    wait(&mut l.app, "the image", |app| {
        app.ui()
            .find("row-2")
            .and_then(|row| app.ui().bounds(row))
            .is_some_and(|b| b.height == height)
    });
    l.scroll.jump_to(Point::new(0.0, 0.0));
    l.app.advance(400);
    let max = l.scroll.info().max.y;

    l.scroll.jump_to(Point::new(0.0, 3000.0));
    l.app.advance(16);
    assert!(l.node(2).is_none());
    assert_eq!(l.scroll.info().max.y, max);

    // The first frame back, with no time for a decoder thread.
    returning();
    l.scroll.jump_to(Point::new(0.0, 0.0));
    l.app.advance(16);
    let back = (l.bounds(2).height, l.scroll.info().max.y);
    returned();
    assert_eq!(back, (height, max), "{}", l.app.tree());
}

#[test]
fn a_picture_row_has_its_height_at_once_when_it_comes_back() {
    let picture = Content::Picture(png_bytes(200, 90));
    comes_back_at_its_height(picture, 90.0, || (), || ());
}

/// The animation is read from a named pipe, so it arrives only when written to:
/// the second time it cannot have arrived by the first frame.
#[cfg(unix)]
#[test]
fn a_gif_row_has_its_height_at_once_when_it_comes_back() {
    let pipe = std::env::temp_dir().join(format!("mara-rows-{}.gif", std::process::id()));
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo");
    assert!(made.success());
    let feed = |path: PathBuf| std::thread::spawn(move || std::fs::write(path, gif_bytes(100, 70)));
    let first = feed(pipe.clone());
    let second = pipe.clone();
    comes_back_at_its_height(
        Content::GifFile(pipe.clone()),
        70.0,
        || (),
        move || {
            // Lets the shared decoder thread go on.
            feed(second).join().expect("writer").expect("written");
        },
    );
    first.join().expect("writer").expect("written");
    std::fs::remove_file(&pipe).expect("remove the pipe");
}

#[test]
fn a_picture_arriving_in_the_partly_visible_top_row_grows_upward() {
    let mut items: Vec<Item> = (0..200).map(plain).collect();
    items[99].content = Content::Captioned(png_file("top-row", 200, 90));
    let mut l = list(items);
    l.scroll.scroll_to_index(100);
    l.app.advance(50);
    // Its picture ends just above the view, so nothing has asked for it.
    assert_eq!((l.bounds(99).y, l.bounds(100).y), (-31.0, 0.0));
    assert_eq!(l.media.cache_len(), 0);

    l.app.scroll(test_id("list"), Point::new(0.0, 10.0));
    wait(&mut l.app, "the picture", |app| {
        app.ui()
            .find("row-99")
            .and_then(|row| app.ui().bounds(row))
            .is_some_and(|b| b.height == 120.0)
    });
    assert_eq!((l.bounds(99).y, l.bounds(100).y), (-110.0, 10.0));
    std::fs::remove_file(temp_file("top-row")).expect("remove");
}

/// Row 100 sits seven pixels above the view, so row 101 is the first shown
/// whole. Then `row` gets `content`, which arrives `height` tall.
fn late(row: u32, content: Content, height: f32) -> List {
    let mut l = list((0..200).map(plain).collect());
    l.scroll.scroll_to_index(100);
    l.app.advance(50);
    l.app.scroll(test_id("list"), Point::new(0.0, -7.0));
    assert_eq!((l.bounds(100).y, l.bounds(101).y), (-7.0, 23.0));
    l.items
        .update(|all| all[row as usize].content = content.clone());
    wait(&mut l.app, "the late row", |app| {
        app.ui()
            .find(&format!("row-{row}"))
            .and_then(|row| app.ui().bounds(row))
            .is_some_and(|b| b.height == height)
    });
    l.app.advance(400);
    l
}

#[test]
fn an_animation_arriving_above_the_view_does_not_move_it() {
    let l = late(98, Content::Gif(gif_bytes(100, 70)), 70.0);
    assert_eq!((l.bounds(100).y, l.bounds(101).y), (-7.0, 23.0));
}

#[test]
fn a_picture_arriving_below_the_top_row_moves_only_what_follows_it() {
    let mut l = late(103, Content::Picture(png_bytes(200, 90)), 90.0);
    assert_eq!((l.bounds(100).y, l.bounds(101).y), (-7.0, 23.0));
    assert_eq!(l.scroll.info().offset.y, 3007.0);
    assert_eq!(l.scroll.info().max.y, 5760.0);
    l.app.advance(16);
}

#[test]
fn a_row_scrolled_to_stays_in_the_middle_while_pictures_load_around_it() {
    let items = (0..200)
        .map(|id| Item {
            id,
            content: match id {
                98..=102 => {
                    Content::Captioned(png_file(&format!("middle-{id}"), 200, 40 + id - 98))
                }
                _ => Content::Plain(30.0),
            },
        })
        .collect();
    let mut l = list(items);
    l.scroll
        .scroll_to_index_aligned(100, mara_ui::RowAlign::Center);
    wait(&mut l.app, "the pictures around", |app| {
        [99, 100, 101].iter().all(|row| {
            app.ui()
                .find(&format!("row-{row}"))
                .and_then(|row| app.ui().bounds(row))
                .is_some_and(|b| b.height > 60.0)
        })
    });
    l.app.advance(400);
    let row = l.bounds(100);
    assert_eq!(row.height, 72.0);
    assert!(
        (row.y + row.height / 2.0 - 150.0).abs() <= 0.5,
        "{}",
        l.app.tree()
    );
    for id in 98..=102 {
        std::fs::remove_file(temp_file(&format!("middle-{id}"))).expect("remove");
    }
}

#[test]
fn an_unsized_picture_loads_at_any_scale_and_place() {
    for scale in [0.5, 0.75, 1.0, 1.25] {
        for above in [20.0, 20.3, 21.2, 21.6, 22.0] {
            let media = MediaContext::new();
            let context = media.clone();
            let mut app = TestApp::builder()
                .size(200.0, 300.0)
                .scale(scale)
                .verify_damage(false)
                .build(move |_| {
                    column()
                        .child(mara_ui::row().height(above))
                        .child(picture(png_bytes(100, 40)).context(context.clone()))
                });
            wait(&mut app, &format!("scale {scale} below {above}"), |app| {
                !drawn_images(app).is_empty()
            });
        }
    }
}

#[derive(Clone, PartialEq)]
enum MixedKind {
    Text(String),
    Picture(Arc<[u8]>),
    Gif(Arc<[u8]>),
}

#[derive(Clone, PartialEq)]
struct MixedItem {
    id: u32,
    kind: MixedKind,
}

fn build_mixed_list(
    width: f32,
    height: f32,
    scale: f32,
    items: Vec<MixedItem>,
) -> (TestApp, ScrollHandle) {
    let media = MediaContext::new();
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let app = TestApp::builder()
        .size(width, height)
        .scale(scale)
        .build(move |cx: Scope| {
            let items = cx.signal(items);
            let scroll = cx.scroll_handle();
            handle.set(Some(scroll));
            virtual_list(
                items,
                36.0,
                |i| i.id,
                move |_, item| {
                    let context = media.clone();
                    let id = item.get_untracked().id;
                    column()
                        .test_id(format!("row-{id}"))
                        .child(dynamic(move |_| match item.get().kind {
                            MixedKind::Text(body) => {
                                column().padding_y(4.0).child(text(body).font_size(14.0))
                            }
                            MixedKind::Picture(bytes) => {
                                column().child(picture(bytes).context(context.clone()))
                            }
                            MixedKind::Gif(bytes) => {
                                column().child(animated_picture(bytes).playing(|| false))
                            }
                        }))
                },
            )
            .test_id("mixed-list")
            .scroll_handle(scroll)
        });
    (app, out.get().expect("mounted"))
}

fn visible_media_loaded(app: &TestApp, height: f32) -> bool {
    let mut expected_images = 0usize;
    for id in 0..60u32 {
        if id % 3 == 0 {
            continue;
        }
        let Some(node) = app.ui().find(&format!("row-{id}")) else {
            continue;
        };
        let Some(b) = app.ui().bounds(node) else {
            continue;
        };
        if b.y + b.height > 0.0 && b.y < height {
            if b.height <= 4.0 {
                return false;
            }
            expected_images += 1;
        }
    }
    drawn_images(app).len() >= expected_images
}

#[test]
fn resizing_a_mixed_list_matches_a_fresh_render_at_each_width() {
    let pic = png_bytes(400, 160);
    let gif = gif_bytes(120, 72);
    let items: Vec<MixedItem> = (0..60u32)
        .map(|id| MixedItem {
            id,
            kind: match id % 3 {
                0 => MixedKind::Text(format!(
                    "Row {id}: wrapping text that changes height when the viewport width moves between narrow and wide columns."
                )),
                1 => MixedKind::Picture(Arc::clone(&pic)),
                _ => MixedKind::Gif(Arc::clone(&gif)),
            },
        })
        .collect();

    let height = 360.0;
    let widths = [
        260.0, 180.0, 420.0, 220.0, 360.0, 160.0, 480.0, 280.0, 200.0, 340.0,
    ];
    let mut diffs = Vec::new();
    for scale in [1.0, 1.25, 1.5] {
        let (mut app, scroll) = build_mixed_list(320.0, height, scale, items.clone());
        scroll.scroll_to_index_aligned(30, mara_ui::RowAlign::Center);
        wait(&mut app, &format!("initial mixed media at {scale}"), |a| {
            visible_media_loaded(a, height)
        });
        app.advance(1300);

        for width in widths {
            app.resize(width, height);
            wait(
                &mut app,
                &format!("resized media at scale={scale} w={width}"),
                |a| visible_media_loaded(a, height),
            );
            app.advance(1300);
            let resized_anchor = app
                .ui()
                .find("row-30")
                .and_then(|n| app.ui().bounds(n))
                .expect("row-30 mounted after resize");
            let resized_off = scroll.info().offset.y;

            let (mut fresh, fresh_scroll) = build_mixed_list(width, height, scale, items.clone());
            fresh_scroll.scroll_to_index_aligned(30, mara_ui::RowAlign::Center);
            wait(
                &mut fresh,
                &format!("fresh media at scale={scale} w={width}"),
                |a| visible_media_loaded(a, height),
            );
            fresh.advance(1300);
            let fresh_anchor = fresh
                .ui()
                .find("row-30")
                .and_then(|n| fresh.ui().bounds(n))
                .expect("row-30 mounted in fresh");
            let fresh_off = fresh_scroll.info().offset.y;

            let (mismatched, max_delta, first_diff) =
                mara_testing::Pixels::compare_buffers(app.pixels(), fresh.pixels(), 0);
            let anchor_px_diff =
                ((resized_anchor.y * scale).round() - (fresh_anchor.y * scale).round()).abs() > 0.0
                    || (resized_anchor.height - fresh_anchor.height).abs() > 1e-3;
            if mismatched > 0 || anchor_px_diff {
                diffs.push(format!(
                    "scale={scale} w={width}: mismatched={mismatched} max_delta={max_delta} first={first_diff:?} resized=(off={resized_off}, y={}, h={}) fresh=(off={fresh_off}, y={}, h={})",
                    resized_anchor.y, resized_anchor.height, fresh_anchor.y, fresh_anchor.height
                ));
            }
        }
    }
    assert!(
        diffs.is_empty(),
        "mixed list resize differed from fresh render:\n{}",
        diffs.join("\n")
    );
}

#[test]
fn a_picture_from_bytes_has_its_height_before_any_decode() {
    let l = list(vec![
        Item {
            id: 0,
            content: Content::Picture(png_bytes(800, 320)),
        },
        plain(1),
    ]);
    assert_eq!(l.media.cache_len(), 0);
    assert_eq!((l.bounds(0).height, l.bounds(1).y), (80.0, 80.0));
}

/// The most rows a list of 1000 pictures has mounted while they load, and what
/// it settles at.
fn mounted_while_loading(content: impl Fn(u32) -> Content) -> (usize, usize) {
    let items = (0..1000)
        .map(|id| Item {
            id,
            content: content(id),
        })
        .collect();
    let mut l = list(items);
    let count = |l: &List| (0..1000).filter(|&row| l.node(row).is_some()).count();
    let mut most = count(&l);
    for _ in 0..100 {
        l.app.advance(16);
        most = most.max(count(&l));
        std::thread::sleep(Duration::from_millis(3));
    }
    (most, count(&l))
}

#[test]
fn a_list_of_only_pictures_from_bytes_mounts_few_rows() {
    let (most, settled) =
        mounted_while_loading(|id| Content::Picture(png_bytes(200, 80 + id % 40)));
    eprintln!("1000 byte pictures: at most {most} rows mounted, {settled} settled");
    assert!(most <= 12 && settled <= 12, "{most} {settled}");
}

#[test]
fn a_list_of_only_pictures_from_files_settles() {
    let folder = std::env::temp_dir().join(format!("mara-list-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let path = |id: u32| folder.join(format!("{id}.png"));
    for id in 0..1000 {
        std::fs::write(path(id), png_bytes(200, 80 + id % 40)).expect("write");
    }
    let (most, settled) = mounted_while_loading(|id| Content::PicturePath(path(id)));
    eprintln!("1000 file pictures: at most {most} rows mounted, {settled} settled");
    for id in 0..1000 {
        std::fs::remove_file(path(id)).expect("remove");
    }
    std::fs::remove_dir(&folder).expect("remove folder");
    assert!(settled <= 12, "{settled}");
    assert!(most <= 18, "{most} mounted while waiting for headers");
}

#[test]
fn genuinely_short_rows_fill_the_view_on_the_first_frame() {
    let l = list(
        (0..1000)
            .map(|id| Item {
                id,
                content: Content::Stripe,
            })
            .collect(),
    );
    for id in 0..300 {
        assert_eq!(l.bounds(id), Rect::new(0.0, id as f32, 200.0, 1.0));
        assert_eq!(
            l.app.pixels().rgba_at(20, id),
            [241, 37, 93, 255],
            "line {id}"
        );
    }
}
