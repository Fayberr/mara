//! Targeted stress tests for nested effects, zero-size viewports, and focus removal.

use mara_scene::{Filter, Glass};
use mara_testing::{Color, TestApp, test_id};
use mara_ui::{Filters, prelude::*};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn range(&mut self, max: usize) -> usize {
        if max == 0 {
            0
        } else {
            (self.next_u64() as usize) % max
        }
    }

    fn f32_range(&mut self, lo: f32, hi: f32) -> f32 {
        let t = ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32);
        lo + (hi - lo) * t
    }
}

#[test]
fn edge_cases_zero_size_nested_effects_and_scroll_hit() {
    let mut app_state = None;
    let mut app = TestApp::builder()
        .size(300.0, 240.0)
        .verify_damage(true)
        .build(|cx| {
            let offset_y = cx.signal(0.0_f32);
            let child_opacity = cx.signal(1.0_f32);
            let overlay_on = cx.signal(true);
            let blur_radius = cx.signal(4.0_f32);
            let count = cx.signal(0u32);
            let items = cx.signal((0..12).collect::<Vec<u32>>());
            app_state = Some((
                offset_y,
                child_opacity,
                overlay_on,
                blur_radius,
                count,
                items,
            ));

            stack().bg(Color::hex(0xf8fafc)).child(
                column()
                    .size(280.0)
                    .overflow(Overflow::Scroll)
                    .test_id("outer")
                    .padding(8.0)
                    .gap(8.0)
                    .child(
                        stack()
                            .height(160.0)
                            .shrink(0.0)
                            .radius(18.0)
                            .overflow(Overflow::Hidden)
                            .child(
                                row()
                                    .size(90.0)
                                    .radius(14.0)
                                    .translate_rx(move || (offset_y.get() * 0.5, offset_y.get()))
                                    .opacity_rx(child_opacity)
                                    .bg(Color::hex(0x0ea5e9))
                                    .shadow(Shadow::new(4.0, 6.0, 12.0, Color::rgba8(0, 0, 0, 80))),
                            )
                            .child(show(overlay_on, move |_| {
                                row()
                                    .absolute()
                                    .left(30.0)
                                    .top(20.0)
                                    .size(120.0)
                                    .radius(16.0)
                                    .bg(Color::rgba8(255, 255, 255, 100))
                                    .backdrop_blur_rx(blur_radius)
                                    .glass(Glass::default())
                                    .border(1.0, Color::rgba8(255, 255, 255, 200))
                            })),
                    )
                    .child(each(
                        items,
                        |i| *i,
                        move |_, item| {
                            let id = item.get_untracked();
                            row()
                                .height(28.0)
                                .shrink(0.0)
                                .padding((4.0, 8.0))
                                .bg(Color::WHITE)
                                .border(1.0, Color::hex(0xe2e8f0))
                                .on_click(move || count.update(|c| *c += 1))
                                .child(format!("Row {id}"))
                        },
                    )),
            )
        });
    let (offset_y, child_opacity, overlay_on, blur_radius, count, items) =
        app_state.expect("state");

    app.resize(0.0, 0.0);
    app.render();
    app.resize(1.0, 1.0);
    app.render();
    app.resize(300.0, 240.0);
    app.assert_idle();

    let mut rng = Rng::new(0x1337_c0de_f00d_9999);
    for step in 0..1000 {
        match rng.range(10) {
            0 => {
                offset_y.set(rng.f32_range(-20.0, 80.0));
                app.render();
            }
            1 => {
                child_opacity.set(rng.f32_range(0.0, 1.0));
                app.render();
            }
            2 => {
                overlay_on.update(|v| *v = !*v);
                app.render();
            }
            3 => {
                blur_radius.set(rng.f32_range(0.0, 18.0));
                app.render();
            }
            4 => {
                let dy = rng.f32_range(-160.0, 160.0);
                app.scroll(test_id("outer"), (0.0, dy));
            }
            5 => {
                let x = rng.f32_range(0.0, 300.0);
                let y = rng.f32_range(0.0, 240.0);
                app.click_at(x, y);
            }
            6 => {
                items.update(|list| {
                    if list.len() > 2 && rng.range(2) == 0 {
                        list.remove(rng.range(list.len()));
                    } else if list.len() < 24 {
                        list.push(step as u32 + 100);
                    }
                });
                app.render();
            }
            7 => {
                app.set_scale([0.5, 1.0, 1.5, 2.0][rng.range(4)]);
            }
            8 => {
                app.resize(rng.f32_range(40.0, 360.0), rng.f32_range(40.0, 300.0));
            }
            _ => {
                // Past the second a scrollbar stays after a scroll step.
                app.advance(2000);
                app.assert_idle();
            }
        }
    }
    let _ = count.get_untracked();
    app.advance(2000);
    app.assert_idle();
}

#[test]
fn remove_focused_and_hovered_item_and_nested_opacity_backdrop() {
    let mut state = None;
    let mut app = TestApp::builder()
        .size(320.0, 240.0)
        .verify_damage(true)
        .build(|cx| {
            let items = cx.signal(vec!["First".to_string(), "Second".to_string()]);
            let group_opacity = cx.signal(0.8_f32);
            let bg_shift = cx.signal(0.0_f32);
            let blur_on = cx.signal(true);
            state = Some((items, group_opacity, bg_shift, blur_on));

            stack()
                .opacity_rx(group_opacity)
                .child(
                    row()
                        .size(100.0)
                        .bg(Color::hex(0xef4444))
                        .translate_rx(move || (bg_shift.get(), 0.0)),
                )
                .child(show(blur_on, |_| {
                    row()
                        .absolute()
                        .left(40.0)
                        .top(20.0)
                        .size(120.0)
                        .bg(Color::rgba8(255, 255, 255, 120))
                        .backdrop_blur(6.0)
                        .filter(Filters::from(Filter::DropShadow {
                            offset: mara_testing::Point::new(2.0, 3.0),
                            blur: 4.0,
                            color: Color::rgba8(0, 0, 0, 80),
                        }))
                }))
                .child(column().padding(8.0).gap(4.0).child(each(
                    items,
                    |s| s.clone(),
                    |_, item| {
                        let label = item.get_untracked();
                        row()
                            .test_id(format!("item-{label}"))
                            .padding(6.0)
                            .bg(Color::WHITE)
                            .on_click(|| {})
                            .child(label)
                    },
                )))
        });
    let (items, group_opacity, bg_shift, blur_on) = state.expect("state");

    // Hover and focus an item, then remove it while hovered & focused.
    app.click(test_id("item-First"));
    assert_eq!(app.ui().focused(), app.find(test_id("item-First")));
    items.set(vec!["Second".to_string()]);
    app.render();
    assert_eq!(app.ui().focused(), None);
    app.key("Tab");
    app.key("Space");

    // Shrink text and move sibling behind a filtered backdrop inside an opacity layer.
    for (shift, op, on) in [
        (30.0, 0.5, true),
        (80.0, 1.0, true),
        (10.0, 0.25, false),
        (50.0, 0.9, true),
        (0.0, 1.0, true),
    ] {
        bg_shift.set(shift);
        group_opacity.set(op);
        blur_on.set(on);
        app.render();
    }
    items.set(vec![]);
    app.render();
    app.assert_idle();
}
