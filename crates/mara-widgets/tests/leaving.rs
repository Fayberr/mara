//! Content that is fading out still paints, after the state it was built from
//! is already gone. Nothing may mind.

mod common;

use common::*;
use mara_testing::TestApp;
use mara_ui::{Element, Interactive, Styled, column, dynamic, show};
use mara_widgets::{Theme, Toasts, button, dialog, provide_theme, text_input, toast, toaster};

#[test]
fn a_page_with_toasts_can_go_away() {
    let mut m = mount_with(TestApp::builder().size(640.0, 480.0), |cx| {
        let page = cx.signal(0);
        let view = column().child(dynamic(move |cx| -> Element {
            if page.get() == 1 {
                return column().child("Elsewhere");
            }
            let toasts = Toasts::new(cx);
            toasts.show(toast("Saved"));
            column().child(toaster(toasts))
        }));
        (page, view)
    });
    let page = m.state;
    m.app.advance(400);
    page.set(1);
    m.app.advance(60);
    m.app.advance(10_000);
    assert!(m.app.find("Saved").is_none());
    m.app.assert_idle();
}

#[test]
fn a_dialog_whose_field_dies_with_it_closes_cleanly() {
    let mut m = mount_with(TestApp::builder().size(560.0, 420.0), |cx| {
        let open = cx.signal(true);
        let view = column().child(
            dialog(open, "Rename")
                .body(|cx| text_input(cx.signal(String::from("Atlas"))).autofocus()),
        );
        (open, view)
    });
    settle(&mut m.app);
    m.app.key("Escape");
    m.app.advance(60);
    m.app.advance(60);
    settle(&mut m.app);
    assert!(m.app.find("Rename").is_none());
}

#[test]
fn a_leaving_section_with_its_own_theme_fades_out_cleanly() {
    let mut m = mount_with(TestApp::builder().size(560.0, 420.0), |cx| {
        let there = cx.signal(true);
        let view = column().child(show(
            move || there.get(),
            |cx| {
                provide_theme(Theme::dark());
                column()
                    .exit(|s| s.opacity(0.0))
                    .child(text_input(cx.signal(String::from("Atlas"))).autofocus())
                    .child(button("Saving").loading(cx.signal(true)))
            },
        ));
        (there, view)
    });
    let there = m.state;
    m.app.advance(400);
    there.set(false);
    m.app.advance(30);
    m.app.advance(30);
    m.app.advance(600);
}
