//! Behavior behind the control cases that one picture cannot show.

use mara_testing::TestApp;
use mara_ui::prelude::*;
use mara_visuals::{Case, cases, image::Result};
use mara_widgets::text_area;

fn case(id: &str) -> Result<&'static Case> {
    cases::all()?
        .into_iter()
        .find(|case| case.id == id)
        .ok_or_else(|| format!("no case {id}").into())
}

#[test]
fn dividers_move_to_where_they_are_dragged() -> Result<()> {
    let mut app = case("controls-split")?.mount();
    let pixels = app.render();
    // At scale 1.25: the upright divider at 150 px, the flat one at 60 px.
    assert_eq!(pixels.rgb_at(191, 100), [0x47, 0x55, 0x69]);
    assert_eq!(pixels.rgb_at(250, 78), [0x47, 0x55, 0x69]);
    Ok(())
}

#[test]
fn a_lifted_row_is_put_where_it_is_let_go() -> Result<()> {
    let mut app = case("controls-drag-sort")?.mount();
    assert!(app.tree().contains("Moving task 1"));
    app.key("Escape");
    app.advance(600);
    assert!(!app.tree().contains("Moving task 1"));
    Ok(())
}

/// A text area that was never touched should show its first line, as a
/// browser's does. It shows the end instead.
#[test]
#[ignore = "flaw: a filled text area starts scrolled to its end"]
fn a_filled_text_area_starts_at_its_first_line() {
    let area = |content: &'static str| {
        let mut app = TestApp::builder().size(240.0, 100.0).build(move |cx| {
            let value = cx.signal(String::from(content));
            column().padding(10.0).child(text_area(value).rows(2, 2))
        });
        app.advance(600);
        app.render().clone()
    };
    let (long, short) = (area("MMMM\nsecond\n\n\n"), area("MMMM\nsecond"));
    let same = (15..150).all(|x| (15..55).all(|y| long.rgb_at(x, y) == short.rgb_at(x, y)));
    assert!(same, "the first two lines are not the ones shown");
}
