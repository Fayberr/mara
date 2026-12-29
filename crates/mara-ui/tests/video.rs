//! The video element: what a new picture costs, when it costs nothing, and
//! what it looks like.

mod common;

use std::cell::Cell;
use std::sync::Arc;

use common::{Harness, Pixels};
use mara_reactive::Runtime;
use mara_scene::host::{Wakeup, WindowContent};
use mara_scene::{DamageTracker, Op, VideoOp};
use mara_types::{IntRect, WindowEvent};
use mara_ui::prelude::*;
use mara_ui::{UiStats, VideoFrame, VideoPlane, VideoSource};

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);
const GREEN: [u8; 3] = [0, 200, 0];
const WHITE: [u8; 3] = [255, 255, 255];

/// A picture of one color.
fn solid(width: u32, height: u32, [r, g, b]: [u8; 3]) -> VideoFrame {
    let data: Vec<u8> = [b, g, r, 255].repeat(width as usize * height as usize);
    let stride = width as usize * 4;
    VideoFrame::bgra(width, height, VideoPlane::new(data, stride)).expect("a whole picture")
}

fn videos(scene: &mara_scene::Scene) -> Vec<&VideoOp> {
    scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Video(op) => Some(op),
            _ => None,
        })
        .collect()
}

fn work(before: UiStats, after: UiStats) -> (u64, u64, u64, u64) {
    (
        after.nodes_restyled - before.nodes_restyled,
        after.layout_passes - before.layout_passes,
        after.paint_passes - before.paint_passes,
        after.fragments_built - before.fragments_built,
    )
}

fn inside(damage: IntRect, area: Rect) -> bool {
    // Damage keeps a pixel of margin for antialiasing.
    let area = area.outset(1.0);
    damage.x as f32 >= area.x.floor()
        && damage.y as f32 >= area.y.floor()
        && damage.right() as f32 <= area.right().ceil()
        && damage.bottom() as f32 <= area.bottom().ceil()
}

#[test]
fn a_new_picture_repaints_only_the_video() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .gap(8.0)
            .padding(8.0)
            .child("Above")
            .child(video(&shown).width(160.0).height(90.0).test_id("video"))
            .child("Below")
    });
    source.push(solid(64, 36, GREEN));
    let before = ui.ui.stats();
    let mut tracker = DamageTracker::new();
    tracker.update(ui.frame());
    for i in 0..3 {
        source.push(solid(64, 36, [0, 0, 50 * i]));
        assert_eq!(ui.ui.next_wakeup(), Wakeup::NextFrame);
        let scene = ui.frame();
        let damage = tracker.update(scene);
        let bounds = ui.bounds("video");
        let rects: Vec<IntRect> = damage.rects(ui.ui.scene().size).collect();
        assert!(!rects.is_empty());
        assert!(
            rects.iter().all(|&r| inside(r, bounds)),
            "{rects:?} {bounds:?}"
        );
    }
    let after = ui.ui.stats();
    // Nothing restyled, nothing laid out; one paint and one fragment each.
    assert_eq!(work(before, after), (0, 0, 4, 4));
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn several_pictures_before_a_frame_show_only_the_newest() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| video(&shown).width(100.0).height(100.0));
    for i in 0..5 {
        source.push(solid(10, 10, [i * 40, 0, 0]));
    }
    assert_eq!(ui.render().at(50, 50), [160, 0, 0]);
    assert_eq!(source.stats().dropped, 4);
    assert_eq!(source.stats().pushed, 5);
}

#[test]
fn video_follows_zoom_at_a_fractional_display_scale() {
    let source = VideoSource::new();
    let owner = Cell::new(None);
    let mut ui = Harness::with(
        |cx| {
            owner.set(Some(cx));
            video(&source).size(40.0)
        },
        UiConfig {
            size: Size::new(120.0, 120.0),
            scale: 1.25,
            clear: Color::WHITE,
            ..UiConfig::default()
        },
    );
    source.push(solid(16, 16, GREEN));
    assert_eq!(ui.render().at(60, 60), WHITE);
    mara_reactive::with_owner(owner.get().expect("mounted"), || mara_ui::set_zoom(1.5));

    let pixels = ui.render();
    assert_eq!(pixels.at(60, 60), GREEN);
    assert_eq!(pixels.at(76, 76), WHITE);
    assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
}

#[test]
fn painted_pictures_count_as_shown_and_not_as_dropped() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| video(&shown).width(100.0).height(100.0));
    for i in 0..3 {
        source.push(solid(10, 10, [i * 40, 0, 0]));
        ui.frame();
        ui.frame();
    }
    let stats = source.stats();
    assert_eq!((stats.pushed, stats.shown, stats.dropped), (3, 3, 0));
}

#[test]
fn a_stream_changing_size_moves_nothing() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| {
        row()
            .align(Align::Start)
            .child(video(&shown).test_id("video"))
            .child(row().size(20.0).bg(RED).test_id("after"))
    });
    // Unsized, it is 320 by 180 whatever plays.
    let video_bounds = ui.bounds("video");
    assert_eq!(video_bounds.size(), Size::new(320.0, 180.0));
    let after = ui.bounds("after");
    source.push(solid(64, 36, GREEN));
    ui.frame();
    let before = ui.ui.stats();
    for (w, h) in [(1280, 720), (90, 160), (17, 3), (64, 36)] {
        source.push(solid(w, h, GREEN));
        let op = videos(ui.frame())[0].clone();
        assert_eq!(op.frame.size(), (w, h));
        assert_eq!(ui.bounds("video"), video_bounds);
        assert_eq!(ui.bounds("after"), after);
    }
    assert_eq!(work(before, ui.ui.stats()).1, 0);
}

/// Pushes into `source` while `ui` cannot see it, and checks that nothing
/// wakes up.
#[track_caller]
fn assert_sleeps(ui: &mut Harness, source: &VideoSource) {
    ui.frame();
    assert!(!source.is_visible());
    let before = ui.ui.stats();
    for _ in 0..3 {
        source.push(solid(8, 8, GREEN));
        assert!(!Runtime::has_pending_work());
        assert_eq!(ui.ui.next_wakeup(), Wakeup::Idle);
    }
    ui.frame();
    assert_eq!(work(before, ui.ui.stats()), (0, 0, 0, 0));
    assert_eq!(source.stats().dropped, 0);
}

#[test]
fn a_video_nobody_sees_causes_no_work() {
    let source = VideoSource::new();
    for hide in ["opacity", "offscreen", "clipped", "display"] {
        let shown = source.clone();
        let mut ui = Harness::new(move |_| {
            let tile = video(&shown).width(100.0).height(60.0);
            match hide {
                "opacity" => column().child(column().opacity(0.0).child(tile)),
                "offscreen" => column().child(tile.position(Position::Absolute).left(-500.0)),
                "clipped" => column().child(
                    column()
                        .height(40.0)
                        .overflow(Overflow::Hidden)
                        .child(row().height(50.0).shrink(0.0))
                        .child(tile.shrink(0.0)),
                ),
                _ => column().child(
                    column()
                        .width(0.0)
                        .height(0.0)
                        .overflow(Overflow::Hidden)
                        .child(tile),
                ),
            }
        });
        assert_sleeps(&mut ui, &source);
    }
}

#[test]
fn scrolling_a_video_away_stops_it_and_back_shows_the_newest() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .height(100.0)
            .overflow_y(Overflow::Scroll)
            .child(video(&shown).width(100.0).height(60.0).shrink(0.0))
            .child(row().height(600.0).shrink(0.0))
    });
    source.push(solid(8, 8, [10, 0, 0]));
    assert_eq!(ui.render().at(50, 30), [10, 0, 0]);
    assert!(source.is_visible());
    ui.wheel(50.0, 50.0, -200.0);
    ui.advance(2000);
    ui.frame();
    assert_sleeps(&mut ui, &source);
    source.push(solid(8, 8, [20, 0, 0]));
    ui.wheel(50.0, 50.0, 400.0);
    ui.advance(2000);
    ui.frame();
    assert!(source.is_visible());
    assert_eq!(ui.render().at(50, 30), [20, 0, 0]);
}

#[test]
fn a_hidden_window_pauses_its_videos() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| video(&shown).width(100.0).height(60.0));
    source.push(solid(8, 8, [10, 0, 0]));
    ui.frame();
    ui.send(WindowEvent::Occluded(true));
    assert_sleeps(&mut ui, &source);
    source.push(solid(8, 8, [30, 0, 0]));
    ui.send(WindowEvent::Occluded(false));
    assert!(source.is_visible());
    assert_eq!(ui.render().at(50, 30), [30, 0, 0]);
}

#[test]
fn the_placeholder_shows_until_there_is_a_picture() {
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| {
        video(&shown)
            .width(100.0)
            .height(60.0)
            .placeholder(row().bg(BLUE).test_id("placeholder"))
    });
    // It fills the video's box.
    assert_eq!(ui.bounds("placeholder"), Rect::new(0.0, 0.0, 100.0, 60.0));
    assert_eq!(ui.render().at(99, 59), [0, 0, 255]);
    let before = ui.ui.stats();
    source.push(solid(8, 8, GREEN));
    assert_eq!(ui.render().at(99, 59), GREEN);
    assert_eq!(
        work(before, ui.ui.stats()).0 + work(before, ui.ui.stats()).1,
        0
    );
    source.clear();
    assert_eq!(ui.render().at(99, 59), [0, 0, 255]);
}

#[test]
fn dropping_either_side_first_is_fine() {
    // The app lets go of its handle: the last picture stays.
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| video(&shown).width(100.0).height(60.0));
    source.push(solid(8, 8, GREEN));
    drop(source);
    assert_eq!(ui.render().at(50, 30), GREEN);

    // The element goes first: pushing still works and wakes nobody.
    let source = VideoSource::new();
    let shown = source.clone();
    let open = std::rc::Rc::new(std::cell::Cell::new(None));
    let slot = open.clone();
    let mut ui = Harness::new(move |cx| {
        let visible = cx.signal(true);
        slot.set(Some(visible));
        column().child(show(visible, move |_| {
            video(&shown).width(100.0).height(60.0)
        }))
    });
    source.push(solid(8, 8, GREEN));
    ui.frame();
    open.get().expect("mounted").set(false);
    ui.frame();
    assert!(videos(ui.ui.scene()).is_empty());
    assert_sleeps(&mut ui, &source);
    assert!(source.push(solid(8, 8, GREEN)));
}

#[test]
fn switching_sources_follows_the_signal() {
    let people = [VideoSource::new(), VideoSource::new()];
    people[0].push(solid(8, 8, [200, 0, 0]));
    people[1].push(solid(8, 8, [0, 0, 200]));
    let shown = people.clone();
    let speaking = std::rc::Rc::new(std::cell::Cell::new(None));
    let slot = speaking.clone();
    let mut ui = Harness::new(move |cx| {
        let index = cx.signal(0);
        slot.set(Some(index));
        video_rx(move || shown[index.get()].clone())
            .width(100.0)
            .height(60.0)
    });
    assert_eq!(ui.render().at(50, 30), [200, 0, 0]);
    speaking.get().expect("mounted").set(1);
    assert_eq!(ui.render().at(50, 30), [0, 0, 200]);
    assert!(!people[0].is_visible() && people[1].is_visible());
    assert!(people[0].push(solid(8, 8, GREEN)));
    assert!(!Runtime::has_pending_work());
    people[1].push(solid(8, 8, GREEN));
    assert_eq!(ui.render().at(50, 30), GREEN);
}

fn framed(width: f32, color: Color, fit: ImageFit, frame: VideoFrame) -> Pixels {
    let source = VideoSource::new();
    source.push(frame);
    let shown = source.clone();
    Harness::new(move |_| {
        column()
            .bg(Color::WHITE)
            .padding(10.0)
            .align(Align::Start)
            .child(
                video(&shown)
                    .fit(fit)
                    .width(100.0)
                    .height(60.0)
                    .radius(16.0)
                    .bg(RED)
                    .border(width, color),
            )
    })
    .render()
}

#[test]
fn a_ring_covers_the_edge_without_a_gap_or_a_shift() {
    // Two halves, so that any change of scale or place would show.
    let halves = || {
        let data: Vec<u8> = (0..32 * 18)
            .flat_map(|i| {
                if i % 32 < 16 {
                    [0, 200, 0, 255]
                } else {
                    [0, 100, 0, 255]
                }
            })
            .collect();
        VideoFrame::bgra(32, 18, VideoPlane::new(data, 128)).expect("a whole picture")
    };
    for width in [1.0, 2.0, 3.0, 4.0] {
        let on = framed(width, BLUE, ImageFit::Cover, halves());
        let off = framed(width, Color::TRANSPARENT, ImageFit::Cover, halves());
        // The red background never shows, neither between ring and picture nor
        // through a ring that is not there.
        for (name, pixels) in [("on", &on), ("off", &off)] {
            for x in 0..120 {
                for y in 0..80 {
                    let [r, g, _] = pixels.at(x, y);
                    assert!(
                        i32::from(r) <= i32::from(g) + 24,
                        "{width} {name}: red at {x},{y}"
                    );
                }
            }
        }
        // Inside the ring both look the same, so nothing jumps when it shows.
        let inner = width.ceil() as u32 + 1;
        for x in 10 + inner..110 - inner {
            for y in 10 + inner..70 - inner {
                if (x > 26 && x < 94) || (y > 26 && y < 54) {
                    let (a, b) = (on.at(x, y), off.at(x, y));
                    let near = a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 1);
                    assert!(near, "{width} at {x},{y}: {a:?} {b:?}");
                }
            }
        }
        // The ring is where the box ends, and without it the picture is.
        assert_eq!(on.at(10, 40), [0, 0, 255]);
        assert_eq!(off.at(10, 40), [0, 200, 0]);
        assert_eq!(off.at(9, 40), WHITE);
    }
}

#[test]
fn fitting_keeps_the_shape_of_the_picture() {
    // A tall picture in a wide box.
    let contain = framed(
        0.0,
        Color::TRANSPARENT,
        ImageFit::Contain,
        solid(9, 16, GREEN),
    );
    assert_eq!(contain.at(60, 40), GREEN);
    // The bars show the element's background.
    assert_eq!(contain.at(20, 40), [255, 0, 0]);
    let cover = framed(
        0.0,
        Color::TRANSPARENT,
        ImageFit::Cover,
        solid(9, 16, GREEN),
    );
    assert_eq!(cover.at(12, 40), GREEN);
    // Rounded: the very corner is the page.
    assert_eq!(cover.at(10, 10), WHITE);
    // A contained picture that nearly fills the box keeps the corners round.
    let nearly = framed(
        0.0,
        Color::TRANSPARENT,
        ImageFit::Contain,
        solid(100, 59, GREEN),
    );
    assert_eq!(nearly.at(10, 11), WHITE);
    assert_eq!(nearly.at(60, 40), GREEN);
}

#[test]
fn a_video_scrolled_away_gives_back_the_picture_it_had_drawn() {
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(vec![0u8; 400]);
    let source = VideoSource::new();
    let shown = source.clone();
    let mut ui = Harness::new(move |_| {
        column()
            .height(100.0)
            .overflow_y(Overflow::Scroll)
            .child(video(&shown).width(100.0).height(60.0).shrink(0.0))
            .child(row().height(600.0).shrink(0.0))
    });
    let frame = VideoFrame::bgra(10, 10, VideoPlane::shared(data.clone(), 40)).expect("fits");
    source.push(frame);
    ui.frame();
    ui.wheel(50.0, 50.0, -200.0);
    ui.advance(2000);
    ui.frame();
    // The source moves on; nothing may hold the old picture for the hidden box.
    source.push(solid(10, 10, GREEN));
    assert_eq!(Arc::strong_count(&data), 1);
}

/// A virtual list 140 high whose rows each show a stream of their own.
fn list_of_videos(cx: Scope, sources: Vec<VideoSource>) -> Element {
    let items = cx.signal((0..sources.len()).collect::<Vec<_>>());
    virtual_list(
        items,
        70.0,
        |&i| i,
        move |_, item| {
            let source = &sources[item.get_untracked()];
            row()
                .height(70.0)
                .child(video(source).width(100.0).height(60.0))
        },
    )
    .height(140.0)
}

#[test]
fn videos_in_the_rows_of_a_virtual_list_stop_with_their_row_and_come_back() {
    let sources: Vec<VideoSource> = (0..100).map(|_| VideoSource::new()).collect();
    let shown = sources.clone();
    let mut ui = Harness::new(move |cx| list_of_videos(cx, shown));
    for (at, source) in sources.iter().enumerate() {
        source.push(solid(8, 8, [at as u8, 100, 0]));
    }
    let pixels = ui.render();
    assert_eq!(pixels.at(50, 30), [0, 100, 0]);
    assert_eq!(pixels.at(50, 100), [1, 100, 0]);
    assert!(sources[0].is_visible());
    assert!(!sources[60].is_visible(), "no row, so no watcher");

    // Forty rows down: every box shows its own stream, none a recycled one.
    ui.wheel(50.0, 50.0, -2800.0);
    ui.advance(2000);
    let pixels = ui.render();
    assert_eq!(pixels.at(50, 30), [40, 100, 0]);
    assert_eq!(pixels.at(50, 100), [41, 100, 0]);
    // The first row is gone and its stream wakes nothing.
    assert_sleeps(&mut ui, &sources[0]);

    sources[0].push(solid(8, 8, [200, 0, 0]));
    ui.wheel(50.0, 50.0, 4000.0);
    ui.advance(2000);
    assert_eq!(ui.render().at(50, 30), [200, 0, 0], "the newest picture");
}

#[test]
fn a_video_under_a_popup_that_blurs_it_keeps_both_right() {
    let source = VideoSource::new();
    let shown = source.clone();
    let open = std::rc::Rc::new(std::cell::Cell::new(None));
    let capture = open.clone();
    // The test app draws each frame from its damage and compares that with a
    // full drawing, so a repaint that misses what the blur reads fails here.
    let mut app = mara_testing::TestApp::builder()
        .size(240.0, 160.0)
        .build(move |cx| {
            let popup = cx.signal(false);
            capture.set(Some(popup));
            column()
                .padding(10.0)
                .child(video(&shown).width(220.0).height(140.0))
                .child(overlay(popup, Overlay::at(Point::new(60.0, 50.0)), |_| {
                    column()
                        .width(90.0)
                        .height(60.0)
                        .backdrop_blur(8.0)
                        .child(row().width(30.0).height(30.0).bg(Color::hex(0x00ff00)))
                }))
        });
    source.push(solid(16, 16, [120, 0, 0]));
    app.advance(16);
    open.get().expect("signal").set(true);
    app.advance(400);
    let at = |app: &mara_testing::TestApp, x, y| app.pixels().rgba_at(x, y);
    assert_eq!(at(&app, 70, 60), [0, 255, 0, 255], "drawn over the video");
    assert_eq!(
        at(&app, 130, 95),
        [120, 0, 0, 255],
        "seen through the glass"
    );
    for level in [160, 200, 90] {
        source.push(solid(16, 16, [level, 0, 0]));
        app.advance(16);
        assert_eq!(at(&app, 70, 60), [0, 255, 0, 255]);
        assert_eq!(at(&app, 130, 95), [level, 0, 0, 255]);
        assert_eq!(at(&app, 20, 20), [level, 0, 0, 255]);
    }
    open.get().expect("signal").set(false);
    app.advance(400);
    assert_eq!(at(&app, 70, 60), [90, 0, 0, 255]);
    app.assert_idle();
}
