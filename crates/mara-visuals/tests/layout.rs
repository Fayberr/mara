use mara_testing::test_id;
use mara_visuals::cases;

#[test]
fn grid_changes_tracks_when_the_window_resizes() {
    let mut app = cases::all()
        .expect("cases")
        .into_iter()
        .find(|c| c.id == "layout-grid-resize")
        .expect("case")
        .mount();
    let tile = app.find(test_id("after-span")).expect("tile after span");
    let wide = app.ui().bounds(tile).expect("wide tile");
    app.resize(160.0, 100.0);
    let narrow = app.ui().bounds(tile).expect("narrow tile");
    assert_eq!((wide.x, wide.y), (148.0, 12.0));
    assert_eq!((narrow.x, narrow.y), (12.0, 44.0));
}

#[test]
fn the_edge_badge_keeps_its_position_when_the_contents_scroll() {
    let mut case = *cases::all()
        .expect("cases")
        .into_iter()
        .find(|c| c.id == "layout-fixed-edge")
        .expect("case");
    let scroll = case.prepare.take().expect("scroll setup");
    let mut app = case.mount();
    let badge = app.find(test_id("fixed-badge")).expect("badge");
    let initial = app.ui().bounds(badge).expect("before scroll");
    let scroller = app
        .find(test_id("fixed-scroller"))
        .expect("scroll container");
    scroll(&mut app);
    assert_eq!(app.ui().bounds(badge), Some(initial));
    assert_eq!(app.ui().scroll_offset(scroller).expect("offset").y, 64.0);
}
