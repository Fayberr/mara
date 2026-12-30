//! A themed window around one view, with its signals handed back to the test.

#![allow(dead_code, reason = "each test binary uses a different part")]

use mara_reactive::{Scope, Signal};
use mara_testing::{NodeId, TestApp, TestAppBuilder};
use mara_ui::{Element, Styled, column};
use mara_widgets::{Theme, themed};
use std::cell::RefCell;
use std::rc::Rc;

type Built<T> = Rc<RefCell<Option<(Signal<Theme>, T)>>>;

/// What [`mount`] hands to the view and back to the test.
pub struct Mounted<T> {
    pub app: TestApp,
    pub theme: Signal<Theme>,
    pub state: T,
}

/// Mounts `view` inside a padded, themed box. `view` returns its signals so the
/// test can read and set them.
pub fn mount<T: Copy + 'static>(view: impl Fn(Scope) -> (T, Element) + 'static) -> Mounted<T> {
    mount_with(TestApp::builder().size(360.0, 280.0), view)
}

pub fn mount_with<T: Copy + 'static>(
    builder: TestAppBuilder,
    view: impl Fn(Scope) -> (T, Element) + 'static,
) -> Mounted<T> {
    let out: Built<T> = Rc::default();
    let sink = out.clone();
    let view = Rc::new(view);
    let mut app = builder.build(move |cx| {
        let theme = cx.signal(Theme::light());
        themed(theme, move |cx| {
            let (state, element) = view(cx);
            *sink.borrow_mut() = Some((theme, state));
            column().padding(20.0).gap(16.0).child(element)
        })
    });
    app.render();
    let (theme, state) = out.borrow_mut().take().expect("the view was built");
    Mounted { app, theme, state }
}

/// The color of the pixel at a logical position, at scale 1.
pub fn pixel(app: &TestApp, x: f32, y: f32) -> [u8; 3] {
    app.pixels().rgb_at(x as u32, y as u32)
}

/// Whether two colors differ by more than rounding.
pub fn differs(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 6)
}

/// The accessibility value of the matched element.
pub fn value(app: &TestApp, id: NodeId) -> String {
    app.ui()
        .aria_value(id)
        .map(|v| v.to_string())
        .unwrap_or_default()
}

/// Lets every running animation finish.
pub fn settle(app: &mut TestApp) {
    app.advance(3000);
}

/// Animations that pointer events started finish, then nothing is left to do.
pub trait Settled {
    fn assert_idle_after_settling(&mut self);
}

impl Settled for TestApp {
    fn assert_idle_after_settling(&mut self) {
        settle(self);
        self.assert_idle();
    }
}

/// Writes the settled frame to the directory in `MARA_SHEET_DIR`, to look at
/// states that no committed snapshot covers.
pub fn sheet(app: &mut TestApp, name: &str) {
    settle(app);
    if let Some(directory) = std::env::var_os("MARA_SHEET_DIR") {
        let path = std::path::PathBuf::from(directory).join(format!("{name}.png"));
        app.pixels().save(&path).expect("save the frame");
    }
}

/// Sends one mouse event, to look at a frame in the middle of a gesture.
pub fn mouse(app: &mut TestApp, kind: mara_types::PointerEventKind, x: f32, y: f32) {
    use mara_types::{Modifiers, Point, PointerEvent, PointerId, PointerType, WindowEvent};
    app.window_event(WindowEvent::Pointer(PointerEvent::new(
        PointerId::MOUSE,
        kind,
        PointerType::Mouse,
        Point::new(x, y),
        Modifiers::default(),
    )));
}

/// Both themes at both scales, as (suffix, theme, scale).
pub fn looks() -> [(&'static str, Theme, f32); 4] {
    [
        ("light_100", Theme::light(), 1.0),
        ("light_125", Theme::light(), 1.25),
        ("dark_100", Theme::dark(), 1.0),
        ("dark_125", Theme::dark(), 1.25),
    ]
}
