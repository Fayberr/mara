//! Synthetic fingers for [`TestApp`]. They exercise the gesture handling, not
//! the hardware or the system's own touch translation.

use crate::app::TestApp;
use crate::query::Target;
use mara_types::{
    Point, PointerButton, PointerEvent, PointerEventKind, PointerId, PointerType, WindowEvent,
};

/// Time between the samples of a [`TestApp::swipe`], as a 125 Hz panel sends.
const SAMPLE_MS: u64 = 8;

impl TestApp {
    /// Puts finger `finger` down at `(x, y)`. Fingers are told apart by number.
    ///
    /// ```
    /// use mara_testing::TestApp;
    /// use mara_ui::prelude::*;
    ///
    /// let mut app = TestApp::new(|_| column().child(row().on_click(|| {}).child("Go")));
    /// app.touch_down(0, 10.0, 10.0);
    /// app.touch_up(0, 10.0, 10.0);
    /// ```
    pub fn touch_down(&mut self, finger: u64, x: f32, y: f32) {
        let kind = PointerEventKind::Down(PointerButton::Primary);
        self.touch(finger, kind, Point::new(x, y));
    }

    /// Moves a finger that is down.
    pub fn touch_move(&mut self, finger: u64, x: f32, y: f32) {
        self.touch(finger, PointerEventKind::Move, Point::new(x, y));
    }

    /// Lifts a finger.
    pub fn touch_up(&mut self, finger: u64, x: f32, y: f32) {
        let kind = PointerEventKind::Up(PointerButton::Primary);
        self.touch(finger, kind, Point::new(x, y));
    }

    /// The system takes a finger away, as palm rejection or an edge gesture does.
    pub fn touch_cancel(&mut self, finger: u64, x: f32, y: f32) {
        self.touch(finger, PointerEventKind::Cancel, Point::new(x, y));
    }

    /// Taps a query match or a point with one finger.
    pub fn tap(&mut self, target: impl Into<Target>) {
        let p = self.resolve_target(target.into());
        // A new gesture, however soon after the last one.
        self.ui_mut().reset_click_count();
        self.touch_down(0, p.x, p.y);
        self.advance(30);
        self.touch_up(0, p.x, p.y);
    }

    /// Rests one finger on a query match or a point long enough for a long
    /// press, then lifts it.
    pub fn long_press(&mut self, target: impl Into<Target>) {
        let p = self.resolve_target(target.into());
        self.ui_mut().reset_click_count();
        self.touch_down(0, p.x, p.y);
        self.advance(600);
        self.touch_up(0, p.x, p.y);
    }

    /// Drags one finger from `from` to `to` at a constant speed over `ms`
    /// milliseconds and lifts it while still moving, so that it flings.
    pub fn swipe(&mut self, from: impl Into<Target>, to: impl Into<Target>, ms: u64) {
        let from = self.resolve_target(from.into());
        let to = self.resolve_target(to.into());
        self.ui_mut().reset_click_count();
        self.touch_down(0, from.x, from.y);
        let steps = (ms / SAMPLE_MS).max(1);
        let mut p = from;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.advance(ms / steps);
            self.touch_move(0, p.x, p.y);
        }
        self.touch_up(0, p.x, p.y);
    }

    fn touch(&mut self, finger: u64, kind: PointerEventKind, position: Point) {
        // Zero belongs to the mouse.
        let id = PointerId(finger.saturating_add(1));
        let event = PointerEvent::new(id, kind, PointerType::Touch, position, self.modifiers);
        self.send_event(WindowEvent::Pointer(event));
        self.render_frame();
    }
}
