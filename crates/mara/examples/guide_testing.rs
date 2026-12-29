//! Headless testing with `TestApp`, queries, actions, and `assert_idle`.

use mara::prelude::*;
use mara_testing::{TestApp, role_name, test_id, text_contains};

pub fn view(cx: Scope) -> Element {
    let name = cx.signal(String::new());
    let saved = cx.signal(String::from("Unsaved"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_input(name).placeholder("Name").test_id("name-input"))
        .child(button("Save").primary().on_click(move || {
            saved.set(format!("Saved: {}", name.get_untracked()));
        }))
        .child(text_rx(saved))
}

pub fn run_headless() {
    let mut app = TestApp::builder().size(360.0, 200.0).scale(1.0).build(view);

    app.click(test_id("name-input"));
    app.type_text("Ada");
    app.click(role_name(Role::Button, "Save"));

    assert!(app.find(text_contains("Saved: Ada")).is_some());
    app.advance(500);
    app.assert_idle();
    let _dump = app.tree();
}

fn main() -> mara::Result<()> {
    run_headless();
    App::new()
        .window(Window::new("Testing").size(360.0, 200.0), view)
        .run()
}
