//! The caret of an empty field stands beside the placeholder, never on it.

mod common;

use common::*;
use mara_testing::{Role, TestApp, role};
use mara_ui::{Interactive, Styled, column};
use mara_widgets::{text_area, text_input};

/// The columns of the field, left to right, that hold something other than its
/// background, as runs `(start, end)`.
fn drawn(app: &TestApp, scale: f32) -> Vec<(u32, u32)> {
    let id = app.find(role(Role::TextInput)).expect("a field");
    let b = app.ui().bounds(id).expect("laid out");
    let px = |v: f32| (v * scale).round() as u32;
    // Inside the border and the focus ring, on the line of the text.
    let (left, right) = (px(b.x) + px(3.0), px(b.x + b.width * 0.6));
    let rows = px(b.y) + px(5.0)..px(b.bottom()) - px(5.0);
    let background = app.pixels().rgb_at(px(b.right() - 6.0), px(b.y + 6.0));
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in left..right {
        let inked = rows.clone().any(|y| {
            let p = app.pixels().rgb_at(x, y);
            p.iter()
                .zip(background)
                .any(|(&a, b)| (i32::from(a) - i32::from(b)).abs() > 40)
        });
        match runs.last_mut() {
            Some(run) if inked && run.1 == x => run.1 = x + 1,
            _ if inked => runs.push((x, x + 1)),
            _ => {}
        }
    }
    runs
}

#[test]
fn the_caret_of_an_empty_field_leaves_room_before_the_placeholder() {
    for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
        for multiline in [false, true] {
            let mut m = mount_with(
                TestApp::builder().size(360.0, 200.0).scale(scale),
                move |cx| {
                    let value = cx.signal(String::new());
                    // A vertical stem at the very start is the hardest letter.
                    let field = if multiline {
                        column().child(text_area(value).placeholder("Hello").autofocus())
                    } else {
                        column().child(text_input(value).placeholder("Hello").autofocus())
                    };
                    ((), field.width(240.0).padding(12.0))
                },
            );
            m.app.render();
            let runs = drawn(&m.app, scale);
            let width = (1.5 * scale).round() as u32;
            assert!(
                runs.len() >= 2,
                "caret and letters run together at scale {scale}, multiline {multiline}: {runs:?}"
            );
            let (caret, first) = (runs[0], runs[1]);
            assert_eq!(caret.1 - caret.0, width, "scale {scale}: {runs:?}");
            assert!(first.0 > caret.1, "scale {scale}: {runs:?}");

            // The first letter takes over from where the placeholder began.
            m.app.type_text("H");
            m.app.render();
            let typed = drawn(&m.app, scale);
            // A column of antialiasing is fainter in the muted color.
            assert!(
                typed[0].0.abs_diff(first.0) <= 1,
                "the text does not start where the hint did at scale {scale}: {typed:?}"
            );
        }
    }
}

#[test]
fn multiline_overflow_stays_at_the_top_until_caret_is_needed() {
    for (min, max) in [(2, 2), (1, 4)] {
        let mut m = mount_with(TestApp::builder().size(360.0, 200.0), move |cx| {
            let value = cx.signal(String::from("Hello\n\n\n\n\n\n"));
            (
                value,
                column().width(240.0).child(text_area(value).rows(min, max)),
            )
        });
        m.app.render();
        let top = drawn(&m.app, 1.0);
        assert!(top.len() > 1, "the first line should be visible");

        m.state.set(String::from("Hello\n\n\n\n\n\n\n"));
        m.app.render();
        assert_eq!(drawn(&m.app, 1.0), top);

        m.app.key("Tab");
        m.app.render();
        assert_eq!(
            drawn(&m.app, 1.0).len(),
            1,
            "only the caret should be visible"
        );
        m.app.type_text("typed");
        assert!(m.state.get().ends_with("\ntyped"));
    }
}
