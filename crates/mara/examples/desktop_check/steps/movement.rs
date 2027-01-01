//! Elements that glide: a list that becomes a page about one of its items, and tiles in a new
//! order.

use super::lamp::LATE;
use crate::frames::{Frames, Pace};
use crate::session::*;
use mara::prelude::*;
use std::time::{Duration, Instant};

const PLACES: [(&str, u32, u32); 6] = [
    ("Lake", 0x0f766e, 0x5eead4),
    ("Dunes", 0xb45309, 0xfcd34d),
    ("Harbor", 0x1d4ed8, 0x93c5fd),
    ("Forest", 0x15803d, 0xbef264),
    ("Dusk", 0xbe185d, 0xfdba74),
    ("Ridge", 0x475569, 0xcbd5e1),
];
/// As long as one of these movements is measured.
const MEASURED: Duration = Duration::from_millis(600);

fn spring() -> Spring {
    Spring::new(260.0, 28.0)
}

fn picture(i: usize) -> Element {
    let (_, from, to) = PLACES[i];
    row()
        .bg(linear_gradient(135.0, [Color::hex(from), Color::hex(to)]))
        .shared(format!("picture-{i}"), spring())
}

fn name(i: usize) -> Element {
    text(PLACES[i].0).shared(format!("name-{i}"), spring())
}

pub fn page(cx: Scope, probe: Probe) -> Element {
    for (key, label) in [
        ("open", "A picture turns into its page and back"),
        ("tiles", "The tiles glide to new places"),
    ] {
        probe.expect(key, label);
    }
    let frames = use_context::<Frames>().unwrap_or_default();
    // Adds up over all tries: one alone has few frames.
    let total = cx.signal([Pace::default(), Pace::default()]);
    let measure = move |which: usize| {
        if try_use_window().is_none() {
            return;
        }
        let (frames, begun) = (frames.clone(), Instant::now());
        cx.timeout(MEASURED, move || {
            let pace = frames.between(begun, Instant::now());
            total.update(|t| t[which].add(pace));
            let pace = total.with_untracked(|t| t[which].clone());
            if pace.enough() {
                let key = ["open", "tiles"][which];
                probe.judge(key, pace.slow() <= LATE, pace.words());
            }
        });
    };
    let open = cx.signal(None::<usize>);
    let change = measure.clone();
    let go = move |to: Option<usize>| {
        change(0);
        open.set(to);
    };
    let places = dynamic(move |_| match open.get() {
        Some(i) => {
            let go = go.clone();
            column()
                .gap(10.0)
                .align(Align::Start)
                .cursor(CursorIcon::Pointer)
                .on_click(move || go(None))
                .child(picture(i).width(pct(100.0)).height(200.0).radius(18.0))
                .child(name(i).font_size(28.0))
                .child(hint(
                    "Click to go back. You can also do so while it still moves.",
                ))
        }
        None => grid()
            .grid_columns(Tracks::auto_fill(150.0))
            .gap(16.0)
            .children((0..PLACES.len()).map(|i| {
                let go = go.clone();
                column()
                    .gap(6.0)
                    .align(Align::Start)
                    .cursor(CursorIcon::Pointer)
                    .role(Role::Button)
                    .aria_label(PLACES[i].0)
                    .on_click(move || go(Some(i)))
                    .child(picture(i).width(pct(100.0)).height(84.0).radius(8.0))
                    .child(name(i))
            })),
    });

    let order = cx.signal((0..12_usize).collect::<Vec<_>>());
    let wide = cx.signal(false);
    let tile = |_: Scope, number: Signal<usize>| {
        let i = number.get_untracked();
        let (_, color, _) = PLACES[i % PLACES.len()];
        row()
            .height(44.0)
            .radius(8.0)
            .center()
            .bg(Color::hex(color))
            .color(Color::WHITE)
            .glide(spring())
            .child(text((i + 1).to_string()).font_weight(weight::SEMIBOLD))
    };
    let mix = move || {
        measure(1);
        // Every press the same walk through the tiles, so that two runs can be compared.
        order.update(|o| {
            o.reverse();
            o.rotate_left(5);
            o.swap(1, 7);
        });
        wide.update(|w| *w = !*w);
    };
    column()
        .gap(16.0)
        .child(panel().min_height(290.0).child(places))
        .child(
            panel()
                .child(line().child(button("Arrange the tiles anew").on_click(mix)))
                .child(
                    grid()
                        .grid_columns_rx(move || Tracks::from(if wide.get() { 4 } else { 6 }))
                        .gap(10.0)
                        .min_height(152.0)
                        .align_content(Justify::Start)
                        .child(each(order, |i| *i, tile)),
                ),
        )
}
