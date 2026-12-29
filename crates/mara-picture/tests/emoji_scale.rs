use mara_picture::{EmojiStore, emoji, inline_emoji, provide_emoji_store, sticker};
use mara_reactive::Scope;
use mara_scene::Op;
use mara_scene::host::Wakeup;
use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn blinker_gif() -> Arc<[u8]> {
    let palette = [255, 40, 40, 40, 220, 80];
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, 4, 4, &palette).expect("gif header");
        enc.set_repeat(gif::Repeat::Infinite).expect("gif repeat");
        for idx in [0u8, 1u8] {
            let frame = gif::Frame {
                delay: 10, // 100 ms per frame
                dispose: gif::DisposalMethod::Keep,
                width: 4,
                height: 4,
                buffer: Cow::Owned(vec![idx; 16]),
                ..gif::Frame::default()
            };
            enc.write_frame(&frame).expect("gif frame");
        }
    }
    out.into()
}

#[test]
fn one_emoji_shown_200_times_decodes_once_and_ticks_once_per_frame() {
    let store = EmojiStore::new();
    store.register_bytes("blink", blinker_gif(), None);
    let store_view = store.clone();
    let shared_id = store.image_id("blink").unwrap();

    let mut app = TestApp::builder()
        .size(400.0, 260.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            provide_emoji_store(cx, store_view.clone());
            let mut grid_el = grid().grid_columns(20).gap(2.0).padding(4.0);
            for _ in 0..200 {
                grid_el = grid_el.child(emoji("blink", 16.0));
            }
            grid_el
        });

    let (decodes, ticks0) = store.entry_counts("blink").unwrap();
    assert_eq!(decodes, 1, "200 instances must decode exactly once");
    assert_eq!(ticks0, 1, "200 instances in frame 0 must tick exactly once");

    // All 200 ImageOps share the exact same ImageId (texture-friendly).
    let ids: Vec<_> = app
        .scene()
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Image(im) => Some(im.image.id),
            _ => None,
        })
        .collect();
    assert_eq!(ids.len(), 200);
    assert!(ids.iter().all(|&id| id == shared_id));
    assert!(matches!(app.wakeup(), Wakeup::At(_)));

    // Advance one frame delay -> ticks exactly once more across all 200 copies.
    app.advance(110);
    let (decodes, ticks1) = store.entry_counts("blink").unwrap();
    assert_eq!(decodes, 1);
    assert_eq!(ticks1, 2, "expected 1 tick for frame 1, got {ticks1}");
}

#[test]
fn inline_emoji_renders_inside_rich_text_and_pauses_when_scrolled_out() {
    let store = EmojiStore::new();
    store.register_bytes("pop", blinker_gif(), None);
    let store_view = store.clone();

    let mut app = TestApp::builder()
        .size(300.0, 120.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            provide_emoji_store(cx, store_view.clone());
            column()
                .width(300.0)
                .height(120.0)
                .overflow(Overflow::Scroll)
                .test_id("chat-scroll")
                .child(
                    rich_text([
                        span("Hi "),
                        inline_emoji("pop", 18.0),
                        span(" there "),
                        inline_emoji("pop", 18.0),
                    ])
                    .shrink(0.0),
                )
                .child(sticker("pop", 32.0).shrink(0.0))
                .child(column().height(600.0).shrink(0.0))
        });

    assert_eq!(store.entry_counts("pop"), Some((1, 1)));
    assert!(matches!(app.wakeup(), Wakeup::At(_)));

    // Scroll all inline emoji and sticker out of view -> Idle and no extra ticks.
    app.scroll(test_id("chat-scroll"), (0.0, -400.0));
    app.advance(1500);
    assert_eq!(app.wakeup(), Wakeup::Idle);
    assert_eq!(store.entry_counts("pop"), Some((1, 1)));
}

#[test]
fn measures_1000_inline_animated_emoji_in_virtual_list() {
    let store = EmojiStore::new();
    store.register_bytes("party", blinker_gif(), None);
    let store_view = store.clone();

    let rows: Vec<usize> = (0..100).collect(); // 100 rows x 10 inline emoji = 1,000 total.
    let start = Instant::now();
    let mut app = TestApp::builder()
        .size(480.0, 320.0)
        .verify_damage(false)
        .build(move |cx: Scope| {
            provide_emoji_store(cx, store_view.clone());
            let list = cx.signal(rows);
            virtual_list(
                list,
                32.0,
                |i| *i,
                |_cx, item| {
                    let id = item.get_untracked();
                    let mut runs = vec![span(format!("msg {id}: "))];
                    for _ in 0..10 {
                        runs.push(inline_emoji("party", 16.0));
                        runs.push(span(" "));
                    }
                    row().height(32.0).child(rich_text(runs))
                },
            )
            .width(480.0)
            .height(320.0)
            .test_id("emoji-vlist")
        });
    let mount_ms = start.elapsed().as_secs_f64() * 1000.0;

    let step_start = Instant::now();
    app.advance(110);
    let tick_ms = step_start.elapsed().as_secs_f64() * 1000.0;

    let stats = store.stats();
    assert_eq!(stats.total_decodes, 1);
    assert_eq!(stats.total_ticks, 2);
    assert!(matches!(app.wakeup(), Wakeup::At(_)));
    println!(
        "1000 inline animated emoji virtual_list: mount={mount_ms:.2} ms tick={tick_ms:.2} ms nodes={} decodes={} ticks={}",
        app.stats().nodes,
        stats.total_decodes,
        stats.total_ticks
    );
    // Scroll down: still 1 decode, bounded node count.
    app.scroll(test_id("emoji-vlist"), (0.0, -640.0));
    app.advance(120);
    assert_eq!(store.stats().total_decodes, 1);
    assert!(
        app.stats().nodes < 1_000,
        "virtual list mounted too many nodes: {}",
        app.stats().nodes
    );
    let _ = Duration::ZERO;
}
