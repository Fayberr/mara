//! The caret's shape, color, width and blinking.

mod common;

use common::*;
use mara_testing::{Rect, Role, TestApp, Wakeup, role};
use mara_types::Color;
use mara_ui::{Interactive, LineHeight, Styled, column};
use mara_widgets::{Caret, CaretShape, text_area, text_input};
use std::time::Duration;

const RED: Color = Color::hex(0xdc2626);

fn is_red([r, g, b]: [u8; 3]) -> bool {
    r > 180 && g < 90 && b < 90
}

/// A focused field of 200 by 30 at the top left whose caret is red.
fn field(value: &'static str, scale: f32, caret: Caret) -> Mounted<()> {
    mount_with(
        TestApp::builder().size(240.0, 80.0).scale(scale),
        move |cx| {
            let value = cx.signal(value.to_owned());
            let field = text_input(value)
                .placeholder("Hint")
                .caret(caret.color(RED))
                .autofocus();
            ((), column().width(200.0).child(field))
        },
    )
}

/// The box around everything red in the field, in physical pixels: x, y, width, height.
fn red(app: &mut TestApp) -> Option<(u32, u32, u32, u32)> {
    settle(app);
    seen_red(app)
}

fn seen_red(app: &mut TestApp) -> Option<(u32, u32, u32, u32)> {
    let id = app.find(role(Role::TextInput)).expect("a field");
    let b: Rect = app.ui().bounds(id).expect("laid out");
    let pixels = app.render();
    let s = pixels.width as f32 / 240.0;
    let mut all = Vec::new();
    for y in (b.y * s) as u32..(b.bottom() * s) as u32 {
        for x in (b.x * s) as u32..(b.right() * s) as u32 {
            if is_red(pixels.rgb_at(x, y)) {
                all.push((x, y));
            }
        }
    }
    let x0 = all.iter().map(|p| p.0).min()?;
    let x1 = all.iter().map(|p| p.0).max()?;
    let y0 = all.iter().map(|p| p.1).min()?;
    let y1 = all.iter().map(|p| p.1).max()?;
    Some((x0, y0, x1 + 1 - x0, y1 + 1 - y0))
}

#[test]
fn a_line_has_the_width_asked_for_also_beside_a_placeholder() {
    for scale in [1.0, 1.25, 2.0] {
        for width in [1.0, 2.0, 4.0, 8.0] {
            for value in ["", "abc"] {
                let mut m = field(value, scale, Caret::new().width(width).blink(None));
                let (x, _, w, h) = red(&mut m.app).expect("a caret");
                assert_eq!(w, (width * scale).round() as u32, "{value:?} at {scale}");
                assert!(h > (12.0 * scale) as u32);
                assert!(x >= 1);
            }
        }
    }
}

#[test]
fn a_block_covers_the_next_letter_and_an_underline_runs_below_it() {
    for scale in [1.0, 1.25] {
        let block = Caret::new().shape(CaretShape::Block).blink(None);
        let mut m = field("Wide i", scale, block);
        m.app.key("Home");
        let (_, _, wide, tall) = red(&mut m.app).expect("on the W");
        m.app.key("End");
        let (end, _, room, _) = red(&mut m.app).expect("behind the text");
        m.app.key("Left");
        let (on, _, narrow, _) = red(&mut m.app).expect("on the i");
        assert!(wide > narrow * 2, "{wide} {narrow}");
        assert!(end >= on + narrow - 1 && room > narrow, "{end} {on} {room}");

        let under = Caret::new().shape(CaretShape::Underline).width(2.0);
        let mut m = field("Wide i", scale, under.blink(None));
        m.app.key("Home");
        let (_, _, w, h) = red(&mut m.app).expect("under the W");
        assert!(w.abs_diff(wide) <= 1, "{w} {wide}");
        assert_eq!(h, (2.0 * scale).round() as u32);
        assert!(h * 4 < tall);
    }
}

#[test]
fn a_block_stands_on_the_left_of_its_place_in_right_to_left_text() {
    let block = Caret::new().shape(CaretShape::Block).blink(None);
    let mut m = field("\u{645}\u{631}\u{62D}\u{628}\u{627}", 1.0, block);
    m.app.key("Home");
    let (first, _, width, _) = red(&mut m.app).expect("on the first letter");
    m.app.key("End");
    let (last, _, _, _) = red(&mut m.app).expect("after the last letter");
    assert!(last + width < first, "{last} {first}");
}

#[test]
fn it_blinks_at_its_own_pace_and_a_steady_one_never_wakes() {
    let mut m = field("abc", 1.0, Caret::new().blink(None));
    settle(&mut m.app);
    assert_eq!(m.app.wakeup(), Wakeup::Idle);
    m.app.advance(700);
    assert!(red(&mut m.app).is_some());
    m.app.assert_idle();

    let every = Duration::from_millis(200);
    let mut m = field("abc", 1.0, Caret::new().blink(Some(every)));
    m.app.key("End");
    settle(&mut m.app);
    m.app.key("End");
    m.app.advance(20);
    let seen: Vec<bool> = (0..6)
        .map(|_| {
            assert!(matches!(m.app.wakeup(), Wakeup::At(_)));
            let on = seen_red(&mut m.app).is_some();
            m.app.advance(200);
            on
        })
        .collect();
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    m.app.advance(11_000);
    assert_eq!(m.app.wakeup(), Wakeup::Idle);
    assert!(red(&mut m.app).is_some(), "rests visible");
}

#[test]
fn it_follows_a_signal_and_stands_on_the_right_line() {
    let mut m = mount_with(TestApp::builder().size(240.0, 120.0), |cx| {
        let value = cx.signal(String::from("one\ntwo"));
        let caret = cx.signal(Caret::new().color(RED).blink(None));
        let area = text_area(value)
            .line_height(LineHeight::Px(20.0))
            .caret_rx(caret)
            .autofocus();
        (caret, column().width(200.0).child(area))
    });
    m.app.key("Ctrl+Home");
    let (_, top, line, _) = red(&mut m.app).expect("a line");
    m.state.update(|c| *c = c.shape(CaretShape::Block));
    m.app.advance(0);
    let (_, _, block, _) = red(&mut m.app).expect("a block");
    assert!(block > line * 2, "{block} {line}");
    // On the line break, not on the next line's first letter.
    m.app.key("End");
    let (_, y, _, _) = red(&mut m.app).expect("at the end of the line");
    assert!(y.abs_diff(top) <= 1, "{y} {top}");
    m.app.key("Down");
    let (_, y, _, _) = red(&mut m.app).expect("on the second line");
    assert!(y.abs_diff(top + 20) <= 1, "{y} {top}");
}
