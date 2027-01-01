//! Trimmed text, columns and text around elements. `TestApp` also checks after every frame
//! that repainting only the damage gives the same pixels as a full repaint.

use mara_scene::host::WindowContent;
use mara_testing::{TestApp, test_id};
use mara_types::{
    Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::{Point, Rect};
use std::cell::Cell;
use std::rc::Rc;

const PROSE: &str = "he harbor lies quiet at dawn. Boats come in with the tide, one after the \
    other, and the gulls follow them to the pier. Later the market opens, and everybody who \
    lives near the water walks down to see what the night has brought.";

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app.find(test_id(id)).expect(id);
    app.ui().bounds(node).expect("placed")
}

fn drag(app: &mut TestApp, from: Point, to: Point) {
    let mut send = |kind, at| {
        let mouse = PointerType::Mouse;
        let event = PointerEvent::new(PointerId::MOUSE, kind, mouse, at, Modifiers::NONE);
        app.ui_mut().handle(WindowEvent::Pointer(event));
        app.advance(0);
    };
    send(PointerEventKind::Move, from);
    send(PointerEventKind::Down(PointerButton::Primary), from);
    send(PointerEventKind::Move, to);
    send(PointerEventKind::Up(PointerButton::Primary), to);
}

fn selected(app: &mut TestApp) -> String {
    app.ui_mut().selected_text().unwrap_or_default()
}

/// The rows between which something dark is drawn in a part of the frame.
fn dark_rows(app: &mut TestApp, area: Rect) -> Option<(u32, u32)> {
    let pixels = app.render();
    let columns = area.x as u32..(area.right() as u32).min(pixels.width);
    let rows = area.y as u32..(area.bottom() as u32).min(pixels.height);
    let mut dark = rows.filter(|&y| columns.clone().any(|x| pixels.rgb_at(x, y)[1] < 100));
    let first = dark.next()?;
    Some((first, dark.next_back().unwrap_or(first) + 1))
}

#[test]
fn capitals_line_up_with_the_box_beside_them() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(300.0, 100.0)
            .scale(scale)
            .build(|_| {
                row().padding(20.0).align(Align::Start).gap(10.0).children([
                    text("HEH")
                        .font_size(40.0)
                        .text_trim(TextTrim::Both)
                        .test_id("t"),
                    column().size(20.0),
                ])
            });
        let b = bounds(&app, "t");
        let area = Rect::new(b.x * scale, 0.0, b.width * scale, 100.0 * scale);
        let (top, bottom) = dark_rows(&mut app, area).expect("letters");
        // At 50 pixels the font asks for 36.4 pixels, and hinting draws 37.
        let hinted = if scale == 1.0 { 0.0 } else { 1.0 };
        assert_eq!(top as f32, (b.y * scale).round() - hinted, "{b:?}");
        assert_eq!(bottom as f32, (b.bottom() * scale).round());
    }
}

#[test]
fn trimming_and_columns_follow_signals() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(440.0, 400.0).build(move |cx| {
        let trim = cx.signal(TextTrim::None);
        let columns = cx.signal(TextColumns::count(1));
        handle.set(Some((trim, columns)));
        column().child(
            text(PROSE)
                .line_height(LineHeight::Px(20.0))
                .text_trim_rx(trim)
                .text_columns_rx(columns)
                .test_id("t"),
        )
    });
    let (trim, columns): (Signal<TextTrim>, Signal<TextColumns>) = out.get().expect("mounted");
    let one = bounds(&app, "t").height;
    let gap = Rect::new(211.0, 0.0, 18.0, 100.0);
    assert!(dark_rows(&mut app, gap).is_some());
    trim.set(TextTrim::Both);
    app.advance(0);
    let trimmed = bounds(&app, "t").height;
    assert!(trimmed < one && trimmed > one - 12.0, "{one} {trimmed}");
    trim.set(TextTrim::None);
    columns.set(TextColumns::count(2).gap(20.0));
    app.advance(0);
    let two = bounds(&app, "t").height;
    assert!((two - one).abs() <= 20.0, "{one} {two}");
    assert_eq!(dark_rows(&mut app, gap), None);
    columns.set(TextColumns::count(1));
    app.advance(0);
    assert_eq!(bounds(&app, "t").height, one);
}

#[test]
fn a_drag_through_columns_copies_in_reading_order() {
    let mut app = TestApp::builder().size(440.0, 200.0).build(|_| {
        column().child(
            text(PROSE)
                .line_height(LineHeight::Px(20.0))
                .text_columns(TextColumns::count(2).gap(20.0))
                .selectable()
                .test_id("t"),
        )
    });
    let b = bounds(&app, "t");
    drag(
        &mut app,
        Point::new(1.0, 5.0),
        Point::new(b.right() - 1.0, b.bottom() - 3.0),
    );
    assert_eq!(selected(&mut app), PROSE);
    // From the first line of the second column back into the last of the first.
    drag(
        &mut app,
        Point::new(231.0, 5.0),
        Point::new(1.0, b.bottom() - 5.0),
    );
    let part = selected(&mut app);
    assert!(
        PROSE.contains(&part) && !part.is_empty() && part.len() < 60,
        "{part:?}"
    );
}

fn story() -> Element {
    let letter = text("T")
        .font_size(75.0)
        .text_trim(TextTrim::Both)
        .margin_right(8.0)
        .test_id("letter");
    rich_text([
        inline(letter).inline_align(InlineAlign::StartSide),
        span(PROSE),
    ])
    .line_height(LineHeight::Px(21.0))
    .text_trim(TextTrim::Top)
    .selectable()
    .test_id("t")
}

#[test]
fn a_big_first_letter_is_read_and_copied_with_its_word() {
    let mut app = TestApp::builder()
        .size(300.0, 300.0)
        .build(|_| column().padding(10.0).child(story()));
    let (letter, all) = (bounds(&app, "letter"), bounds(&app, "t"));
    assert_eq!((letter.x, letter.y), (10.0, 10.0));
    // A screen reader gets the whole word, and the letter not once more.
    let tree = app.ui_mut().access_tree();
    let mut texts = tree
        .iter()
        .filter(|n| !n.name.is_empty() && !n.state.hidden);
    assert!(
        texts
            .next()
            .is_some_and(|n| n.name.starts_with("The harbor"))
    );
    assert!(texts.next().is_none());
    drag(
        &mut app,
        Point::new(letter.x + 1.0, letter.y + 10.0),
        Point::new(all.right() - 1.0, all.bottom() - 2.0),
    );
    let copied = selected(&mut app);
    assert!(copied.starts_with("The harbor lies"), "{copied:?}");
    assert!(copied.ends_with("has brought."));
}

#[test]
fn a_box_beside_the_text_can_change_and_be_clicked() {
    let out = Rc::new(Cell::new(None));
    let clicks = Rc::new(Cell::new(0));
    let (handle, counted) = (out.clone(), clicks.clone());
    let mut app = TestApp::builder().size(300.0, 300.0).build(move |cx| {
        let size = cx.signal(60.0_f32);
        handle.set(Some(size));
        let picture = column()
            .width(80.0)
            .height_rx(size)
            .bg(Color::hex(0x1d4ed8))
            .margin_left(10.0)
            .on_click(move || counted.set(counted.get() + 1))
            .test_id("picture");
        column().child(
            rich_text([
                inline(picture).inline_align(InlineAlign::EndSide),
                span("T"),
                span(PROSE),
            ])
            .line_height(LineHeight::Px(20.0))
            .test_id("t"),
        )
    });
    let size: Signal<f32> = out.get().expect("mounted");
    let before = bounds(&app, "t").height;
    let picture = bounds(&app, "picture");
    assert_eq!(picture, Rect::new(220.0, 0.0, 80.0, 60.0));
    app.click(test_id("picture"));
    assert_eq!(clicks.get(), 1);
    // Nothing is drawn between the text and the picture.
    assert_eq!(dark_rows(&mut app, Rect::new(211.0, 0.0, 8.0, 60.0)), None);
    size.set(400.0);
    app.advance(0);
    assert_eq!(bounds(&app, "t").height, 400.0);
    size.set(60.0);
    app.advance(0);
    assert_eq!(bounds(&app, "t").height, before);
}

#[test]
fn what_stands_in_a_paragraph_has_none_of_its_columns() {
    let app = TestApp::builder().size(400.0, 300.0).build(|_| {
        column().align(Align::Start).children([
            rich_text([span("See "), inline(text("one two").test_id("in"))])
                .text_columns(TextColumns::count(3)),
            text("one two").test_id("out"),
        ])
    });
    assert_eq!(bounds(&app, "in").width, bounds(&app, "out").width);
}

#[test]
fn columns_are_cut_to_the_height_and_fade_in_the_last_one() {
    let mut app = TestApp::builder().size(420.0, 100.0).build(|_| {
        column().align(Align::Start).child(
            text(PROSE)
                .line_height(LineHeight::Px(20.0))
                .width(420.0)
                .height(50.0)
                .text_columns(TextColumns::count(2).gap(20.0))
                .cut_to_height(true)
                .text_ending(fade_out(60.0)),
        )
    });
    let left = dark_rows(&mut app, Rect::new(0.0, 0.0, 200.0, 100.0)).expect("text");
    let right = dark_rows(&mut app, Rect::new(220.0, 0.0, 200.0, 100.0)).expect("text");
    assert!(
        left.1 <= 40 && left.1 > 30 && right.1 <= 40,
        "{left:?} {right:?}"
    );
    // The first column stays dark to its end, the last line does not.
    let end = |x: f32| Rect::new(x, 22.0, 14.0, 18.0);
    assert_eq!(dark_rows(&mut app, end(406.0)), None);
    assert!(dark_rows(&mut app, Rect::new(150.0, 22.0, 50.0, 18.0)).is_some());
}

#[test]
fn ruby_is_read_once_and_selection_copies_the_base() {
    let tint = Rc::new(Cell::new(None));
    let out = tint.clone();
    let mut app = TestApp::builder()
        .size(260.0, 100.0)
        .scale(1.25)
        .build(move |cx| {
            let color = cx.signal(Color::hex(0x18243a));
            out.set(Some(color));
            column().padding(10.0).child(
                rich_text([
                    span("A "),
                    span("word").ruby("reading").color_rx(move || color.get()),
                    span(" follows"),
                ])
                .selectable()
                .test_id("t"),
            )
        });
    let tree = app.ui_mut().access_tree();
    let names: Vec<_> = tree
        .iter()
        .filter(|n| !n.name.is_empty())
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(names, ["A word (reading) follows"]);
    let b = bounds(&app, "t");
    drag(
        &mut app,
        Point::new(b.x + 0.1, b.bottom() - 2.0),
        Point::new(b.right() - 0.1, b.bottom() - 2.0),
    );
    assert_eq!(selected(&mut app), "A word follows");

    // TestApp checks that painting just the damage agrees with a full scene.
    tint.get().expect("mounted").set(Color::hex(0x8a2030));
    app.advance(0);
    app.render();
}
