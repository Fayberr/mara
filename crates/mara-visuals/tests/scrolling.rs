use mara_testing::{TestApp, test_id};
use mara_ui::prelude::*;
use mara_visuals::cases;

fn start(id: &str) -> TestApp {
    let mut case = *cases::all()
        .expect("cases")
        .into_iter()
        .find(|c| c.id == id)
        .expect("case");
    case.prepare = None;
    case.mount()
}

fn offset(app: &TestApp, id: &str) -> Point {
    let node = app.find(test_id(id)).expect("scroll node");
    app.ui().scroll_offset(node).expect("scroll offset")
}

fn bounds(app: &TestApp, id: &str) -> Rect {
    let node = app.find(test_id(id)).expect("node");
    app.ui().bounds(node).expect("bounds")
}

#[test]
fn diagonal_input_moves_both_axes_and_nested_input_hands_over_at_the_end() {
    let mut map = start("scroll-both-axes");
    map.scroll(test_id("map"), Point::new(-48.0, -32.0));
    assert_eq!(offset(&map, "map"), Point::new(48.0, 32.0));

    let mut nested = start("scroll-nested-handoff");
    nested.scroll(test_id("inner"), -32.0);
    assert_eq!(offset(&nested, "outer").y, 0.0);
    assert_eq!(offset(&nested, "inner").y, 32.0);
    nested.scroll(test_id("inner"), -16.0);
    assert_eq!(offset(&nested, "outer").y, 16.0);
    assert_eq!(offset(&nested, "inner").y, 32.0);
}

#[test]
fn progress_fade_parallax_and_reveal_follow_input() {
    let mut app = start("scroll-linked-effects");
    let start = bounds(&app, "slow-layer").y;
    let unfaded = app.pixels().rgb_at(20, 14);
    assert!(app.find(test_id("revealed")).is_none());
    app.scroll(test_id("front"), -48.0);
    assert_eq!(bounds(&app, "progress").width, 36.0);
    assert_eq!(bounds(&app, "slow-layer").y, start - 12.0);
    assert_ne!(app.pixels().rgb_at(20, 14), unfaded);
    assert_ne!(app.pixels().rgb_at(20, 14), app.pixels().rgb_at(20, 28));
    assert!(app.find(test_id("revealed")).is_some());
    app.scroll(test_id("front"), 48.0);
    assert_eq!(app.pixels().rgb_at(20, 14), unfaded);
    assert!(app.find(test_id("revealed")).is_none());
}

#[test]
fn the_arrow_glides_and_the_dots_select_pages() {
    let mut app = start("scroll-pager-in-flight");
    app.click(test_id("next"));
    app.advance(64);
    assert!((0.0..144.0).contains(&offset(&app, "pager").x));
    assert!(offset(&app, "pager").x > 0.0);
    app.advance(800);
    assert_eq!(offset(&app, "pager").x, 144.0);
    let dot = bounds(&app, "dot-1").center();
    assert_eq!(
        app.pixels().rgb_at(dot.x as u32, dot.y as u32),
        [32, 38, 50]
    );
    app.click(test_id("dot-2"));
    app.advance(800);
    assert_eq!(offset(&app, "pager").x, 288.0);
    app.click(test_id("previous"));
    app.advance(800);
    assert_eq!(offset(&app, "pager").x, 144.0);
    app.settle();
    app.assert_idle();
}

#[test]
fn a_large_list_retains_its_row_anchor_through_growth_and_loading() {
    let mut app = start("scroll-virtual-append");
    assert!(app.find(test_id("entry-9900")).is_none());
    app.click(test_id("jump"));
    app.advance(100);
    app.scroll(test_id("virtual-entries"), -8.0);
    let anchored = bounds(&app, "entry-9900").y;
    assert!((0.0..80.0).contains(&anchored));
    assert!(app.find(test_id("entry-0")).is_none());
    let before = offset(&app, "virtual-entries").y;
    app.click(test_id("grow-above"));
    app.advance(100);
    assert_eq!(bounds(&app, "entry-9900").y, anchored);
    assert_eq!(offset(&app, "virtual-entries").y, before + 36.0);
    app.click(test_id("append"));
    app.advance(100);
    assert_eq!(bounds(&app, "entry-9900").y, anchored);
    app.scroll(test_id("virtual-entries"), -10_000.0);
    app.advance(100);
    assert!(app.find(test_id("entry-10099")).is_some());
}

#[test]
fn sticky_cases_scroll_both_ways_and_hold_their_edges() {
    let cases = cases::all().expect("cases");
    for (id, name, offset_wanted) in [
        ("scroll-sticky-sections", "sticky", Point::new(40.0, 108.0)),
        ("scroll-sticky-table", "table", Point::new(30.0, 52.0)),
    ] {
        let mut app = cases.iter().find(|c| c.id == id).expect("case").mount();
        app.settle();
        let node = app.find(test_id(name)).expect("area");
        let max = app.ui().scroll_max(node).expect("max");
        assert_eq!(offset(&app, name), offset_wanted, "{id}, range {max:?}");
    }
}
