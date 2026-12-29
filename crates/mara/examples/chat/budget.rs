//! Load-independent costs of the chat workspace, checked by `tools/bench`.

#[path = "../../tests/budget/measure.rs"]
mod measure;

use super::*;
use mara::prelude::Point;
use mara_testing::{TestApp, Wakeup, test_id};

fn mount(extra: bool) -> (TestApp, Chat) {
    let state = RefCell::new(None);
    let builder = fonts().into_iter().fold(
        TestApp::builder().size(1280.0, 820.0).verify_damage(false),
        |b, f| b.font(f),
    );
    let mut app = builder.build(|cx| {
        let chat = Chat::new(cx, false, 1280.0, false);
        state.replace(Some(chat.clone()));
        let view = view::chat_view(cx, chat);
        if extra {
            column()
                .width(pct(100.0))
                .height(pct(100.0))
                .child(spinner())
                .child(column().grow(1.0).min_height(0.0).child(view))
        } else {
            view.into_element()
        }
    });
    app.render();
    (app, state.into_inner().expect("mounted chat"))
}

/// 1 when a resting app would keep waking up.
fn busy(app: &mut TestApp) -> f64 {
    app.advance(2000);
    f64::from(!matches!(app.wakeup(), Wakeup::Idle))
}

#[test]
#[ignore = "run by tools/bench in release mode"]
fn budget() {
    let (mut app, chat) = measure::start("chat", || mount(false));
    measure::report("chat", "busy_at_rest", busy(&mut app));

    app.click(test_id("composer"));
    let text = "The ferry is booked for nine, bring the field kit. ";
    let letters: Vec<String> = text.chars().map(String::from).collect();
    measure::per_frame("chat", "typing", 40, |i| {
        app.type_text(&letters[i % letters.len()]);
    });
    measure::per_frame("chat", "hover", 40, |i| {
        app.move_to(640.0, 160.0 + (i % 10) as f32 * 52.0);
    });
    measure::per_frame("chat", "scroll", 40, |i| {
        let step = if (i / 10) % 2 == 0 { 40.0 } else { -40.0 };
        app.scroll(test_id("timeline"), Point::new(0.0, step));
    });
    measure::per_frame("chat", "moving", 40, |i| {
        chat.typing.set(i % 2 == 0);
        app.render();
    });
    let (mut app, _) = mount(true);
    measure::per_frame("chat", "spinner", 40, |_| app.advance(16));
}
