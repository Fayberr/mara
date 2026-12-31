//! Timings for the report, not assertions. Run with
//! `scripts/cargo test --release -p mara-ui --test bench -- --ignored --nocapture`.

mod common;

use common::Harness;
use mara_reactive::Signal;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

const ROWS: u32 = 2000;

fn timed<R>(what: &str, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let result = f();
    println!("{what}: {:.3} ms", start.elapsed().as_secs_f64() * 1e3);
    result
}

#[test]
#[ignore = "measurement, run by hand in release"]
fn two_thousand_rows() {
    let handle: Rc<Cell<Option<Signal<String>>>> = Rc::default();
    let out = handle.clone();
    // Five nodes per row, all of them on screen or in the scroll container.
    let tint: Rc<Cell<Option<Signal<bool>>>> = Rc::default();
    let tinted = tint.clone();
    let mut ui = timed("mount, style, layout, paint (10k nodes)", || {
        Harness::new(move |cx| {
            let first = cx.signal("row".to_string());
            out.set(Some(first));
            let on = cx.signal(false);
            tinted.set(Some(on));
            column()
                .overflow(Overflow::Scroll)
                .test_id("list")
                .child(text_rx(first).bg_rx(move || {
                    if on.get() {
                        Color::hex(0xfef3c7)
                    } else {
                        Color::WHITE
                    }
                }))
                .children((0..ROWS).map(|i| {
                    row()
                        .gap(8.0)
                        .shrink(0.0)
                        .hover(|s| s.bg(Color::hex(0xf1f5f9)))
                        .child(column().size(16.0).rounded_full().bg(Color::hex(0x6366f1)))
                        .child(text(format!("Item {i}")))
                        .child(spacer())
                        .child(text("12:00"))
                }))
        })
    });
    println!("nodes: {}", ui.ui.stats().nodes);
    timed("idle frame", || {
        ui.frame();
    });
    let signal = handle.get().expect("mounted");
    // Averages, so that the machine's noise shows less.
    const TIMES: u32 = 50;
    let average = |what: &str, mut f: Box<dyn FnMut(u32) + '_>| {
        let start = Instant::now();
        for i in 0..TIMES {
            f(i);
        }
        let each = start.elapsed().as_secs_f64() * 1e3 / f64::from(TIMES);
        println!("{what}: {each:.3} ms (average of {TIMES})");
    };
    let tint = tint.get().expect("mounted");
    average(
        "one color change (paint only)",
        Box::new(|i| {
            tint.set(i % 2 == 0);
            ui.frame();
        }),
    );
    average(
        "one text change",
        Box::new(|i| {
            signal.set(format!("changed {i}"));
            ui.frame();
        }),
    );
    average(
        "hover to another row",
        Box::new(|i| ui.move_to(100.0, 100.0 + 60.0 * (i % 2) as f32)),
    );
    average(
        "scroll one step",
        Box::new(|_| ui.wheel(100.0, 160.0, -40.0)),
    );
    average(
        "accessibility snapshot",
        Box::new(|_| assert!(!ui.ui.access_tree().is_empty())),
    );
}

/// Frame cost while `count` nodes animate, in a window of 400 rows.
fn animating(count: u32, what: &str, moving: fn(Signal<bool>) -> Element) {
    let handle: Rc<Cell<Option<Signal<bool>>>> = Rc::default();
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let on = cx.signal(false);
        out.set(Some(on));
        column()
            .overflow(Overflow::Scroll)
            .children((0..400).map(|i| {
                row()
                    .gap(8.0)
                    .shrink(0.0)
                    .child(if i < count {
                        moving(on)
                    } else {
                        column().size(16.0).bg(Color::hex(0x6366f1))
                    })
                    .child(text(format!("Item {i}")))
            }))
    });
    handle.get().expect("mounted").set(true);
    ui.frame();
    const FRAMES: u32 = 200;
    let before = ui.ui.stats();
    let mut spent = std::time::Duration::ZERO;
    for _ in 0..FRAMES {
        ui.advance(8);
        let start = Instant::now();
        ui.frame();
        spent += start.elapsed();
    }
    let layouts = ui.ui.stats().layout_passes - before.layout_passes;
    println!(
        "{what}, {count} of 400 rows animating: {:.3} ms per frame ({layouts} layout passes)",
        spent.as_secs_f64() * 1e3 / f64::from(FRAMES)
    );
}

fn transform_and_color(on: Signal<bool>) -> Element {
    column()
        .size(16.0)
        .transition(Transition::new(
            [Prop::Bg, Prop::Transform],
            ms(5000),
            Ease::OUT,
        ))
        .bg_rx(move || {
            if on.get() {
                Color::hex(0x22c55e)
            } else {
                Color::hex(0x6366f1)
            }
        })
        .translate_rx(move || (if on.get() { 40.0 } else { 0.0 }, 0.0))
}

fn width(on: Signal<bool>) -> Element {
    column()
        .height(16.0)
        .bg(Color::hex(0x6366f1))
        .transition(Transition::new([Prop::Width], ms(5000), Ease::OUT))
        .width_rx(move || if on.get() { 120.0 } else { 16.0 })
}

#[test]
#[ignore = "measurement, run by hand in release"]
fn animation_frames() {
    for count in [1, 100] {
        animating(count, "color and translate", transform_and_color);
        animating(count, "width (layout)", width);
    }
}

fn scripted(_: Signal<bool>) -> Element {
    let x = Keyframes::new(ms(1000), [(0.0, 0.0), (0.5, 40.0), (1.0, 0.0)])
        .ease(Ease::IN_OUT)
        .forever()
        .play();
    column()
        .size(16.0)
        .bg(Color::hex(0x6366f1))
        .translate_rx(move || (x.get(), 0.0))
}

/// Count it with `perf stat -e instructions:u`, like the canvas ones below.
#[test]
#[ignore = "measurement, run by hand in release"]
fn script_frames() {
    for count in [1, 100] {
        animating(count, "script", scripted);
    }
}

/// Resident memory of this process in MiB (Linux).
fn resident() -> f64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: f64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(0.0);
    pages * 4096.0 / (1024.0 * 1024.0)
}

#[derive(Clone, PartialEq)]
struct Entry {
    id: u32,
    name: String,
}

type Handles = (Signal<Vec<Entry>>, ScrollHandle);

/// `MARA_ROWS` sets the size; run it once per size to compare memory.
#[test]
#[ignore = "measurement, run by hand in release"]
fn virtual_rows() {
    let count: u32 = std::env::var("MARA_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let before = resident();
    let handle: Rc<Cell<Option<Handles>>> = Rc::default();
    let out = handle.clone();
    let mut ui = timed(&format!("virtual_list mount, {count} rows"), || {
        Harness::new(move |cx| {
            let entry = |id| Entry {
                id,
                name: format!("Contact number {id}"),
            };
            let items = cx.signal((0..count).map(entry).collect::<Vec<_>>());
            let scroll = cx.scroll_handle();
            out.set(Some((items, scroll)));
            virtual_list(
                items,
                34.0,
                |e| e.id,
                |_, e| {
                    row()
                        .gap(8.0)
                        .padding(8.0)
                        .child(column().size(18.0).rounded_full().bg(Color::hex(0x6366f1)))
                        .child(text_rx(move || e.get().name))
                },
            )
            .scroll_handle(scroll)
        })
    });
    println!("nodes: {}", ui.ui.stats().nodes);
    println!("memory added by the window: {:.1} MiB", resident() - before);
    let (items, scroll) = handle.get().expect("mounted");

    const FRAMES: u32 = 300;
    let mut total = std::time::Duration::ZERO;
    let mut worst = std::time::Duration::ZERO;
    for _ in 0..FRAMES {
        let start = Instant::now();
        ui.wheel(100.0, 100.0, -47.0);
        let spent = start.elapsed();
        total += spent;
        worst = worst.max(spent);
    }
    println!(
        "scroll frame: {:.3} ms average, {:.3} ms worst, {FRAMES} steps of 47 px",
        total.as_secs_f64() * 1e3 / f64::from(FRAMES),
        worst.as_secs_f64() * 1e3
    );
    scroll.scroll_to_index(count as usize / 2);
    timed("jump to the middle", || {
        ui.frame();
    });
    items.update(|all| {
        let new = (count..count + 100).map(|id| Entry {
            id,
            name: format!("Added {id}"),
        });
        all.splice(0..0, new);
    });
    timed("prepend 100 rows", || {
        ui.frame();
    });
    println!("memory at the end: {:.1} MiB", resident() - before);
}

/// 2400 rectangles drawn anew 300 times, then 300 frames in which only something next to
/// the canvas changes. Count it with `perf stat -e instructions:u <test binary> --ignored
/// --exact canvas_marks_redraw`, and once with `canvas_marks_mount` to take off the start.
fn marks(redraws: u32, neighbors: u32) {
    type Handles = Rc<Cell<Option<(Signal<f32>, Signal<bool>)>>>;
    let handle = Handles::default();
    let out = handle.clone();
    let mut ui = Harness::new(move |cx| {
        let shift = cx.signal(0.0_f32);
        let on = cx.signal(false);
        out.set(Some((shift, on)));
        column()
            .child(row().size(20.0).bg_rx(move || match on.get() {
                true => Color::BLACK,
                false => Color::WHITE,
            }))
            .child(
                canvas(move |p, _| {
                    let dx = shift.get();
                    for y in 0..40 {
                        for x in 0..60 {
                            let fill = [0xb74546, 0x2f6091, 0x55834d][(x + y) % 3];
                            let at = Rect::new(dx + x as f32 * 3.0, y as f32 * 3.0, 2.0, 1.0);
                            p.fill_rect(at, Color::hex(fill));
                        }
                    }
                })
                .width(208.0)
                .height(138.0),
            )
    });
    let (shift, on) = handle.get().expect("mounted");
    timed("canvas redraws", || {
        for i in 0..redraws {
            shift.set((i % 7) as f32);
            ui.frame();
        }
    });
    timed("frames beside a canvas", || {
        for i in 0..neighbors {
            on.set(i % 2 == 0);
            ui.frame();
        }
    });
}

#[test]
#[ignore = "measurement, run by hand in release"]
fn canvas_marks_mount() {
    marks(0, 0);
}

#[test]
#[ignore = "measurement, run by hand in release"]
fn canvas_marks_redraw() {
    marks(300, 0);
}

#[test]
#[ignore = "measurement, run by hand in release"]
fn canvas_marks_beside() {
    marks(0, 300);
}
