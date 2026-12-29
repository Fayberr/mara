//! Skipping unchanged subtrees must never change what is drawn. A random walk
//! over scrolling, moving and restyling compares every frame with a paint that
//! uses no cache at all.

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_ui::{Point, Shadow};
use std::cell::Cell;
use std::rc::Rc;

/// A small linear congruential generator: reproducible without a dependency.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.below(10_000) as f32 / 10_000.0)
    }
}

#[derive(Clone, Copy)]
struct Knobs {
    shift: Signal<f32>,
    tall: Signal<bool>,
    raised: Signal<bool>,
    spin: Signal<f32>,
    order: Signal<Vec<u32>>,
    open: Signal<bool>,
}

fn row_view(knobs: Knobs, i: u32) -> Element {
    let own = move || knobs.order.with(|o| o.len() as u32) % 7 == i % 7;
    row()
        .shrink(0.0)
        .gap(4.0)
        .bg(Color::hex(0xf1f5f9))
        .hover(|s| s.bg(Color::hex(0xbfdbfe)))
        .test_id(format!("row-{i}"))
        // Reordered rows glide, which moves them without any style changing.
        .transition(Transition::new([Prop::Position], ms(150), Ease::LINEAR))
        .height_rx(move || {
            if own() && knobs.tall.get() {
                44.0
            } else {
                20.0
            }
        })
        .child(square(knobs, i))
        .child(text(format!("Row {i}")))
}

/// Far outside its row when moved, so it can show while the row is out of view.
fn square(knobs: Knobs, i: u32) -> Element {
    let square = row()
        .size(12.0)
        .bg(Color::hex(0xef4444))
        .shadow(Shadow::new(0.0, 6.0, 8.0, Color::BLACK))
        .translate_rx(move || {
            (
                0.0,
                if i.is_multiple_of(5) {
                    knobs.shift.get()
                } else {
                    0.0
                },
            )
        })
        .rotate_rx(move || {
            if i.is_multiple_of(3) {
                knobs.spin.get()
            } else {
                0.0
            }
        });
    // Only a few: a z_index keeps everything above it from being cached.
    if i.is_multiple_of(11) {
        square.z_index_rx(move || i32::from(knobs.raised.get()))
    } else {
        square
    }
}

fn view(out: Rc<Cell<Option<Knobs>>>) -> impl FnOnce(Scope) -> Element {
    move |cx| {
        let knobs = Knobs {
            shift: cx.signal(0.0),
            tall: cx.signal(false),
            raised: cx.signal(false),
            spin: cx.signal(0.0),
            order: cx.signal((0..60).collect()),
            open: cx.signal(false),
        };
        out.set(Some(knobs));
        column()
            .height(240.0)
            .overflow(Overflow::Scroll)
            .test_id("page")
            .child(
                column()
                    .height(90.0)
                    .shrink(0.0)
                    .overflow(Overflow::Scroll)
                    .test_id("inner")
                    .children((100..120).map(|i| row_view(knobs, i))),
            )
            .child(each(
                knobs.order,
                |i| *i,
                move |_, i| row_view(knobs, i.get()),
            ))
            .child(overlay(knobs.open, Overlay::popover(), |_| {
                column().width(80.0).height(30.0).bg(Color::hex(0x111827))
            }))
    }
}

fn run(seed: u64) {
    let out = Rc::new(Cell::new(None));
    let mut app = TestApp::builder()
        .size(160.0, 240.0)
        .verify_damage(false)
        .build(view(out.clone()));
    let knobs = out.get().expect("mounted");
    let mut random = Random(seed);
    for step in 0..400 {
        match random.below(12) {
            0 => app.scroll(
                test_id("page"),
                Point::new(0.0, random.between(-300.0, 300.0)),
            ),
            1 => app.scroll(
                test_id("inner"),
                Point::new(0.0, random.between(-90.0, 90.0)),
            ),
            2 => {
                knobs.shift.set(random.between(-400.0, 400.0));
            }
            3 => {
                knobs.tall.update(|t| *t = !*t);
            }
            4 => {
                knobs.raised.update(|r| *r = !*r);
            }
            5 => {
                knobs.spin.set(random.between(0.0, 90.0));
            }
            6 => {
                knobs.order.update(|o| {
                    let at = random.below(o.len() as u64) as usize;
                    let item = o.remove(at);
                    if random.below(3) > 0 {
                        let to = random.below(o.len() as u64 + 1) as usize;
                        o.insert(to, item);
                    }
                });
            }
            7 => {
                knobs.open.update(|o| *o = !*o);
            }
            8 => app.move_to(random.between(0.0, 160.0), random.between(0.0, 240.0)),
            9 => app.resize(random.between(80.0, 200.0), random.between(100.0, 300.0)),
            _ => app.advance(random.below(200)),
        }
        app.advance(16);
        let now = app.now();
        let cached = format!("{:?}", app.scene());
        app.ui_mut().repaint_from_scratch(now);
        let fresh = format!("{:?}", app.ui().scene());
        assert!(
            cached == fresh,
            "seed {seed}, step {step}: {}\n{}",
            difference(&cached, &fresh),
            app.tree()
        );
    }
}

fn difference(a: &str, b: &str) -> String {
    let at = a
        .bytes()
        .zip(b.bytes())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let from = at.saturating_sub(200);
    let cut = |s: &str| {
        s.get(from..(at + 200).min(s.len()))
            .unwrap_or_default()
            .to_string()
    };
    format!("cached ..{}\nfresh  ..{}", cut(a), cut(b))
}

#[test]
fn skipped_subtrees_never_change_the_picture() {
    for seed in [1, 7, 42, 1234, 98_765] {
        run(seed);
    }
}
