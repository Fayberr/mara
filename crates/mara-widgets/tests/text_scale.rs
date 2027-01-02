//! Checkboxes, switches, radio buttons, sliders and other small parts grow with
//! the text size of the theme, at once and without losing their proportions.

mod common;

use common::{Mounted, mount_with};
use mara_reactive::{Scope, Signal};
use mara_testing::{NodeId, Role, TestApp, role, test_id};
use mara_types::Rect;
use mara_ui::{Element, IntoElement, Styled, column};
use mara_widgets::{
    Theme, badge, button, checkbox, icon_button, icons, kbd, number_field, progress, radio_group,
    range_slider, slider, switch,
};

type State = (Signal<bool>, Signal<f32>);

fn controls(cx: Scope) -> (State, Element) {
    let (on, value) = (cx.signal(true), cx.signal(0.5));
    let (choice, low, high) = (cx.signal(0), cx.signal(0.2), cx.signal(0.8));
    let amount = cx.signal(3.0);
    let view = column()
        .gap(8.0)
        .child(checkbox(on).label("Check"))
        .child(switch(on).label("Switch"))
        .child(radio_group(choice, ["One", "Two"]))
        .child(slider(value).test_id("slider"))
        .child(range_slider(low, high).test_id("range"))
        .child(progress(move || value.get()).test_id("progress"))
        .child(badge("Badge").test_id("badge"))
        .child(button("Add").icon(icons::PLUS))
        .child(icon_button(icons::TRASH, "Delete"))
        .child(kbd("Ctrl K"))
        .child(number_field(amount));
    ((on, value), view)
}

fn all(scale: f32) -> Mounted<State> {
    mount_with(TestApp::builder().size(420.0, 760.0).scale(scale), controls)
}

fn bounds(app: &TestApp, id: NodeId) -> Rect {
    app.ui().bounds(id).expect("placed")
}

fn size_of(app: &TestApp, what: Role) -> (f32, f32) {
    let found = app.find_all(role(what));
    let at = bounds(app, found[0]);
    (at.width.round(), at.height.round())
}

fn set(m: &mut Mounted<State>, scale: f32) {
    m.theme.set(Theme::light().with_text_scale(scale));
    m.app.settle();
}

#[test]
fn marks_grow_with_the_text_while_the_program_runs() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut m = all(scale);
        for (text, mark, track) in [
            (1.0, 16.0, (32.0, 18.0)),
            (1.25, 20.0, (42.0, 24.0)),
            (1.5, 24.0, (48.0, 27.0)),
            (2.0, 32.0, (64.0, 36.0)),
            // Small text keeps marks that can be hit.
            (0.8, 16.0, (32.0, 18.0)),
        ] {
            set(&mut m, text);
            assert_eq!(size_of(&m.app, Role::Checkbox), (mark, mark), "{text}");
            assert_eq!(size_of(&m.app, Role::Radio), (mark, mark), "{text}");
            assert_eq!(size_of(&m.app, Role::Switch), track, "{text}");
            let slider = bounds(&m.app, m.app.find(test_id("slider")).expect("slider"));
            assert_eq!(slider.height.round(), 20.0 * mark / 16.0, "{text}");
        }
    }
}

#[test]
fn nothing_is_cut_off_or_touches_at_any_text_size() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for text in [1.0, 1.5, 2.0] {
            let mut m = all(scale);
            set(&mut m, text);
            let report = m.app.lint();
            assert!(report.is_clean(), "scale {scale}, text {text}: {report}");
        }
    }
}

#[test]
fn a_large_slider_follows_the_pointer_by_the_middle_of_its_thumb() {
    for text in [1.0, 2.0] {
        let mut m = all(1.0);
        set(&mut m, text);
        for id in ["slider", "range"] {
            let at = bounds(&m.app, m.app.find(test_id(id)).expect(id));
            let knob = 16.0 * text;
            let travel = at.width - knob;
            for share in [0.0_f32, 0.25, 0.5] {
                let x = at.x + knob / 2.0 + travel * share;
                m.app.click_at(x, at.y + at.height / 2.0);
                m.app.settle();
                if id == "slider" {
                    assert!((m.state.1.get_untracked() - share).abs() < 0.001);
                }
                // The knob, white, is around that place.
                let pixels = m.app.render();
                let middle = (at.y + at.height / 2.0) as u32;
                for off in [-knob / 2.0 + 2.5, 0.0, knob / 2.0 - 2.5] {
                    let seen = pixels.rgb_at((x + off) as u32, middle);
                    assert_eq!(seen, [255; 3], "{id}, text {text}, {share}, {off}");
                }
            }
        }
    }
}

#[test]
fn a_size_an_app_gave_stays() {
    let mut m = mount_with(TestApp::builder().size(300.0, 200.0), |cx: Scope| {
        let value = cx.signal(0.0);
        let view = slider(value)
            .thumb_size(10.0)
            .height(30.0)
            .test_id("slider");
        ((cx.signal(false), value), view.into_element())
    });
    set(&mut m, 2.0);
    let at = bounds(&m.app, m.app.find(test_id("slider")).expect("slider"));
    assert_eq!(at.height, 30.0);
    let pixels = m.app.render();
    let middle = (at.y + 15.0) as u32;
    assert_eq!(pixels.rgb_at((at.x + 5.0) as u32, middle), [255; 3]);
    assert_ne!(pixels.rgb_at((at.x + 12.0) as u32, middle), [255; 3]);
}
