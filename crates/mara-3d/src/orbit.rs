//! Turning, moving and zooming the camera by hand.

use crate::camera::{Camera, View};
use crate::math::Vec3;
use mara_reactive::{Signal, signal, untrack};
use mara_types::{Key, Point, PointerButton, Size};
use mara_ui::Event;

/// Lets people look around a scene: dragging turns it, dragging with the right or middle button
/// or with Shift moves it, the wheel and two fingers zoom. With the keyboard the arrows turn,
/// Shift and the arrows move, plus and minus zoom, and Home goes back to the start.
///
/// Make one in a view function, where it lives as long as the view. The app can read and move
/// the camera too.
///
/// ```
/// use mara_3d::{Camera, Mesh, Orbit, node, scene3d};
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn view(_: Scope) -> Element {
///     let orbit = Orbit::new(Camera::new((3.0, 2.0, 4.0), (0.0, 0.0, 0.0))).zoom(2.0, 20.0);
///     column()
///         .child(scene3d().orbit(orbit).node(node(Mesh::cube(1.0))).size(300.0))
///         .child(row().on_click(move || orbit.reset()).child("Back to the start"))
/// }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    start: Camera,
    camera: Signal<Camera>,
    zoom: (f32, f32),
    drag: Signal<Option<Drag>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    down: Point,
    last: Point,
    moves: bool,
    /// The pointer went far enough not to be a click.
    begun: bool,
}

/// Degrees for one press of an arrow key.
const STEP: f32 = 15.0;
/// Logical pixels before a press becomes a drag.
const SLACK: f32 = 4.0;

impl Orbit {
    pub fn new(camera: Camera) -> Self {
        Self {
            start: camera,
            camera: signal(camera),
            zoom: (0.01, 10_000.0),
            drag: signal(None),
        }
    }

    /// The smallest and largest distance to what is looked at; for a flat camera the height seen.
    pub fn zoom(mut self, least: f32, most: f32) -> Self {
        self.zoom = (least.max(1e-4), most.max(least));
        self
    }

    /// Where the camera is now. Reactive.
    pub fn camera(&self) -> Camera {
        self.camera.get()
    }

    /// Puts the camera somewhere else.
    pub fn set(&self, camera: Camera) {
        if untrack(|| self.camera.get()) != camera {
            self.camera.set(camera);
        }
    }

    /// Goes back to where it began.
    pub fn reset(&self) {
        self.set(self.start);
    }

    fn now(&self) -> Camera {
        untrack(|| self.camera.get())
    }

    /// Turns around what is looked at: to the right and up, in degrees.
    pub fn turn_by(&self, right: f32, up: f32) {
        let mut camera = self.now();
        let top = camera.up.unit_or(Vec3::Y);
        let back = camera.at - camera.target;
        let distance = back.length();
        let height = (back.dot(top) / distance.max(1e-12))
            .clamp(-1.0, 1.0)
            .asin();
        // Never over the top, where left and right would change places.
        let most = 89.0_f32.to_radians();
        let raised = (height + up.to_radians()).clamp(-most.max(height), most.max(height));
        let flat = back - top * back.dot(top);
        let fallback = top
            .cross(Vec3::new(1.0, 0.0, 0.0))
            .unit_or(Vec3::new(0.0, 0.0, 1.0));
        let flat = flat.unit_or(fallback);
        let (sin, cos) = right.to_radians().sin_cos();
        let flat = flat * cos + top.cross(flat) * sin;
        camera.at = camera.target + (flat * raised.cos() + top * raised.sin()) * distance;
        self.set(camera);
    }

    /// Moves the camera and what it looks at, in parts of the height seen.
    pub fn move_by(&self, right: f32, up: f32) {
        let mut camera = self.now();
        let back = camera.at - camera.target;
        let seen = match camera.view {
            View::Deep(angle) => {
                back.length() * 2.0 * (angle.clamp(1.0, 170.0).to_radians() * 0.5).tan()
            }
            View::Flat(height) => height,
        };
        let side = camera.up.cross(back).unit_or(Vec3::new(1.0, 0.0, 0.0));
        let top = back.cross(side).unit_or(Vec3::Y);
        let by = (side * right + top * up) * seen;
        camera.at = camera.at + by;
        camera.target = camera.target + by;
        self.set(camera);
    }

    /// Goes nearer by this factor, or farther below 1.
    pub fn zoom_by(&self, factor: f32) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let mut camera = self.now();
        let (least, most) = self.zoom;
        match &mut camera.view {
            View::Deep(_) => {
                let back = camera.at - camera.target;
                let distance = back.length();
                let next = (distance / factor).clamp(least, most);
                let back = back.unit_or(Vec3::new(0.0, 0.0, 1.0));
                camera.at = camera.target + back * next;
            }
            View::Flat(height) => *height = (*height / factor).clamp(least, most),
        }
        self.set(camera);
    }

    pub(crate) fn pointer_down(&self, event: &mut Event) {
        let moves = match event.button() {
            Some(PointerButton::Primary) => event.modifiers().shift,
            Some(PointerButton::Secondary | PointerButton::Middle) => true,
            _ => return,
        };
        // A press of the primary button may still become a click on a node.
        if event.button() != Some(PointerButton::Primary) {
            event.capture_pointer();
        }
        let down = event.local_position();
        self.drag.set(Some(Drag {
            down,
            last: down,
            moves,
            begun: false,
        }));
    }

    pub(crate) fn pointer_moved(&self, event: &mut Event) {
        let Some(mut drag) = untrack(|| self.drag.get()) else {
            return;
        };
        let (at, size) = (event.local_position(), event.size());
        let far = (at.x - drag.down.x).hypot(at.y - drag.down.y);
        if !drag.begun && far < SLACK {
            return;
        }
        if !drag.begun {
            event.capture_pointer();
            drag.begun = true;
        }
        let Size { height, .. } = size;
        let by = |a: f32, b: f32| (a - b) / height.max(1.0);
        let (right, down) = (by(at.x, drag.last.x), by(at.y, drag.last.y));
        drag.last = at;
        self.drag.set(Some(drag));
        // What is under the pointer comes along.
        if drag.moves {
            self.move_by(-right, down);
        } else {
            self.turn_by(-right * 180.0, down * 180.0);
        }
    }

    pub(crate) fn released(&self) {
        self.drag.set(None);
    }

    pub(crate) fn wheel(&self, event: &mut Event) {
        event.prevent_default();
        self.zoom_by((event.delta().y * 0.002).clamp(-1.0, 1.0).exp());
    }

    pub(crate) fn pinch(&self, event: &mut Event) {
        event.prevent_default();
        self.zoom_by(event.pinch_scale());
        let height = event.size().height.max(1.0);
        let by = event.delta();
        self.move_by(-by.x / height, by.y / height);
    }

    pub(crate) fn key(&self, event: &mut Event) {
        let Some(key) = event.key() else {
            return;
        };
        let shift = event.modifiers().shift;
        let arrow = |right: f32, up: f32| {
            if shift {
                self.move_by(right * 0.1, up * 0.1);
            } else {
                self.turn_by(right * STEP, up * STEP);
            }
        };
        match &key.key {
            Key::ArrowLeft => arrow(-1.0, 0.0),
            Key::ArrowRight => arrow(1.0, 0.0),
            Key::ArrowUp => arrow(0.0, 1.0),
            Key::ArrowDown => arrow(0.0, -1.0),
            Key::Home => self.reset(),
            Key::Character(c) if &**c == "+" || &**c == "=" => self.zoom_by(1.25),
            Key::Character(c) if &**c == "-" => self.zoom_by(0.8),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    }
}
