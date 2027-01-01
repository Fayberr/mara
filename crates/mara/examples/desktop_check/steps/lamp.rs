//! The lamp of the `model` example, turned by hand, with a count of the frames.

use crate::frames::{Frames, Pace};
use crate::model;
use crate::session::*;
use crate::win;
use mara::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// So many of the frames may come late.
pub const LATE: f32 = 0.1;
const TURNING: Duration = Duration::from_secs(6);

pub fn page(cx: Scope, probe: Probe) -> Element {
    for (key, label) in [
        ("turn", "The lamp turns with the left mouse button"),
        ("zoom", "It comes nearer with the wheel"),
        ("move", "It moves with the right mouse button"),
        ("click", "A click on its head switches the light"),
        ("sliders", "The sliders bend it"),
        ("smooth", "Turning by itself it stays smooth"),
        ("still", "While nothing moves, nothing is drawn"),
    ] {
        probe.expect(key, label);
    }
    let frames = use_context::<Frames>().unwrap_or_default();
    let (lamp, orbit) = (model::Lamp::new(cx), model::orbit());
    let spinning = cx.signal(None::<Instant>);
    // When the camera last moved by hand, and since when.
    let hand = Rc::new(Cell::new(None::<(Instant, Instant)>));

    // Where the lamp last turned to by itself.
    let by_itself = Rc::new(Cell::new(None::<mara::space::Camera>));

    let (moved, own) = (hand.clone(), by_itself.clone());
    let mut last = untrack(|| orbit.camera());
    cx.effect(move || {
        let now = orbit.camera();
        let before = std::mem::replace(&mut last, now);
        if now == before || own.get() == Some(now) || spinning.get_untracked().is_some() {
            return;
        }
        let time = Instant::now();
        let since = moved.get().map_or(time, |(since, _)| since);
        moved.set(Some((since, time)));
        let (far, was) = (now.at - now.target, before.at - before.target);
        untrack(|| {
            if (now.target - before.target).length() > 1e-4 {
                probe.ok("move", "");
            } else if (far.length() - was.length()).abs() > 1e-3 {
                probe.ok("zoom", "");
            } else {
                probe.ok("turn", "");
            }
        });
    });
    let mut bend = (lamp.lean.get_untracked(), lamp.reach.get_untracked());
    cx.effect(move || {
        let now = (lamp.lean.get(), lamp.reach.get());
        if std::mem::replace(&mut bend, now) != now {
            untrack(|| probe.ok("sliders", ""));
        }
    });

    // One round after the other, a small step with every frame.
    let angle = cx.signal(0.0_f32);
    let round = animated(angle, (TURNING, Ease::LINEAR));
    let mut before = 0.0;
    cx.effect(move || {
        let now = round.get();
        if now != before {
            untrack(|| {
                orbit.turn_by(now - before, 0.0);
                by_itself.set(Some(orbit.camera()));
            });
        }
        before = now;
    });
    let count = frames.clone();
    let spin = move || {
        let begun = Instant::now();
        spinning.set(Some(begun));
        angle.update(|a| *a += 360.0);
        let count = count.clone();
        cx.timeout(TURNING, move || {
            spinning.set(None);
            let pace = count.between(begun, Instant::now());
            if pace.enough() {
                probe.judge("smooth", pace.slow() <= LATE, pace.words());
            } else {
                probe.differs("smooth", format!("hardly any frames: {}", pace.words()));
            }
        });
    };

    let mut by_hand = Pace::default();
    // Since when nothing moves, the frames until then, and where the pointer is.
    let mut rest = None::<(Instant, u64, _)>;
    watch(cx, 500, move || {
        let now = Instant::now();
        if let Some((since, until)) = hand.get()
            && now - until > Duration::from_millis(400)
        {
            hand.set(None);
            by_hand.add(frames.between(since, until));
            probe.info("frames while moved by hand", by_hand.words());
            return;
        }
        // Two seconds without a movement of hand or lamp: then there should be no frame.
        let pointer = win::window(TITLE).and_then(win::pointer_in);
        let busy = spinning.get_untracked().is_some() || hand.get().is_some();
        let (since, drawn, at) = *rest.get_or_insert((now, frames.count(), pointer));
        if busy || at != pointer {
            rest = None;
            return;
        }
        if now - since >= Duration::from_secs(2) {
            let more = frames.count() - drawn;
            let seconds = (now - since).as_secs_f32();
            // What this writes on the page is drawn too, and must not count next time.
            let known = probe.status("still") == crate::record::Status::Ok;
            if more == 0 {
                if !known {
                    probe.ok("still", format!("0 frames in {seconds:.1} s"));
                }
                rest = None;
            } else if seconds > 6.0 {
                probe.differs("still", format!("{more} frames in {seconds:.1} s"));
                rest = None;
            }
        }
    });

    // The head switches the light before the click gets here.
    let lit = Rc::new(Cell::new(lamp.on.get_untracked()));
    let before_click = lit.clone();
    let scene = column()
        .grow(1.0)
        .min_width(280.0)
        .height(380.0)
        .on_pointer_down(move |_| before_click.set(lamp.on.get_untracked()))
        .on_click(move || {
            if lamp.on.get_untracked() != lit.get() {
                probe.ok("click", "");
            }
        })
        .child(model::scene(lamp, orbit));
    column()
        .gap(14.0)
        .child(
            row()
                .wrap(true)
                .gap(20.0)
                .child(scene)
                .child(panel().child(model::controls(lamp))),
        )
        .child(
            line()
                .child(
                    button("Let it turn by itself")
                        .primary()
                        .disabled_rx(move || spinning.get().is_some())
                        .on_click(spin),
                )
                .child(hint("for six seconds, and then keep your hands still")),
        )
}
