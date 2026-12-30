//! Pictures and GIFs without an intrinsic size, in rows as tall as their
//! content: they load once they can be seen, and only then.

use mara_picture::{MediaContext, animated_picture, picture};
use mara_reactive::Scope;
use mara_scene::Op;
use mara_testing::TestApp;
use mara_ui::prelude::*;
use mara_ui::{NodeId, Rect};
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
    Picture(Arc<[u8]>),
    Gif(Arc<[u8]>),
    GifFile(PathBuf),
}

#[derive(Clone, PartialEq)]
struct Item {
    id: u32,
    content: Content,
}

struct List {
    app: TestApp,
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
            handle.set(Some(scroll));
            virtual_list(
                items,
                30.0,
                |i| i.id,
                move |_, item| {
                    let context = context.clone();
                    let Item { id, content } = item.get_untracked();
                    let row = column().test_id(format!("row-{id}"));
                    match content {
                        Content::Plain(height) => row.child(mara_ui::row().height(height)),
                        Content::Picture(bytes) => row.child(picture(bytes).context(context)),
                        Content::Gif(bytes) => row.child(animated_picture(bytes).playing(|| false)),
                        Content::GifFile(path) => {
                            row.child(animated_picture(path).playing(|| false))
                        }
                    }
                },
            )
            .test_id("list")
            .scroll_handle(scroll)
        });
    let scroll = out.get().expect("mounted");
    List { app, media, scroll }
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
