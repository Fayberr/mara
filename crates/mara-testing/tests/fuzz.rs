//! Seeded random interaction fuzzer using `TestApp` with damage verification enabled.

use mara_reactive::Scope;
use mara_scene::{BlendMode, Filter, Glass};
use mara_testing::{Color, Point, Role, TestApp, test_id};
use mara_ui::{Filters, prelude::*};

/// Minimal deterministic PRNG (xorshift64*) so tests need no extra dependencies.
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

#[derive(Clone, PartialEq)]
struct CardItem {
    id: u32,
    title: String,
    active: bool,
    disabled: bool,
    score: i32,
}

#[derive(Clone, Copy)]
struct AppState {
    items: Signal<Vec<CardItem>>,
    next_id: Signal<u32>,
    show_banner: Signal<bool>,
    show_modal: Signal<bool>,
    tab: Signal<usize>,
    show_blur: Signal<bool>,
    effect_mode: Signal<usize>,
    card_angle: Signal<f32>,
    clicks: Signal<u32>,
    opacity: Signal<f32>,
    visible_items: Signal<bool>,
}

fn complex_view(cx: Scope) -> (Element, AppState) {
    let initial = (1..=8)
        .map(|id| CardItem {
            id,
            title: format!("Item #{id}"),
            active: id % 2 == 0,
            disabled: false,
            score: (id as i32) * 10,
        })
        .collect::<Vec<_>>();
    let state = AppState {
        items: cx.signal(initial),
        next_id: cx.signal(9),
        show_banner: cx.signal(true),
        show_modal: cx.signal(false),
        tab: cx.signal(0),
        show_blur: cx.signal(false),
        effect_mode: cx.signal(0),
        card_angle: cx.signal(0.0),
        clicks: cx.signal(0),
        opacity: cx.signal(1.0),
        visible_items: cx.signal(true),
    };

    let s = state;
    let header = row()
        .padding(10.0)
        .gap(8.0)
        .bg(Color::hex(0x1e293b))
        .color(Color::WHITE)
        .align(Align::Center)
        .child(text("Fuzz Board").font_size(16.0).grow(1.0))
        .child(text_rx(move || format!("clicks:{}", s.clicks.get())).test_id("clicks"))
        .child(
            row()
                .role(Role::Button)
                .test_id("add-btn")
                .padding((4.0, 10.0))
                .radius(5.0)
                .bg(Color::hex(0x2563eb))
                .hover(|st| st.bg(Color::hex(0x3b82f6)))
                .active(|st| st.bg(Color::hex(0x1d4ed8)))
                .on_click(move || {
                    let id = s.next_id.get_untracked();
                    s.next_id.set(id + 1);
                    s.clicks.update(|c| *c += 1);
                    s.items.update(|list| {
                        list.push(CardItem {
                            id,
                            title: format!("Item #{id} added"),
                            active: id.is_multiple_of(3),
                            disabled: false,
                            score: (id as i32 * 7) % 100,
                        });
                    });
                })
                .child("+ Add"),
        )
        .child(
            row()
                .role(Role::Button)
                .test_id("modal-btn")
                .padding((4.0, 10.0))
                .radius(5.0)
                .bg(Color::hex(0x7c3aed))
                .on_click(move || {
                    s.clicks.update(|c| *c += 1);
                    s.show_modal.update(|m| *m = !*m);
                })
                .child("Modal"),
        );

    let tabs = row()
        .gap(6.0)
        .padding((6.0, 10.0))
        .bg(Color::hex(0xe2e8f0))
        .children((0..3).map(move |idx| {
            let label = match idx {
                0 => "List",
                1 => "Summary",
                _ => "Effects",
            };
            row()
                .role(Role::Tab)
                .test_id(format!("tab-{idx}"))
                .padding((4.0, 10.0))
                .radius(4.0)
                .bg_rx(move || {
                    if s.tab.get() == idx {
                        Color::WHITE
                    } else {
                        Color::TRANSPARENT
                    }
                })
                .on_click(move || {
                    s.clicks.update(|c| *c += 1);
                    s.tab.set(idx);
                })
                .child(label)
        }));

    let body = dynamic(move |_| match s.tab.get() {
        0 => column()
            .grow(1.0)
            .overflow(Overflow::Scroll)
            .test_id("list-scroll")
            .padding(10.0)
            .gap(6.0)
            .visible_rx(s.visible_items)
            .child(show(s.show_banner, |_| {
                row()
                    .padding(8.0)
                    .radius(6.0)
                    .bg(Color::hex(0xfef3c7))
                    .border(1.0, Color::hex(0xf59e0b))
                    .child(rich_text([
                        span("Notice: ").bold(),
                        span("random items ").color(Color::hex(0x92400e)),
                        inline(row().size(10.0).radius(3.0).bg(Color::hex(0xd97706))),
                        span(" active").link(42),
                    ]))
            }))
            .child(each(
                s.items,
                |it| it.id,
                move |_, item| {
                    let id = item.get_untracked().id;
                    row()
                        .shrink(0.0)
                        .gap(8.0)
                        .padding(8.0)
                        .radius(6.0)
                        .bg(Color::WHITE)
                        .border(1.0, Color::hex(0xcbd5e1))
                        .shadow(Shadow::new(0.0, 1.0, 3.0, Color::rgba8(0, 0, 0, 30)))
                        .hover(|st| st.bg(Color::hex(0xf8fafc)))
                        .disabled_rx(move || item.get().disabled)
                        .align(Align::Center)
                        .child(
                            row()
                                .role(Role::Checkbox)
                                .size(18.0)
                                .radius(4.0)
                                .bg_rx(move || {
                                    if item.get().active {
                                        Color::hex(0x16a34a)
                                    } else {
                                        Color::hex(0xe2e8f0)
                                    }
                                })
                                .on_click(move || {
                                    s.clicks.update(|c| *c += 1);
                                    s.items.update(|list| {
                                        if let Some(it) = list.iter_mut().find(|i| i.id == id) {
                                            it.active = !it.active;
                                        }
                                    });
                                }),
                        )
                        .child(
                            text_rx(move || {
                                let it = item.get();
                                format!("{} ({})", it.title, it.score)
                            })
                            .grow(1.0)
                            .max_lines(1)
                            .ellipsis(true),
                        )
                        .child(
                            row()
                                .role(Role::Button)
                                .padding((2.0, 8.0))
                                .radius(4.0)
                                .bg(Color::hex(0xef4444))
                                .color(Color::WHITE)
                                .on_click(move || {
                                    s.clicks.update(|c| *c += 1);
                                    s.items.update(|list| list.retain(|i| i.id != id));
                                })
                                .child("Del"),
                        )
                },
            )),
        1 => column()
            .grow(1.0)
            .padding(16.0)
            .gap(12.0)
            .overflow(Overflow::Scroll)
            .test_id("summary-scroll")
            .child(text_rx(move || {
                let list = s.items.get();
                let active = list.iter().filter(|i| i.active).count();
                format!("Total: {}, Active: {}", list.len(), active)
            }))
            .child(divider())
            .child(
                row()
                    .height(90.0)
                    .overflow(Overflow::Scroll)
                    .gap(8.0)
                    .children((0..10).map(|i| {
                        column()
                            .width(70.0)
                            .shrink(0.0)
                            .padding(8.0)
                            .radius(8.0)
                            .bg(Color::hex(0x38bdf8))
                            .child(format!("Tile {i}"))
                            .child(
                                svg_path("M4 12l6 6L20 6")
                                    .view_box(0.0, 0.0, 24.0, 24.0)
                                    .size(16.0)
                                    .stroke(2.0, Color::WHITE),
                            )
                    })),
            )
            .child(
                canvas(move |p, size| {
                    let count = s.items.get().len().min(20) as f32;
                    let w = (size.width * (count / 20.0)).max(2.0);
                    p.fill_rect(
                        mara_types::Rect::new(0.0, 0.0, size.width, size.height),
                        Color::hex(0xe2e8f0),
                    );
                    p.fill_rect(
                        mara_types::Rect::new(0.0, 0.0, w, size.height),
                        Color::hex(0x0ea5e9),
                    );
                })
                .height(24.0),
            ),
        _ => stack()
            .grow(1.0)
            .padding(16.0)
            .overflow(Overflow::Hidden)
            .child(
                row()
                    .size(160.0)
                    .radius(24.0)
                    .opacity_rx(s.opacity)
                    .bg(linear_gradient(
                        135.0,
                        [Color::hex(0x3b82f6), Color::hex(0xec4899)],
                    ))
                    .rotate_rx(s.card_angle)
                    .mask(linear_gradient(
                        180.0,
                        [Color::WHITE, Color::rgba8(255, 255, 255, 40)],
                    ))
                    .filter_rx(move || match s.effect_mode.get() {
                        0 => Filters::default(),
                        1 => Filters::from(Filter::Blur(3.0)),
                        2 => Filters::from(Filter::DropShadow {
                            offset: Point::new(4.0, 6.0),
                            blur: 5.0,
                            color: Color::rgba8(0, 0, 0, 90),
                        }),
                        _ => Filters::from([Filter::Saturate(1.5), Filter::HueRotate(45.0)]),
                    }),
            )
            .child(show(s.show_blur, move |_| {
                row()
                    .absolute()
                    .left(40.0)
                    .top(40.0)
                    .size(140.0)
                    .radius(16.0)
                    .bg(Color::rgba8(255, 255, 255, 90))
                    .backdrop_blur(8.0)
                    .glass(Glass::default())
                    .blend(BlendMode::Normal)
                    .border(1.0, Color::rgba8(255, 255, 255, 180))
                    .child(text("Glass layer").padding(12.0))
            })),
    });

    let root = stack()
        .bg(Color::hex(0xf1f5f9))
        .child(column().child(header).child(tabs).child(body))
        .child(show(s.show_modal, move |_| {
            stack()
                .z_index(10)
                .bg(Color::rgba8(15, 23, 42, 120))
                .center()
                .child(
                    column()
                        .width(220.0)
                        .padding(16.0)
                        .gap(10.0)
                        .radius(10.0)
                        .bg(Color::WHITE)
                        .shadow(Shadow::new(0.0, 8.0, 20.0, Color::rgba8(0, 0, 0, 80)))
                        .transform(Transform3d::new().perspective(500.0).rotate_y(0.25))
                        .child(text("Overlay Dialog").font_size(16.0))
                        .child(
                            row()
                                .role(Role::Button)
                                .test_id("close-modal")
                                .padding((6.0, 12.0))
                                .radius(5.0)
                                .bg(Color::hex(0x0f172a))
                                .color(Color::WHITE)
                                .on_click(move || s.show_modal.set(false))
                                .child("Close"),
                        ),
                )
        }));

    (root, state)
}

fn run_fuzz(seed: u64, steps: usize) {
    let mut state_slot = None;
    let mut app = TestApp::builder()
        .size(420.0, 320.0)
        .verify_damage(true)
        .build(|cx| {
            let (el, state) = complex_view(cx);
            state_slot = Some(state);
            el
        });
    let state = state_slot.expect("state initialized");
    let mut rng = Rng::new(seed);

    let scales = [0.75_f32, 1.0, 1.25, 1.333, 1.5, 2.0];
    let keys = [
        "Tab",
        "Shift+Tab",
        "Space",
        "Enter",
        "Escape",
        "Ctrl+A",
        "ArrowDown",
    ];
    let titles = [
        "Short",
        "Longer wrapping text label here",
        "مرحبا",
        "שלום",
        "",
    ];

    for step in 0..steps {
        let (vp, _) = app.ui().viewport();
        let choice = rng.range(26);
        match choice {
            0..=3 => {
                let x = rng.f32_range(0.0, vp.width.max(1.0));
                let y = rng.f32_range(0.0, vp.height.max(1.0));
                app.click_at(x, y);
            }
            4 => {
                let x = rng.f32_range(0.0, vp.width.max(1.0));
                let y = rng.f32_range(0.0, vp.height.max(1.0));
                app.move_to(x, y);
            }
            5 => {
                if app.find(test_id("add-btn")).is_some() {
                    app.click(test_id("add-btn"));
                }
            }
            6 => {
                if app.find(test_id("list-scroll")).is_some() {
                    let dy = rng.f32_range(-200.0, 200.0);
                    app.scroll(test_id("list-scroll"), (0.0, dy));
                }
            }
            7 => {
                let id = state.next_id.get_untracked();
                state.next_id.set(id + 1);
                let active = rng.range(2) == 0;
                let disabled = rng.range(5) == 0;
                let score = rng.range(200) as i32 - 50;
                let t = titles[rng.range(titles.len())];
                state.items.update(|list| {
                    if list.len() < 40 {
                        let pos = rng.range(list.len() + 1);
                        list.insert(
                            pos,
                            CardItem {
                                id,
                                title: format!("{t} #{id}"),
                                active,
                                disabled,
                                score,
                            },
                        );
                    }
                });
                app.render();
            }
            8 => {
                state.items.update(|list| {
                    if !list.is_empty() {
                        let idx = rng.range(list.len());
                        list.remove(idx);
                    }
                });
                app.render();
            }
            9 => {
                state.items.update(|list| {
                    if list.len() >= 2 {
                        let a = rng.range(list.len());
                        let b = rng.range(list.len());
                        list.swap(a, b);
                    }
                });
                app.render();
            }
            10 => {
                let new_score = rng.range(500) as i32;
                let new_title = titles[rng.range(titles.len())];
                state.items.update(|list| {
                    if !list.is_empty() {
                        let idx = rng.range(list.len());
                        list[idx].active = !list[idx].active;
                        if rng.range(3) == 0 {
                            list[idx].disabled = !list[idx].disabled;
                        }
                        list[idx].score = new_score;
                        list[idx].title = new_title.into();
                    }
                });
                app.render();
            }
            11 => {
                state.show_banner.update(|b| *b = !*b);
                app.render();
            }
            12 => {
                state.show_modal.update(|m| *m = !*m);
                app.render();
            }
            13 => {
                state.tab.set(rng.range(3));
                app.render();
            }
            14 => {
                state.show_blur.update(|b| *b = !*b);
                app.render();
            }
            15 => {
                let w = if rng.range(12) == 0 {
                    rng.f32_range(16.0, 90.0)
                } else {
                    rng.f32_range(120.0, 640.0).round()
                };
                let h = if rng.range(12) == 0 {
                    rng.f32_range(16.0, 90.0)
                } else {
                    rng.f32_range(100.0, 480.0).round()
                };
                app.resize(w, h);
            }
            16 => {
                let s = scales[rng.range(scales.len())];
                app.set_scale(s);
            }
            17 => {
                let k = keys[rng.range(keys.len())];
                app.key(k);
            }
            18 => {
                let x1 = rng.f32_range(0.0, vp.width.max(1.0));
                let y1 = rng.f32_range(0.0, vp.height.max(1.0));
                let x2 = rng.f32_range(0.0, vp.width.max(1.0));
                let y2 = rng.f32_range(0.0, vp.height.max(1.0));
                app.drag((x1, y1), (x2, y2));
            }
            19 => {
                state.effect_mode.set(rng.range(4));
                app.render();
            }
            20 => {
                state.card_angle.set(rng.f32_range(-45.0, 45.0));
                app.render();
            }
            21 => {
                state.opacity.set(rng.f32_range(0.0, 1.0));
                app.render();
            }
            22 => {
                state.visible_items.update(|v| *v = !*v);
                app.render();
            }
            23 => {
                if app.find(test_id("summary-scroll")).is_some() {
                    let dx = rng.f32_range(-150.0, 150.0);
                    let dy = rng.f32_range(-150.0, 150.0);
                    app.scroll(test_id("summary-scroll"), (dx, dy));
                }
            }
            24 => {
                app.type_text("ab");
            }
            _ => {
                app.advance(rng.range(50) as u64);
            }
        }

        if step % 200 == 199 {
            // Past the second a scrollbar stays after a scroll step.
            app.advance(2000);
            app.assert_idle();
        }
    }

    app.advance(2000);
    app.assert_idle();
}

#[test]
fn seeded_random_interaction_hunt() {
    run_fuzz(0x5eed_cafe_1234_5678, 1500);
    run_fuzz(0xdead_beef_0000_0042, 1500);
}
