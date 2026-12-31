//! Rich text whose content and colors follow signals.

mod common;

use mara_reactive::Runtime;
use mara_testing::{TestApp, test_id};
use mara_ui::Point;
use mara_ui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const RED: Color = Color::hex(0xff0000);
const BLUE: Color = Color::hex(0x0000ff);

fn reddish([r, g, b]: [u8; 3]) -> bool {
    r > 180 && g < 90 && b < 90
}

fn bluish([r, g, b]: [u8; 3]) -> bool {
    b > 180 && r < 90 && g < 90
}

/// Whether any pixel of the frame satisfies `test`.
fn has(app: &mut TestApp, test: impl Fn([u8; 3]) -> bool) -> bool {
    let pixels = app.render();
    (0..pixels.height).any(|y| (0..pixels.width).any(|x| test(pixels.rgb_at(x, y))))
}

#[test]
fn a_span_color_follows_its_source_without_layout() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let color = cx.signal(RED);
        handle.set(Some(color));
        column().child(rich_text([span("MMMM").size(32.0).color_rx(color)]).test_id("line"))
    });
    let color: Signal<Color> = out.get().expect("mounted");
    assert!(has(&mut app, reddish) && !has(&mut app, bluish));
    let before = app.stats();
    let line = app.find(test_id("line"));

    color.set(BLUE);
    app.advance(0);

    assert!(has(&mut app, bluish) && !has(&mut app, reddish));
    assert_eq!(app.stats().layout_passes, before.layout_passes);
    assert_eq!(app.find(test_id("line")), line);
}

#[test]
fn a_theme_switch_keeps_nodes_and_scroll() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let color = cx.signal(RED);
        let scroll = cx.scroll_handle();
        handle.set(Some((color, scroll)));
        let lines: Vec<Element> = (0..30)
            .map(|i| {
                rich_text([span(format!("Line {i}")).color_rx(color)])
                    .test_id(format!("line-{i}"))
                    .shrink(0.0)
            })
            .collect();
        column()
            .height(100.0)
            .overflow(Overflow::Scroll)
            .scroll_handle(scroll)
            .children(lines)
    });
    let (color, scroll): (Signal<Color>, ScrollHandle) = out.get().expect("mounted");
    scroll.jump_to(Point::new(0.0, 200.0));
    app.advance(0);
    let offset = scroll.offset();
    let line = app.find(test_id("line-12"));
    let nodes = app.stats().nodes;
    assert!(offset.y > 0.0 && line.is_some());

    color.set(BLUE);
    app.advance(0);

    assert!(has(&mut app, bluish) && !has(&mut app, reddish));
    assert_eq!(scroll.offset(), offset);
    assert_eq!(app.find(test_id("line-12")), line);
    assert_eq!(app.stats().nodes, nodes);
}

#[test]
fn reactive_content_changes_in_place_and_frees_what_it_replaces() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(200.0, 100.0).build(move |cx| {
        let word = cx.signal(String::from("one"));
        let color = cx.signal(RED);
        handle.set(Some((word, color)));
        column().child(
            rich_text_rx(move || {
                let word = word.get();
                [
                    span(word).color_rx(color),
                    inline(row().size(10.0).bg(BLUE).test_id("dot")),
                ]
            })
            .test_id("line"),
        )
    });
    let (word, color): (Signal<String>, Signal<Color>) = out.get().expect("mounted");
    let line = app.find(test_id("line")).expect("line");
    let text = |app: &TestApp| app.tree();
    assert!(text(&app).contains("one"), "{}", text(&app));
    let dot = app.find(test_id("dot")).expect("inline element");
    let dot_x = app.ui().bounds(dot).expect("placed").x;
    assert!(dot_x > 0.0, "the element follows the text");
    assert!(has(&mut app, bluish) && has(&mut app, reddish));

    word.set("a longer word".into());
    app.advance(0);
    assert!(text(&app).contains("a longer word"), "{}", text(&app));
    assert_eq!(app.find(test_id("line")), Some(line));
    let dot = app.find(test_id("dot")).expect("inline element");
    assert!(app.ui().bounds(dot).expect("placed").x > dot_x);

    let settled = (Runtime::stats(), app.stats().nodes);
    for i in 0..20 {
        word.set(format!("word {i}"));
        app.advance(0);
    }
    assert_eq!((Runtime::stats(), app.stats().nodes), settled);

    // The new spans still follow their color.
    color.set(Color::hex(0x00ff00));
    app.advance(0);
    assert!(!has(&mut app, reddish));
}

#[test]
fn an_inline_element_keeps_its_place_when_its_size_changes() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(300.0, 200.0).build(move |cx| {
        let height = cx.signal(10.0_f32);
        handle.set(Some(height));
        let boxed = |id: &'static str, align| {
            inline(column().width(10.0).height_rx(height).test_id(id)).inline_align(align)
        };
        column().child(
            rich_text([
                span("Ag "),
                boxed("base", InlineAlign::Baseline),
                boxed("up", InlineAlign::Shift(4.0)),
                boxed("top", InlineAlign::Top),
                boxed("bottom", InlineAlign::Bottom),
            ])
            .line_height(LineHeight::Px(30.0))
            .test_id("line"),
        )
    });
    let height: Signal<f32> = out.get().expect("mounted");
    for size in [10.0, 40.0, 6.0] {
        height.set(size);
        app.advance(0);
        let line = rect(&app, "line");
        let [base, up, top, bottom] = ["base", "up", "top", "bottom"].map(|id| rect(&app, id));
        assert!(
            (base.bottom() - up.bottom() - 4.0).abs() <= 1.0,
            "{base:?} {up:?}"
        );
        assert!((top.y - line.y).abs() <= 0.5, "{top:?} {line:?}");
        assert!(
            (bottom.bottom() - line.bottom()).abs() <= 0.5,
            "{bottom:?} {line:?}"
        );
        assert!(up.y >= line.y - 0.5);
    }
}

fn rect(app: &TestApp, id: &str) -> Rect {
    let node = app.find(test_id(id)).expect("mounted");
    app.ui().bounds(node).expect("laid out")
}
