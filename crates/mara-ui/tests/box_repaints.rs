//! Repainting only what changed gives the same picture as painting all of it, for every
//! kind of background, border, corner and frame. `TestApp` compares the two in each frame.

use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const DARK: Color = Color::hex(0x1e293b);

#[derive(Clone, Copy)]
struct Knobs {
    on: Signal<bool>,
    way: Signal<f32>,
}

fn tiles(knobs: Knobs) -> Vec<Element> {
    let fade = || linear_gradient(45.0, [Color::hex(0x22d3ee), Color::hex(0xa855f7)]);
    let picture = Image::new(ImageId(9), (3, 3), 0, vec![0xff20_4060; 9]);
    let on = move || knobs.on.get();
    let tile = || row().width(90.0).height(50.0).shrink(0.0).bg(Color::WHITE);
    let ring = move || Outline::new(3.0, fade()).offset(if on() { 6.0 } else { -4.0 });
    vec![
        tile().radius(12.0).outline_with_rx(ring),
        tile().bg_rx(move || {
            let size = if on() { 9.0 } else { 13.5 };
            let dots = BgLayer::new(fade()).size(size, size);
            [
                dots.clone().repeat(Repeat::Space).area(BoxArea::Padding),
                dots.repeat(Repeat::Tile),
            ]
        }),
        tile()
            .radius(20.0)
            .border_width((3.0, 9.0, 5.0, 2.0))
            .border_fill_rx(move || linear_gradient(knobs.way.get() * 90.0, [DARK, Color::WHITE])),
        tile()
            .border_width((3.0, 9.0, 5.0, 2.0))
            .border_color(Color::hex(0x64748b))
            .radius(15.0)
            .border_style_rx(move || match on() {
                true => BorderStyle::Groove,
                false => BorderStyle::Double,
            }),
        tile()
            .border(4.0, DARK)
            .border_style(BorderStyle::Dashed)
            .border_dash_offset_rx(knobs.way),
        tile()
            .ellipse()
            .overflow(Overflow::Hidden)
            .shadow([
                Shadow::new(0.0, 4.0, 9.0, DARK),
                Shadow::new(1.0, 2.0, 5.0, DARK).inset(),
            ])
            .child(
                row()
                    .size(45.0)
                    .bg_rx(move || if on() { DARK } else { Color::BLACK }),
            ),
        tile()
            .radius_xy((pct(50.0), 10.0.into()))
            .bg(Color::WHITE.with_alpha(0.3))
            .backdrop_blur(3.0),
        tile().frame_rx(move || {
            let frame = Frame::new(picture.clone(), 1.0).width(if on() { 5.0 } else { 9.0 });
            frame.repeat(Repeat::Round).outset(3.0)
        }),
    ]
}

#[test]
fn partial_repaints_equal_full_ones() {
    for scale in [1.0, 1.25] {
        let handle: Rc<Cell<Option<Knobs>>> = Rc::default();
        let out = handle.clone();
        let mut app = TestApp::builder()
            .size(130.0, 170.0)
            .scale(scale)
            .verify_damage(true)
            .build(move |cx| {
                let knobs = Knobs {
                    on: cx.signal(false),
                    way: cx.signal(0.0),
                };
                out.set(Some(knobs));
                column()
                    .full()
                    .gap(14.0)
                    .padding(16.0)
                    .bg(linear_gradient(0.0, [Color::hex(0xfde68a), Color::WHITE]))
                    .overflow_y(Overflow::Scroll)
                    .test_id("list")
                    .children(tiles(knobs))
            });
        let knobs = handle.get().expect("mounted");
        for step in 0..60 {
            match step % 4 {
                0 => {
                    knobs.on.update(|on| *on = !*on);
                }
                1 | 2 => {
                    knobs.way.update(|way| *way += 0.13);
                }
                _ => app.scroll(test_id("list"), if step < 30 { -31.0 } else { 27.0 }),
            }
            app.render();
        }
    }
}
