//! Text-field direction through pointer and keyboard events.

mod common;

use mara_testing::{Role, TestApp, role};
use mara_ui::Interactive;
use mara_widgets::text_input;
#[test]
fn rtl_field_prefix_suffix_and_visual_caret_work_in_both_directions() {
    use mara_ui::{Direction, IntoElement, Styled};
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
