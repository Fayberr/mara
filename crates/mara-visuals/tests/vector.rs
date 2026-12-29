use mara_testing::test_id;
use mara_visuals::cases;

#[test]
fn dashes_march_and_the_trace_reaches_the_end() {
    let mut case = *cases::all()
        .expect("cases")
        .into_iter()
        .find(|c| c.id == "vector-moving-dashes-trace")
        .expect("case");
    case.prepare = None;
    let mut app = case.mount();
    let red = [183, 69, 70];
    let blue = [47, 96, 145];
    let guide = [211, 221, 212];
    assert_eq!(app.pixels().rgb_at(31, 36), red);
    assert_eq!(app.pixels().rgb_at(138, 128), guide);
    app.click(test_id("animate"));
    app.advance(200);
    assert_ne!(app.pixels().rgb_at(31, 36), red);
    assert_eq!(app.pixels().rgb_at(58, 96), blue);
    assert_eq!(app.pixels().rgb_at(138, 128), guide);
    app.advance(240);
    assert_eq!(app.pixels().rgb_at(138, 128), blue);
    app.assert_idle();
}

#[test]
fn the_morph_moves_the_outline_through_an_intermediate_frame() {
    let mut case = *cases::all()
        .expect("cases")
        .into_iter()
        .find(|c| c.id == "vector-path-morph")
        .expect("case");
    case.prepare = None;
    let mut app = case.mount();
    let paper = [237, 240, 233];
    assert_ne!(app.pixels().rgb_at(44, 38), paper);
    assert_eq!(app.pixels().rgb_at(148, 58), paper);
    app.click(test_id("animate"));
    app.advance(200);
    assert_eq!(app.pixels().rgb_at(44, 38), paper);
    assert_ne!(app.pixels().rgb_at(108, 72), paper);
    app.advance(240);
    assert_ne!(app.pixels().rgb_at(148, 58), paper);
    app.assert_idle();
}
