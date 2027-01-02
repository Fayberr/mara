//! Text-field direction through pointer and keyboard events.

mod common;

use mara_testing::{Role, TestApp, role, test_id};
use mara_ui::{Interactive, Styled, column};
use mara_widgets::{text_area, text_input};

#[test]
fn rtl_field_prefix_suffix_and_visual_caret_work_in_both_directions() {
    use mara_ui::{Direction, IntoElement};
    use mara_widgets::{icon_button, icons};

    for rtl in [false, true] {
        let mut m = common::mount(move |cx| {
            let value = cx.signal(if rtl { "אבגדה" } else { "abcde" }.to_owned());
            let direction = if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            let field = text_input(value)
                .direction(direction)
                .placeholder("חיפוש")
                .prefix(mara_ui::text("@").test_id("prefix"))
                .suffix(
                    icon_button(icons::CLOSE, "Clear").on_click(move || value.set(String::new())),
                );
            (value, field.into_element())
        });
        let app = &mut m.app;
        let prefix = app.find(mara_testing::test_id("prefix")).expect("prefix");
        let clear = app
            .find(mara_testing::role_name(Role::Button, "Clear"))
            .expect("clear");
        let x = |app: &TestApp, id| app.ui().bounds(id).expect("bounds").center().x;
        assert_eq!(x(app, prefix) > x(app, clear), rtl);
        let id = app.find(role(Role::TextInput)).expect("input");
        let input = app.ui().bounds(id).expect("field bounds");
        let start = if rtl {
            input.right() - 34.0
        } else {
            input.x + 34.0
        };
        app.click_at(start, input.center().y);
        app.key(if rtl { "Right" } else { "Left" });
        app.key(if rtl { "Right" } else { "Left" });
        app.key(if rtl { "Left" } else { "Right" });
        app.type_text("!");
        assert_eq!(m.state.get(), if rtl { "א!בגדה" } else { "a!bcde" });
        app.click(mara_testing::role_name(Role::Button, "Clear"));
        assert_eq!(m.state.get(), "");
    }
}

#[test]
fn the_highlight_in_a_text_area_has_no_gap_or_stripe_between_lines() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for (size, height) in [(11.0, 1.0), (11.0, 1.3), (14.0, 1.45), (15.5, 1.5)] {
            let mut app = TestApp::builder()
                .size(160.0, 260.0)
                .scale(scale)
                .build(move |cx| {
                    let value = cx.signal("the quick brown fox jumps over the lazy dog ".repeat(3));
                    let area = text_area(value).test_id("area").height(220.0);
                    column().child(area.font_size(size).line_height(height))
                });
            app.click(test_id("area"));
            app.key("Ctrl+A");
            let fill = mara_widgets::Theme::light().colors.selection;
            let bands: Vec<_> = (app.ui().scene().ops().iter())
                .filter_map(|op| match op {
                    mara_scene::Op::Rect(r) if r.brush == mara_scene::Brush::Solid(fill) => {
                        Some(r.shape.rect)
                    }
                    _ => None,
                })
                .collect();
            assert!(bands.len() >= 3, "{bands:?}");
            for pair in bands.windows(2) {
                assert_eq!(pair[0].bottom(), pair[1].y, "scale {scale}: {pair:?}");
            }
        }
    }
}
