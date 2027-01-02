//! Selecting text across elements: what a drag picks up, what Ctrl+C copies and
//! what is highlighted.

mod common;

use mara_scene::host::{HostRequest, WindowContent};
use mara_testing::{TestApp, test_id, text_contains};
use mara_types::{
    CursorIcon, Modifiers, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType,
    WindowEvent,
};
use mara_ui::prelude::*;
use mara_ui::{Point, Rect};
use std::cell::Cell;
use std::rc::Rc;

fn pointer(app: &mut TestApp, kind: PointerEventKind, at: Point, modifiers: Modifiers) {
    let event = PointerEvent::new(PointerId::MOUSE, kind, PointerType::Mouse, at, modifiers);
    app.ui_mut().handle(WindowEvent::Pointer(event));
    app.advance(0);
}

fn press(app: &mut TestApp, at: Point) {
    let button = PointerEventKind::Down(PointerButton::Primary);
    pointer(app, PointerEventKind::Move, at, Modifiers::NONE);
    pointer(app, button, at, Modifiers::NONE);
}

fn move_to(app: &mut TestApp, at: Point) {
    pointer(app, PointerEventKind::Move, at, Modifiers::NONE);
}

fn release(app: &mut TestApp, at: Point) {
    let button = PointerEventKind::Up(PointerButton::Primary);
    pointer(app, button, at, Modifiers::NONE);
}

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app
        .find(test_id(id))
        .unwrap_or_else(|| panic!("no {id}\n{}", app.tree()));
    app.ui().bounds(node).expect("placed")
}

/// Just inside the left or right end of the first line of an element.
fn left(app: &TestApp, id: &str) -> Point {
    let b = bounds(app, id);
    Point::new(b.x + 0.5, b.y + 8.0)
}

fn right(app: &TestApp, id: &str) -> Point {
    let b = bounds(app, id);
    Point::new(b.x + b.width - 0.5, b.y + 8.0)
}

fn selected(app: &mut TestApp) -> String {
    app.ui_mut().selected_text().unwrap_or_default()
}

/// Pixels inside `area` that show the highlight alone on the white window.
fn tinted(app: &mut TestApp, area: Rect) -> usize {
    let pixels = app.render();
    let (x0, x1) = (area.x.max(0.0) as u32, (area.x + area.width) as u32);
    let (y0, y1) = (area.y.max(0.0) as u32, (area.y + area.height) as u32);
    (y0..y1.min(pixels.height))
        .flat_map(|y| (x0..x1.min(pixels.width)).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, b] = pixels.rgb_at(x, y);
            r.abs_diff(190) <= 2 && g.abs_diff(209) <= 2 && b.abs_diff(249) <= 2
        })
        .count()
}

fn chat() -> TestApp {
    TestApp::builder().size(300.0, 200.0).build(|_| {
        column()
            .selectable()
            .align(Align::Start)
            .child(text("Ada Lovelace").test_id("name"))
            .child(
                row()
                    .gap(8.0)
                    .child(text("hello wide world").test_id("body"))
                    .child(text("12:30").test_id("time")),
            )
            .child(text("Reply").unselectable().test_id("reply"))
            .child(text("the end").test_id("last"))
    })
}

#[test]
fn a_drag_selects_across_elements_in_reading_order() {
    let mut app = chat();
    let (from, to) = (left(&app, "name"), right(&app, "last"));
    let name = bounds(&app, "name");
    assert_eq!(tinted(&mut app, name), 0);
    app.drag(from, to);
    // Lines break between stacked elements and not between side by side ones.
    assert_eq!(
        selected(&mut app),
        "Ada Lovelace\nhello wide world 12:30\nthe end"
    );
    app.key("Ctrl+C");
    assert_eq!(
        app.clipboard(),
        Some("Ada Lovelace\nhello wide world 12:30\nthe end")
    );
    for id in ["name", "body", "time", "last"] {
        let area = bounds(&app, id);
        assert!(tinted(&mut app, area) > 100, "{id} is not highlighted");
    }
    let reply = bounds(&app, "reply");
    assert_eq!(tinted(&mut app, reply), 0);

    // A press elsewhere drops it.
    app.click_at(290.0, 190.0);
    assert_eq!(selected(&mut app), "");
    assert_eq!(tinted(&mut app, name), 0);
}

#[test]
fn a_drag_backwards_and_partial_elements() {
    let mut app = chat();
    let body = bounds(&app, "body");
    let name = bounds(&app, "name");
    // From the middle of the body back to the middle of the name.
    app.drag(
        Point::new(body.x + body.width * 0.5, body.y + 8.0),
        Point::new(name.x + name.width * 0.4, name.y + 8.0),
    );
    let got = selected(&mut app);
    assert!(got.contains('\n') && !got.starts_with("Ada"), "{got:?}");
    let (first, second) = got.split_once('\n').expect("two lines");
    assert!("Ada Lovelace".ends_with(first), "{got:?}");
    assert!(
        "hello wide world".starts_with(second) && !second.is_empty(),
        "{got:?}"
    );
}

#[test]
fn double_and_triple_clicks_select_words_and_lines() {
    let mut app = chat();
    let body = bounds(&app, "body");
    let in_hello = Point::new(body.x + 12.0, body.y + 8.0);
    app.ui_mut().reset_click_count();
    for _ in 0..2 {
        press(&mut app, in_hello);
        release(&mut app, in_hello);
    }
    assert_eq!(selected(&mut app), "hello");
    press(&mut app, in_hello);
    release(&mut app, in_hello);
    assert_eq!(selected(&mut app), "hello wide world");

    // A drag after a double click goes by whole words.
    app.ui_mut().reset_click_count();
    press(&mut app, in_hello);
    release(&mut app, in_hello);
    press(&mut app, in_hello);
    move_to(
        &mut app,
        Point::new(body.x + body.width - 12.0, body.y + 8.0),
    );
    assert_eq!(selected(&mut app), "hello wide world");
    move_to(
        &mut app,
        Point::new(body.x + body.width * 0.5, body.y + 8.0),
    );
    assert_eq!(selected(&mut app), "hello wide");
}

#[test]
fn shift_click_extends_and_ctrl_a_selects_the_region() {
    let mut app = chat();
    let from = left(&app, "name");
    app.click_at(from.x, from.y);
    assert_eq!(selected(&mut app), "");
    let to = right(&app, "body");
    let down = PointerEventKind::Down(PointerButton::Primary);
    let up = PointerEventKind::Up(PointerButton::Primary);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    app.ui_mut().reset_click_count();
    pointer(&mut app, down, to, shift);
    pointer(&mut app, up, to, shift);
    assert_eq!(selected(&mut app), "Ada Lovelace\nhello wide world");

    app.key("Ctrl+A");
    assert_eq!(
        selected(&mut app),
        "Ada Lovelace\nhello wide world 12:30\nthe end"
    );
}

#[test]
fn text_that_is_not_selectable_costs_nothing_and_selects_nothing() {
    let mut app = TestApp::builder().size(300.0, 100.0).build(|_| {
        column()
            .align(Align::Start)
            .child(text("plain words").test_id("name"))
    });
    let (from, to) = (left(&app, "name"), right(&app, "name"));
    let before = app.stats();
    app.drag(from, to);
    assert_eq!(selected(&mut app), "");
    assert_eq!(app.stats(), before);
    app.key("Ctrl+C");
    assert_eq!(app.clipboard(), None);
}

#[test]
fn copy_text_and_inline_elements() {
    let mut app = TestApp::builder().size(400.0, 100.0).build(|_| {
        column().selectable().align(Align::Start).child(
            rich_text([
                span("Ship it "),
                inline(
                    row()
                        .size(14.0)
                        .bg(Color::hex(0x22c55e))
                        .copy_text(":tada:"),
                ),
                span(" with "),
                inline(row().child(text("@ada"))),
                span(" today"),
            ])
            .test_id("line"),
        )
    });
    let (from, to) = (left(&app, "line"), right(&app, "line"));
    let line = bounds(&app, "line");
    app.drag(from, to);
    assert_eq!(selected(&mut app), "Ship it :tada: with @ada today");
    // The drawn emoji is tinted as a whole.
    let pixels = app.render();
    let y = (line.y + line.height * 0.5) as u32;
    let tinted_green = (0..pixels.width).any(|x| {
        let [r, g, b] = pixels.rgb_at(x, y);
        g > 150 && b > 120 && r < 90
    });
    assert!(tinted_green);
}

#[test]
fn soft_hyphens_are_neither_copied_nor_in_the_way_of_a_search() {
    let mut app = TestApp::builder().size(300.0, 200.0).build(|_| {
        column().align(Align::Start).selectable().child(
            text("An un\u{AD}for\u{AD}get\u{AD}ta\u{AD}ble har\u{AD}bor")
                .width(90.0)
                .test_id("a"),
        )
    });
    let area = bounds(&app, "a");
    let end = Point::new(area.right() + 20.0, area.bottom() - 2.0);
    press(&mut app, Point::new(area.x, area.y + 2.0));
    move_to(&mut app, end);
    release(&mut app, end);
    assert_eq!(selected(&mut app), "An unforgettable harbor");
    let node = app.find(test_id("a"));
    assert!(node.is_some());
    assert_eq!(app.find("An unforgettable harbor"), node);
    assert_eq!(app.find(text_contains("table har")), node);
}

#[test]
fn a_drag_does_not_click_and_a_click_keeps_working() {
    let clicks = Rc::new(Cell::new(0));
    let counted = clicks.clone();
    let mut app = TestApp::builder().size(300.0, 100.0).build(move |_| {
        column()
            .selectable()
            .align(Align::Start)
            .child(
                row()
                    .on_click(move || counted.set(counted.get() + 1))
                    .child("open this thread")
                    .test_id("row"),
            )
            .child(
                row()
                    .on_click_event(|e| e.copy_selection())
                    .unselectable()
                    .child("Copy")
                    .test_id("copy"),
            )
    });
    let (from, to) = (left(&app, "row"), right(&app, "row"));
    app.drag(from, to);
    assert_eq!(clicks.get(), 0);
    assert_eq!(selected(&mut app), "open this thread");
    // A button that copies keeps the selection it acts on.
    app.click(test_id("copy"));
    assert_eq!(app.clipboard(), Some("open this thread"));
    app.click(test_id("row"));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn the_cursor_is_a_text_cursor_over_selectable_text() {
    let mut app = chat();
    let at = left(&app, "body");
    app.move_to(at.x + 5.0, at.y);
    let cursor = |app: &TestApp| {
        app.requests().iter().rev().find_map(|r| match r {
            HostRequest::SetCursor(c) => Some(*c),
            _ => None,
        })
    };
    assert_eq!(cursor(&app), Some(CursorIcon::Text));
    let at = left(&app, "reply");
    app.move_to(at.x + 5.0, at.y);
    assert_eq!(cursor(&app), Some(CursorIcon::Default));
}

#[test]
fn a_selection_survives_a_theme_switch_and_follows_changed_text() {
    let out = Rc::new(Cell::new(None));
    let handle = out.clone();
    let mut app = TestApp::builder().size(300.0, 100.0).build(move |cx| {
        let color = cx.signal(Color::BLACK);
        let body = cx.signal(String::from("a long sentence"));
        handle.set(Some((color, body)));
        column()
            .selectable()
            .align(Align::Start)
            .child(
                rich_text([span("Name: ").color_rx(color)])
                    .test_id("name")
                    .color_rx(color),
            )
            .child(text_rx(body).test_id("body").color_rx(color))
    });
    let (color, body): (Signal<Color>, Signal<String>) = out.get().expect("mounted");
    let (from, to) = (left(&app, "name"), right(&app, "body"));
    app.drag(from, to);
    let all = "Name: \na long sentence";
    assert_eq!(selected(&mut app), all);
    color.set(Color::hex(0x333333));
    app.advance(0);
    assert_eq!(selected(&mut app), all);
    let area = bounds(&app, "body");
    assert!(tinted(&mut app, area) > 100);
    // The selection stays within what is left.
    body.set("short".into());
    app.advance(0);
    assert_eq!(selected(&mut app), "Name: \nshort");
}

fn messages(count: u32) -> TestApp {
    TestApp::builder().size(200.0, 200.0).build(move |cx| {
        let items = cx.signal((0..count).collect::<Vec<_>>());
        virtual_list(
            items,
            20.0,
            |&i| i,
            |_, i: Signal<u32>| {
                let id = i.get_untracked();
                row()
                    .gap(4.0)
                    .height(20.0)
                    .test_id(format!("row-{id}"))
                    .child(text("Msg").test_id(format!("from-{id}")))
                    .child(text_rx(move || format!("{id}.")).test_id(format!("body-{id}")))
            },
        )
        .selectable()
        .test_id("list")
    })
}

fn lines(range: std::ops::Range<u32>) -> String {
    range
        .map(|i| format!("Msg {i}."))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_selection_reaches_over_rows_that_scrolled_away() {
    let mut app = messages(200);
    let from = left(&app, "from-1");
    press(&mut app, from);
    let end = right(&app, "body-3");
    move_to(&mut app, end);
    // Scrolled far with the wheel while the button is down.
    let wheel = PointerEventKind::Wheel(mara_types::WheelDelta::Pixels(0.0, -2000.0));
    pointer(&mut app, wheel, end, Modifiers::NONE);
    app.advance(1000);
    assert!(
        app.find(test_id("row-1")).is_none(),
        "row 1 is still mounted"
    );
    release(&mut app, end);
    let got = selected(&mut app);
    assert!(got.starts_with("Msg 1.\nMsg 2.\n"), "{got}");
    assert!(got.lines().count() > 90, "{got}");
    // Every row in between, whole; the last one up to the pointer.
    let all = lines(1..1 + got.lines().count() as u32);
    assert!(all.starts_with(&got), "{got}");
    let nodes = app.stats().nodes;
    assert_eq!(selected(&mut app), got);
    assert_eq!(
        app.stats().nodes,
        nodes,
        "reading rows must not leave them behind"
    );

    // Back at the start, the rows are highlighted again.
    app.scroll(test_id("list"), (0.0, 5000.0));
    app.advance(1000);
    let area = bounds(&app, "body-2");
    assert!(tinted(&mut app, area) > 20);
    let area = bounds(&app, "from-0");
    assert_eq!(tinted(&mut app, area), 0);
}

#[test]
fn ctrl_a_copies_every_row_of_a_list() {
    let mut app = messages(500);
    let at = left(&app, "from-0");
    app.click_at(at.x, at.y);
    app.key("Ctrl+A");
    app.key("Ctrl+C");
    assert_eq!(app.clipboard(), Some(lines(0..500).as_str()));
}

#[test]
fn dragging_past_the_edge_scrolls_and_selects_on() {
    let mut app = messages(200);
    let from = left(&app, "from-0");
    press(&mut app, from);
    // Below the window, and held there.
    move_to(&mut app, Point::new(150.0, 230.0));
    let first = selected(&mut app).lines().count();
    app.advance(1000);
    assert!(app.find(test_id("row-0")).is_none(), "did not scroll");
    let later = selected(&mut app).lines().count();
    assert!(later > first + 20, "{first} then {later}");
    release(&mut app, Point::new(150.0, 230.0));
    let after = selected(&mut app);
    app.advance(5000);
    assert_eq!(selected(&mut app), after, "scrolling stops with the button");
    // Reading rows that are away costs one frame at most.
    app.advance(100);
    app.assert_idle();
}

#[test]
fn multiline_selection_has_no_seam_at_fractional_scale() {
    let mut app = TestApp::builder()
        .size(240.0, 120.0)
        .scale(1.25)
        .build(|_| {
            column().bg(Color::WHITE).padding(10.0).selectable().child(
                text("station  = \"north\"\ninterval = \"15 min\"\nstations = 3")
                    .test_id("code")
                    .font_size(11.0)
                    .line_height(LineHeight::Px(17.0))
                    .selection_color(Color::hex(0x3b82f6))
                    .color(Color::hex(0x3b82f6)),
            )
        });
    let area = bounds(&app, "code");
    app.click_at(area.x + 2.0, area.y + 2.0);
    app.key("Ctrl+A");
    // Using the same color for text and selection means every pixel inside the selection
    // block must be selection blue (zero white 1 px seam between lines).
    let pixels = app.pixels();
    let x = ((area.x + 8.0) * 1.25).round() as u32;
    let y0 = ((area.y + 4.0) * 1.25).round() as u32;
    let y1 = ((area.y + 44.0) * 1.25).round() as u32;
    let mut white_rows = Vec::new();
    for y in y0..=y1 {
        let p = pixels.rgb_at(x, y);
        if p[0] > 240 && p[1] > 240 && p[2] > 240 {
            white_rows.push(y);
        }
    }
    assert!(
        white_rows.is_empty(),
        "found background seam rows inside multiline selection at 1.25x: {white_rows:?}"
    );
}

#[test]
fn selected_inline_pill_shares_continuous_band_without_seam() {
    for (bg, fg, pill_bg, border, sel, name) in [
        (
            Color::hex(0xfcfbf7),
            Color::hex(0x203330),
            Color::hex(0xdcece0),
            Color::hex(0xdde3da),
            Color::rgba8(0x25, 0x63, 0xeb, 76),
            "light",
        ),
        (
            Color::hex(0x182221),
            Color::hex(0xe9f0e9),
            Color::hex(0x2b4940),
            Color::hex(0x364642),
            Color::rgba8(0x2f, 0x6f, 0xd6, 128),
            "dark",
        ),
    ] {
        for scale in [1.0_f32, 1.25_f32, 1.5_f32, 2.0_f32] {
            let mut app = TestApp::builder()
                .size(480.0, 120.0)
                .scale(scale)
                .build(move |_| {
                    column()
                        .bg(bg)
                        .padding(20.0)
                        .selectable()
                        .selection_color(sel)
                        .color(fg)
                        .child(
                            rich_text([
                                span("morning. "),
                                inline(
                                    row()
                                        .test_id("mention")
                                        .height(18.0)
                                        .padding((0.0, 5.0))
                                        .radius(4.0)
                                        .bg(pill_bg)
                                        .align(Align::Center)
                                        .child(
                                            text("@Sam").font_size(11.0).font_weight(620).color(fg),
                                        ),
                                ),
                                span(" check "),
                                inline(
                                    row()
                                        .test_id("code")
                                        .height(18.0)
                                        .padding((0.0, 4.0))
                                        .radius(4.0)
                                        .bg(pill_bg)
                                        .border_width(1.0)
                                        .border_color(border)
                                        .align(Align::Center)
                                        .child(text("low").font_size(11.5).color(fg)),
                                ),
                                span(" "),
                                inline(row().test_id("swatch").size(10.0).bg(Color::hex(0x22c55e))),
                                span("."),
                            ])
                            .test_id("line")
                            .line_height(LineHeight::Px(20.0)),
                        )
                });
            let line = bounds(&app, "line");
            app.drag(
                Point::new(line.x + 1.0, line.y + 8.0),
                Point::new(line.right() - 1.0, line.y + 8.0),
            );
            let copied = selected(&mut app);
            assert!(
                copied.contains("@Sam") && copied.contains("low"),
                "{name} {scale}x: copied text dropped inline pill: {copied:?}"
            );

            let mention = bounds(&app, "mention");
            let pills = [("mention", mention), ("code", bounds(&app, "code"))];
            let swatch = bounds(&app, "swatch");
            let pixels = app.render();
            let px = |x: u32, y: u32| pixels.rgb_at(x, y);
            let bg_px = px(2, 2);
            // Sample the clean selection band inside the space right before the first pill.
            let sx = ((mention.x - 1.5) * scale).round() as u32;
            let py_start = ((line.y - 3.0) * scale).max(0.0).floor() as u32;
            let py_end = ((line.bottom() + 3.0) * scale).ceil() as u32;
            let band_ys: Vec<u32> = (py_start..py_end.min(pixels.height))
                .filter(|&y| px(sx, y) != bg_px)
                .collect();
            assert!(
                !band_ys.is_empty(),
                "{name} {scale}x: missing selection band before pill"
            );
            let (band_top, band_bot) = (band_ys[0], *band_ys.last().unwrap());
            let band_col = px(sx, band_ys[band_ys.len() / 2]);

            // Every pixel along the pill's left/right padding and along the top/bottom
            // edges of the band spanning each pill must match the outer band exactly:
            // no rounded pill corners, no double-blend tint, no vertical overhang.
            for (pill_id, pill) in pills {
                let x0 = (pill.x * scale).ceil() as u32;
                let x1 = (pill.right() * scale).floor() as u32;
                let pad_left_end = ((pill.x + 3.0) * scale).floor() as u32;
                let pad_right_start = ((pill.right() - 3.0) * scale).ceil() as u32;
                for x in x0..x1 {
                    for y in [band_top, band_bot] {
                        assert_eq!(
                            px(x, y),
                            band_col,
                            "{name} {scale}x {pill_id}: edge seam/corner at ({x},{y})"
                        );
                    }
                    for y in [band_top.saturating_sub(1), band_bot + 1] {
                        assert_eq!(
                            px(x, y),
                            bg_px,
                            "{name} {scale}x {pill_id}: vertical overhang at ({x},{y})"
                        );
                    }
                    if x < pad_left_end || x >= pad_right_start {
                        for y in band_top..=band_bot {
                            assert_eq!(
                                px(x, y),
                                band_col,
                                "{name} {scale}x {pill_id}: pill chrome leaked at ({x},{y})"
                            );
                        }
                    }
                }
            }

            // A non-text inline swatch keeps its own fill color.
            let sc = swatch.center();
            assert_eq!(
                px((sc.x * scale).round() as u32, (sc.y * scale).round() as u32),
                [0x22, 0xc5, 0x5e],
                "{name} {scale}x: inline swatch color was erased"
            );
        }
    }
}

#[test]
fn skewed_text_uses_the_same_positions_for_selection_and_paint() {
    for scale in [1.0, 1.25] {
        let mut app = TestApp::builder()
            .size(200.0, 80.0)
            .scale(scale)
            .verify_damage(true)
            .build(|_| {
                column().padding(20.0).align(Align::Start).child(
                    text("wide world")
                        .selectable()
                        .width(100.0)
                        .selection_color(Color::hex(0xbed1f9))
                        .transform_origin(0.0, 0.0)
                        .skew(32.0, -14.0)
                        .affine(Affine::translate(20.0, 10.0)),
                )
            });
        let origin = Point::new(20.0, 20.0);
        let delta =
            Affine::skew(32_f32.to_radians(), -14_f32.to_radians()) * Affine::translate(20.0, 10.0);
        let point = |x, y| {
            let at = delta.transform_point(Point::new(x, y));
            Point::new(origin.x + at.x, origin.y + at.y)
        };
        let start = point(0.5, 8.0);
        let end = point(96.0, 8.0);
        press(&mut app, start);
        move_to(&mut app, end);
        release(&mut app, end);
        assert_eq!(selected(&mut app), "wide world");
        assert!(
            tinted(
                &mut app,
                Rect::new(40.0 * scale, 0.0, 100.0 * scale, 50.0 * scale)
            ) > 30
        );
    }
}

/// The highlights of everything selected, from top to bottom.
fn bands(app: &TestApp, color: Color) -> Vec<Rect> {
    let fill = mara_scene::Brush::Solid(color);
    let mut bands: Vec<Rect> = (app.ui().scene().ops().iter())
        .filter_map(|op| match op {
            mara_scene::Op::Rect(r) if r.brush == fill => Some(r.shape.rect),
            _ => None,
        })
        .collect();
    bands.sort_by(|a, b| a.y.total_cmp(&b.y));
    bands
}

#[test]
fn highlights_of_lines_meet_without_gap_or_overlap() {
    let blue = Color::rgba8(0x25, 0x63, 0xeb, 76);
    let words = "the quick brown fox jumps over the lazy dog and runs over the hills";
    for scale in [1.0, 1.1, 1.25, 1.5, 1.75, 2.0] {
        for height in [1.0, 1.2, 1.3, 1.5] {
            for (size, step) in [(11.0, 0.0), (13.0, 0.25), (14.0, 0.5), (15.5, 0.75)] {
                let mut app = TestApp::builder()
                    .size(140.0, 320.0)
                    .scale(scale)
                    .build(move |_| {
                        let part = || {
                            text(words)
                                .font_size(size)
                                .line_height(height)
                                .selection_color(blue)
                        };
                        column()
                            .padding(6.0 + step / scale)
                            .selectable()
                            .child(part().test_id("first"))
                            .child(part())
                    });
                app.click(test_id("first"));
                app.key("Ctrl+A");
                let bands = bands(&app, blue);
                assert!(bands.len() >= 6, "{bands:?}");
                for pair in bands.windows(2) {
                    let what = format!("scale {scale}, line height {height}, size {size}");
                    assert_eq!(pair[0].bottom(), pair[1].y, "{what}: {pair:?}");
                }
            }
        }
    }
}

#[test]
fn a_line_that_runs_both_ways_is_highlighted_in_one_height() {
    let blue = Color::rgba8(0x25, 0x63, 0xeb, 76);
    for trim in [false, true] {
        let mut app = TestApp::builder()
            .size(300.0, 200.0)
            .scale(1.25)
            .build(move |_| {
                let mut words =
                    text("abc \u{5d0}\u{5d1}\u{5d2} def\nabc \u{5d0}\u{5d1}\u{5d2} def")
                        .font_size(14.0)
                        .line_height(1.1)
                        .selection_color(blue);
                if trim {
                    words = words.text_trim(TextTrim::Both);
                }
                column()
                    .padding(6.0)
                    .selectable()
                    .child(words.test_id("words"))
            });
        app.click(test_id("words"));
        app.key("Ctrl+A");
        let bands = bands(&app, blue);
        let (top, bottom) = (bands[0].y, bands[bands.len() - 1].bottom());
        let first: Vec<_> = bands.iter().filter(|b| b.y == top).collect();
        assert!(first.iter().all(|b| b.bottom() == first[0].bottom()));
        let second = bands.iter().filter(|b| b.y == first[0].bottom());
        assert_eq!(first.len() + second.count(), bands.len(), "{bands:?}");
        // Two lines of 15.4, trimmed or not.
        assert!((36.0..=40.0).contains(&(bottom - top)), "{trim}: {bands:?}");
    }
}
