use mara_testing::{TestApp, test_id};
use mara_visuals::cases;
use std::time::{Duration, Instant};

fn mount(id: &str, prepare: bool) -> TestApp {
    let mut case = *cases::all()
        .expect("cases")
        .into_iter()
        .find(|c| c.id == id)
        .expect("case");
    if !prepare {
        case.prepare = None;
    }
    case.mount()
}

#[test]
fn gif_advances_to_distinct_frames_and_pauses() {
    let mut app = mount("images-animated-gif", false);
    let pixel = |app: &TestApp| app.pixels().rgb_at(18, 19);
    let deadline = Instant::now() + Duration::from_secs(3);
    while pixel(&app) != [183, 69, 70] {
        assert!(Instant::now() < deadline, "first GIF frame did not load");
        std::thread::sleep(Duration::from_millis(2));
        app.advance(1);
    }
    app.advance(180);
    assert_eq!(pixel(&app), [47, 96, 145]);
    app.advance(240);
    assert_eq!(pixel(&app), [85, 131, 77]);
    app.click(test_id("pause"));
    app.advance(800);
    assert_eq!(pixel(&app), [85, 131, 77]);
    app.assert_idle();
}

#[test]
fn decode_fades_from_the_placeholder_then_goes_idle() {
    let app = mount("images-placeholder-fade", false);
    assert_eq!(app.pixels().rgb_at(16, 16), [244, 227, 186]);
    let mut app = mount("images-placeholder-fade", true);
    let middle = app.pixels().rgb_at(16, 16);
    assert!(middle[0] > 47 && middle[0] < 244, "{middle:?}");
    app.advance(400);
    assert_eq!(app.pixels().rgb_at(16, 16), [47, 96, 145]);
    app.assert_idle();
}

#[test]
fn live_image_revision_repaints_without_replacing_the_view() {
    let mut app = mount("images-live-pixels", false);
    assert_eq!(app.pixels().rgb_at(24, 24), [85, 131, 77]);
    assert_eq!(app.pixels().rgb_at(36, 52), [231, 180, 75]);
    app.click(test_id("update-colors"));
    assert_eq!(app.pixels().rgb_at(24, 24), [47, 96, 145]);
    assert_eq!(app.pixels().rgb_at(36, 52), [231, 180, 75]);
}
