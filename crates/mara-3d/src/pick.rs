//! Which node is under the pointer, and telling it.

use crate::camera::Camera;
use crate::element::Shared;
use crate::math::{Around, Placed, Vec3};
use crate::mesh::Mesh;
use crate::tree::{Id, Item, Tree, both_sides};
use mara_types::{CursorIcon, Modifiers, Point, PointerButton, Size};
use mara_ui::Event;
use std::cell::RefCell;
use std::rc::Rc;

/// Where a pointer met a node.
///
/// ```
/// use mara_3d::{Mesh, node};
///
/// let globe = node(Mesh::ball(1.0)).on_click_event(|hit| {
///     println!("{:?} on the surface, {:?} in the scene", hit.local, hit.at);
/// });
/// # let _ = globe;
/// ```
#[derive(Clone, Debug)]
pub struct Hit {
    /// The place in the scene.
    pub at: Vec3,
    /// The same place counted from the node whose handler runs, before its size and turn.
    pub local: Vec3,
    /// Where the surface faces there, in the scene.
    pub normal: Vec3,
    /// How far from the camera.
    pub distance: f32,
    pub button: Option<PointerButton>,
    pub modifiers: Modifiers,
    stopped: bool,
}

impl Hit {
    /// The groups around the node do not hear of it.
    pub fn stop_propagation(&mut self) {
        self.stopped = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Click,
    Down,
    Up,
    Move,
    Enter,
    Leave,
}

type Run = RefCell<Box<dyn FnMut(&mut Hit)>>;

/// What one node listens to.
#[derive(Default)]
pub(crate) struct Handlers {
    pub run: Vec<(Kind, Run)>,
    pub cursor: Option<CursorIcon>,
}

impl Handlers {
    pub fn add<R>(&mut self, kind: Kind, mut run: impl FnMut(&mut Hit) -> R + 'static) {
        let run = move |hit: &mut Hit| {
            run(hit);
        };
        self.run.push((kind, RefCell::new(Box::new(run))));
    }

    pub fn is_empty(&self) -> bool {
        self.run.is_empty() && self.cursor.is_none()
    }

    fn call(&self, kind: Kind, hit: &mut Hit) {
        for (_, run) in self.run.iter().filter(|(k, _)| *k == kind) {
            // A handler that causes the same event again is not run inside itself.
            if let Ok(mut run) = run.try_borrow_mut() {
                run(hit);
            }
        }
    }
}

/// A line that starts somewhere and goes on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ray {
    pub from: Vec3,
    pub along: Vec3,
}

impl Ray {
    /// Whether it meets the box, before `most` times its length.
    fn meets(&self, around: &Around, most: f32) -> bool {
        let (mut near, mut far) = (0.0_f32, most);
        for axis in 0..3 {
            let pick = |v: Vec3| v.array()[axis];
            let (from, along) = (pick(self.from), pick(self.along));
            let (min, max) = (pick(around.min), pick(around.max));
            if along == 0.0 {
                if from < min || from > max {
                    return false;
                }
                continue;
            }
            let (a, b) = ((min - from) / along, (max - from) / along);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        near <= far
    }

    /// Where it meets a triangle as a multiple of its length, and the normal there: of the
    /// front only, or of both sides.
    fn triangle(&self, [a, b, c]: [Vec3; 3], both: bool) -> Option<f32> {
        let (ab, ac) = (b - a, c - a);
        let p = self.along.cross(ac);
        let facing = ab.dot(p);
        if facing == 0.0 || !(both || facing > 0.0) {
            return None;
        }
        let from = self.from - a;
        let u = from.dot(p) / facing;
        let q = from.cross(ab);
        let v = self.along.dot(q) / facing;
        let t = ac.dot(q) / facing;
        // A little beyond the edges, or a line between two triangles would miss both.
        let edge = 1e-5;
        (u >= -edge && v >= -edge && u + v <= 1.0 + edge && t >= 0.0).then_some(t)
    }
}

struct Met {
    id: Id,
    t: f32,
    /// In the scene, not of length 1.
    normal: Vec3,
}

fn meet(mesh: &Mesh, world: &Placed, ray: Ray, both: bool, most: f32) -> Option<(f32, Vec3)> {
    let back = world.inverse()?;
    let ray = Ray {
        from: back.point(ray.from),
        along: back.direction(ray.along),
    };
    if !ray.meets(&mesh.around, most) {
        return None;
    }
    let (numbers, stride) = (mesh.data.vertices(), mesh.data.stride());
    let corner = |index: u32| {
        let at = &numbers[index as usize * stride..][..3];
        Vec3::new(at[0], at[1], at[2])
    };
    let mut best: Option<(f32, [Vec3; 3])> = None;
    for triangle in mesh.data.indices().as_chunks::<3>().0 {
        let corners = triangle.map(corner);
        if let Some(t) = ray.triangle(corners, both)
            && t < best.map_or(most, |b| b.0)
        {
            best = Some((t, corners));
        }
    }
    let (t, corners) = best?;
    let [a, b, c] = corners.map(|p| world.point(p));
    Some((t, (b - a).cross(c - a)))
}

impl Tree {
    /// The nearest shown node on the line of sight through a point of the element, and where.
    pub fn pick(&mut self, camera: Camera, at: Point, size: Size) -> Option<(Id, Hit)> {
        if size.width <= 0.0 || size.height <= 0.0 {
            return None;
        }
        self.place();
        let (x, y) = (
            at.x / size.width * 2.0 - 1.0,
            1.0 - at.y / size.height * 2.0,
        );
        let (from, along) = camera.ray(x, y, size.width / size.height);
        // Only what is drawn can be hit, which begins and ends at planes across the view.
        let ahead = (camera.target - camera.at).unit_or(along).dot(along);
        let [near, far] = [camera.range.0, camera.range.1].map(|v| v.max(0.0) / ahead.max(1e-3));
        let ray = Ray {
            from: from + along * near,
            along,
        };
        let mut best: Option<Met> = None;
        for (id, item) in self.items() {
            if !item.visible {
                continue;
            }
            let most = best.as_ref().map_or(far - near, |b| b.t);
            if let Some((t, normal)) = self.met(item, ray, most) {
                best = Some(Met { id, t, normal });
            }
        }
        let Met { id, t, normal } = best?;
        let t = t + near;
        let normal = normal.unit_or(-along);
        let hit = Hit {
            at: from + along * t,
            local: Vec3::ZERO,
            normal: if normal.dot(along) > 0.0 {
                -normal
            } else {
                normal
            },
            distance: t,
            button: None,
            modifiers: Modifiers::default(),
            stopped: false,
        };
        Some((id, hit))
    }

    /// Where a line meets the shape of an item before `most`, and the normal there.
    pub(crate) fn met(&self, item: &Item, ray: Ray, most: f32) -> Option<(f32, Vec3)> {
        let mesh = item.mesh.as_ref()?;
        #[cfg(feature = "gltf")]
        if let Some(around) = self.around_bent(item) {
            // Bending it takes a while, so only where it can be.
            if !ray.meets(&around, most) {
                return None;
            }
            let bent = self.bent(item)?;
            return meet(&bent, &Placed::HERE, ray, both_sides(item), most);
        }
        meet(mesh, &item.world, ray, both_sides(item), most)
    }

    /// The handlers of a node and of everything around it, the innermost first.
    fn listeners(&self, id: Id) -> Vec<Listener> {
        let mut out = Vec::new();
        let mut next = Some(id);
        while let Some(item) = next.and_then(|id| self.item(id)) {
            if let Some(handlers) = &item.handlers {
                out.push(Listener {
                    handlers: Rc::clone(handlers),
                    world: item.world,
                });
            }
            next = item.parent;
        }
        out
    }
}

#[derive(Clone)]
pub(crate) struct Listener {
    handlers: Rc<Handlers>,
    world: Placed,
}

impl Listener {
    fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.handlers, &other.handlers)
    }

    fn call(&self, kind: Kind, hit: &mut Hit) {
        let back = self.world.inverse();
        hit.local = back.map_or(hit.at, |back| back.point(hit.at));
        self.handlers.call(kind, hit);
    }
}

fn nowhere() -> Hit {
    Hit {
        at: Vec3::ZERO,
        local: Vec3::ZERO,
        normal: Vec3::Y,
        distance: 0.0,
        button: None,
        modifiers: Modifiers::default(),
        stopped: false,
    }
}

impl Shared {
    fn find(&self, event: &Event) -> Option<(Vec<Listener>, Hit)> {
        let mut tree = self.tree.borrow_mut();
        if !tree.listens() {
            return None;
        }
        let camera = tree.camera();
        let (id, mut hit) = tree.pick(camera, event.local_position(), event.size())?;
        (hit.button, hit.modifiers) = (event.button(), event.modifiers());
        Some((tree.listeners(id), hit))
    }

    /// The pointer is somewhere on the picture: nodes hear that it came, went or moved.
    fn hover(&self, found: Option<(Vec<Listener>, Hit)>, moved: bool) {
        let (now, mut hit) = found.unwrap_or_else(|| (Vec::new(), nowhere()));
        let old = self.hovered.replace(now.clone());
        let within = |list: &[Listener], one: &Listener| list.iter().any(|l| l.is(one));
        for left in old.iter().filter(|l| !within(&now, l)) {
            left.call(Kind::Leave, &mut nowhere());
        }
        for entered in now.iter().rev().filter(|l| !within(&old, l)) {
            entered.call(Kind::Enter, &mut hit);
        }
        if moved {
            bubble(Kind::Move, &now, &mut hit);
        }
        let cursor = now.iter().find_map(|l| l.handlers.cursor);
        if mara_reactive::untrack(|| self.cursor.get()) != cursor {
            self.cursor.set(cursor);
        }
    }

    pub fn pointer_moved(&self, event: &Event) {
        self.hover(self.find(event), true);
    }

    pub fn pointer_left(&self) {
        self.hover(None, false);
    }

    pub fn pointer_down(&self, event: &Event) {
        let found = self.find(event);
        let pressed = found.as_ref().map(|(listeners, _)| listeners.clone());
        self.pressed.replace(pressed.unwrap_or_default());
        if let Some((listeners, mut hit)) = found {
            bubble(Kind::Down, &listeners, &mut hit);
        }
    }

    pub fn pointer_up(&self, event: &Event) {
        if let Some((listeners, mut hit)) = self.find(event) {
            bubble(Kind::Up, &listeners, &mut hit);
        }
    }

    pub fn clicked(&self, event: &Event) {
        let pressed = self.pressed.take();
        if let Some((mut listeners, mut hit)) = self.find(event) {
            // As with elements: what was pressed and released on the same thing is clicked.
            listeners.retain(|l| pressed.iter().any(|p| p.is(l)));
            bubble(Kind::Click, &listeners, &mut hit);
        }
    }
}

fn bubble(kind: Kind, listeners: &[Listener], hit: &mut Hit) {
    for listener in listeners {
        listener.call(kind, hit);
        if hit.stopped {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size::new(200.0, 100.0);

    fn front() -> Camera {
        Camera::new((0.0, 0.0, 10.0), Vec3::ZERO).flat(4.0)
    }

    fn pick(tree: &mut Tree, camera: Camera, x: f32, y: f32) -> Option<(Id, Hit)> {
        tree.pick(camera, Point::new(x, y), SIZE)
    }

    #[test]
    fn the_nearest_of_turned_and_stretched_nodes_is_hit_where_it_shows() {
        let mut tree = Tree::new();
        let far = tree.insert(None, Some(Mesh::cube(2.0)), true);
        tree.set_at(far, Vec3::new(0.0, 0.0, -3.0));
        let group = tree.insert(None, None, true);
        tree.set_turn(group, crate::Turn::y(90.0));
        // Along z after the turn, in front of the other.
        let near = tree.insert(Some(group), Some(Mesh::cube(1.0)), true);
        tree.set_size(near, Vec3::new(4.0, 1.0, 1.0));

        let (id, hit) = pick(&mut tree, front(), 100.0, 50.0).expect("something");
        assert_eq!(id, near);
        assert!(
            (hit.at - Vec3::new(0.0, 0.0, 2.0)).length() < 1e-4,
            "{hit:?}"
        );
        assert!((hit.distance - 8.0).abs() < 1e-4);
        assert!((hit.normal - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-4);
        // 25 pixels are 1 in the scene.
        let (id, hit) = pick(&mut tree, front(), 100.0 + 20.0, 50.0).expect("something");
        assert_eq!((id, hit.at.z.round()), (far, -2.0));
        assert!(pick(&mut tree, front(), 130.0, 50.0).is_none());
        tree.set_shown(group, false);
        assert_eq!(
            pick(&mut tree, front(), 100.0, 50.0)
                .expect("the far one")
                .0,
            far
        );
    }

    #[test]
    fn what_the_camera_leaves_out_is_not_hit() {
        let mut tree = Tree::new();
        let near = tree.insert(None, Some(Mesh::cube(1.0)), true);
        tree.set_at(near, Vec3::new(0.0, 0.0, 5.0));
        let far = tree.insert(None, Some(Mesh::cube(1.0)), true);
        for (from, to, want) in [
            (0.1, 100.0, Some((near, 4.5))),
            (6.0, 100.0, Some((far, 9.5))),
            (6.0, 9.0, None),
        ] {
            let hit = pick(&mut tree, front().range(from, to), 100.0, 50.0);
            let hit = hit.map(|(id, hit)| (id, (hit.distance * 100.0).round() / 100.0));
            assert_eq!(hit, want);
        }
    }

    #[test]
    fn a_ball_is_round_and_perspective_counts() {
        let mut tree = Tree::new();
        let ball = tree.insert(None, Some(Mesh::ball(1.0)), true);
        let camera = Camera::new((0.0, 0.0, 5.0), Vec3::ZERO).angle(90.0);
        // At this distance its rim is at 1 / sqrt(24) of half the height.
        let rim = 50.0 / 24.0_f32.sqrt();
        for angle in 0..8 {
            let (sin, cos) = (angle as f32 * 0.7).sin_cos();
            let mut at = |r: f32| pick(&mut tree, camera, 100.0 + cos * r, 50.0 + sin * r);
            assert_eq!(at(rim - 0.3).map(|f| f.0), Some(ball));
            assert!(at(rim + 0.1).is_none());
        }
    }

    #[test]
    fn a_plane_is_hit_from_behind_only_if_it_shows_there() {
        let mut tree = Tree::new();
        let plane = tree.insert(None, Some(Mesh::plane(2.0, 2.0)), true);
        let below = Camera::new((0.0, -5.0, 0.0), Vec3::ZERO).flat(4.0);
        assert!(pick(&mut tree, below, 100.0, 50.0).is_none());
        tree.set_material(plane, crate::Material::default().two_sided());
        let (_, hit) = pick(&mut tree, below, 100.0, 50.0).expect("the back");
        assert!(hit.normal.y < -0.99);
    }
}
