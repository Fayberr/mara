//! The retained scene: nodes in a tree, and the picture made of them for the renderer.

use crate::camera::{Camera, View};
use crate::light::{Kind, Light};
use crate::material::Material;
use crate::math::{Around, Mat4, Placed, Turn, Vec3};
use crate::mesh::Mesh;
use crate::pick::Handlers;
use mara_scene::{Image, Space, SpaceDepth, SpaceDraw, SpaceId, SpaceShader};
use mara_types::Color;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

/// Numbers of one instance: three rows of its place, color, surface and glow.
pub(crate) const INSTANCE: usize = 24;
/// Point lights the shader has room for.
const POINTS: usize = 8;

pub(crate) const ROWS: &[u8] = &[4, 4, 4, 4, 4, 4];

static SHADER: LazyLock<Arc<SpaceShader>> = LazyLock::new(|| {
    Arc::new(SpaceShader {
        wgsl: concat!(
            include_str!("shaders/shared.wgsl"),
            "}\n",
            include_str!("shaders/light.wgsl"),
            include_str!("shaders/scene.wgsl")
        )
        .into(),
        vertex: &[3, 3, 2],
        instance: ROWS,
    })
});

pub(crate) type Id = usize;

pub(crate) struct Item {
    pub parent: Option<Id>,
    children: Vec<Id>,
    at: Vec3,
    turn: Turn,
    size: Vec3,
    /// A matrix instead of place, turn and size.
    fixed: Option<Placed>,
    shown: bool,
    pub mesh: Option<Mesh>,
    pub material: Material,
    #[cfg(feature = "gltf")]
    pub bent: Option<crate::skin::Bent>,
    /// Goes before the color of the material.
    paint: Option<Color>,
    pub shadow: bool,
    pub handlers: Option<Rc<Handlers>>,
    /// Where it is in the scene, and whether it and all around it are shown.
    pub world: Placed,
    pub visible: bool,
    /// Its place, or that of something around it, changed since `world` was worked out.
    moved: bool,
    /// Its numbers changed.
    touched: bool,
    slot: Option<usize>,
}

/// Instances next to each other that one draw covers.
struct Batch {
    item: Id,
    count: u32,
}

pub(crate) struct Tree {
    items: Vec<Option<Item>>,
    free: Vec<Id>,
    roots: Vec<Id>,
    camera: Camera,
    lights: Vec<Option<Light>>,
    id: SpaceId,
    revision: u64,
    changed: bool,
    /// Which node has which slot, and which share a draw, has to be worked out again.
    regroup: bool,
    numbers: Vec<f32>,
    solid: Vec<Batch>,
    glass: Vec<Id>,
    last: Option<Arc<Space>>,
    #[cfg(feature = "gltf")]
    pub skins: crate::skin::Skins,
}

/// What nodes must share to be drawn together.
fn kind(item: &Item) -> impl Ord + use<> {
    let image = |i: &Image| (i.id.0, i.revision, i.size);
    #[cfg(feature = "gltf")]
    let look = {
        let look = &item.material.look;
        (
            look.relief.as_ref().map(image),
            look.lamps.as_ref().map(image),
            look.cut.is_some(),
        )
    };
    #[cfg(not(feature = "gltf"))]
    let look = ();
    (
        look,
        !item.shadow,
        item.mesh.as_ref().map(|m| m.data.id()),
        item.material.picture.as_ref().map(image),
        both_sides(item),
    )
}

/// A mirrored node shows the backs of its triangles.
pub(crate) fn both_sides(item: &Item) -> bool {
    let Placed { x, y, z, .. } = item.world;
    item.material.two_sided || x.dot(y.cross(z)) < 0.0
}

impl Tree {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            free: Vec::new(),
            roots: Vec::new(),
            camera: Camera::default(),
            lights: Vec::new(),
            id: SpaceId::unique(),
            revision: 0,
            changed: true,
            regroup: true,
            numbers: Vec::new(),
            solid: Vec::new(),
            glass: Vec::new(),
            last: None,
            #[cfg(feature = "gltf")]
            skins: crate::skin::Skins::default(),
        }
    }

    pub fn insert(&mut self, parent: Option<Id>, mesh: Option<Mesh>, shadow: bool) -> Id {
        let item = Item {
            parent,
            children: Vec::new(),
            at: Vec3::ZERO,
            turn: Turn::NONE,
            size: Vec3::ONE,
            fixed: None,
            shown: true,
            mesh,
            material: Material::default(),
            paint: None,
            #[cfg(feature = "gltf")]
            bent: None,
            shadow,
            handlers: None,
            world: Placed::HERE,
            visible: true,
            moved: true,
            touched: true,
            slot: None,
        };
        let id = self.free.pop().unwrap_or_else(|| {
            self.items.push(None);
            self.items.len() - 1
        });
        self.items[id] = Some(item);
        match parent.and_then(|p| self.items[p].as_mut()) {
            Some(parent) => parent.children.push(id),
            None => self.roots.push(id),
        }
        (self.changed, self.regroup) = (true, true);
        id
    }

    /// Takes a node and everything in it out.
    pub fn remove(&mut self, id: Id) {
        let Some(item) = self.items.get_mut(id).and_then(Option::take) else {
            return;
        };
        let siblings = match item.parent.and_then(|p| self.items[p].as_mut()) {
            Some(parent) => &mut parent.children,
            None => &mut self.roots,
        };
        siblings.retain(|&other| other != id);
        for child in item.children {
            self.remove(child);
        }
        self.free.push(id);
        (self.changed, self.regroup) = (true, true);
    }

    pub fn item(&self, id: Id) -> Option<&Item> {
        self.items.get(id)?.as_ref()
    }

    #[cfg(feature = "gltf")]
    pub fn items_mut(&mut self) -> impl Iterator<Item = &mut Item> {
        self.items.iter_mut().flatten()
    }

    /// Every node that is there.
    pub fn items(&self) -> impl Iterator<Item = (Id, &Item)> {
        let some = |(id, item): (Id, &'_ Option<Item>)| item.is_some().then_some(id);
        let ids = self.items.iter().enumerate().filter_map(some);
        ids.filter_map(|id| Some((id, self.item(id)?)))
    }

    pub fn listen(&mut self, id: Id, handlers: Handlers) {
        if let Some(item) = self.items.get_mut(id).and_then(Option::as_mut) {
            item.handlers = (!handlers.is_empty()).then(|| Rc::new(handlers));
        }
    }

    /// Whether any node wants to hear of the pointer.
    pub fn listens(&self) -> bool {
        self.items().any(|(_, item)| item.handlers.is_some())
    }

    /// Writes a value of a node and says whether that changed anything.
    fn set<T: PartialEq>(
        &mut self,
        id: Id,
        value: T,
        field: impl FnOnce(&mut Item) -> &mut T,
    ) -> Option<&mut Item> {
        let item = self.items.get_mut(id)?.as_mut()?;
        let old = field(item);
        if *old == value {
            return None;
        }
        *old = value;
        self.changed = true;
        Some(item)
    }

    pub fn set_at(&mut self, id: Id, at: Vec3) -> bool {
        let item = self.set(id, at, |i| &mut i.at);
        item.map(|i| i.moved = true).is_some()
    }

    pub fn set_turn(&mut self, id: Id, turn: Turn) -> bool {
        let item = self.set(id, turn, |i| &mut i.turn);
        item.map(|i| i.moved = true).is_some()
    }

    pub fn set_size(&mut self, id: Id, size: Vec3) -> bool {
        let item = self.set(id, size, |i| &mut i.size);
        item.map(|i| i.moved = true).is_some()
    }

    #[cfg(feature = "gltf")]
    pub fn set_fixed(&mut self, id: Id, fixed: Option<Placed>) -> bool {
        let item = self.set(id, fixed, |i| &mut i.fixed);
        item.map(|i| i.moved = true).is_some()
    }

    #[cfg(feature = "gltf")]
    pub fn set_bent(&mut self, id: Id, bent: crate::skin::Bent) {
        if let Some(item) = self.items.get_mut(id).and_then(Option::as_mut) {
            item.bent = Some(bent);
            (self.changed, self.regroup) = (true, true);
        }
    }

    /// Another form of the same surface.
    #[cfg(feature = "gltf")]
    pub fn set_mesh(&mut self, id: Id, mesh: Mesh) -> bool {
        let changed = self.set(id, Some(mesh), |i| &mut i.mesh).is_some();
        self.regroup |= changed;
        changed
    }

    pub fn set_shown(&mut self, id: Id, shown: bool) -> bool {
        let item = self.set(id, shown, |i| &mut i.shown);
        item.map(|i| i.moved = true).is_some()
    }

    /// A color instead of that of the material.
    pub fn set_paint(&mut self, id: Id, color: Option<Color>) -> bool {
        let Some(item) = self.items.get_mut(id).and_then(Option::as_mut) else {
            return false;
        };
        item.paint = color;
        let material = item.material.clone();
        self.set_material(id, material)
    }

    pub fn set_material(&mut self, id: Id, mut material: Material) -> bool {
        let Some(item) = self.item(id) else {
            return false;
        };
        if let Some(paint) = item.paint {
            material.color = paint;
        }
        let old = &item.material;
        let other = old.picture != material.picture
            || old.see_through() != material.see_through()
            || old.two_sided != material.two_sided;
        #[cfg(feature = "gltf")]
        let other = other || old.look != material.look;
        let changed = self.set(id, material, |i| &mut i.material);
        let changed = changed.map(|i| i.touched = true).is_some();
        self.regroup |= changed && other;
        changed
    }

    pub fn set_camera(&mut self, camera: Camera) -> bool {
        let new = self.camera != camera;
        self.camera = camera;
        self.changed |= new;
        new
    }

    pub fn id(&self) -> SpaceId {
        self.id
    }

    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Makes room for a light and returns its number.
    pub fn add_light(&mut self) -> usize {
        self.lights.push(None);
        self.lights.len() - 1
    }

    pub fn set_light(&mut self, index: usize, light: Light) -> bool {
        let new = self.lights[index] != Some(light);
        self.lights[index] = Some(light);
        self.changed |= new;
        new
    }

    /// Works out where everything is that moved, or that something moved around.
    pub fn place(&mut self) {
        let mut todo: Vec<(Id, Placed, bool, bool)> = self
            .roots
            .iter()
            .map(|&id| (id, Placed::HERE, true, false))
            .collect();
        while let Some((id, outer, visible, moved)) = todo.pop() {
            let Some(item) = self.items[id].as_mut() else {
                continue;
            };
            let moved = moved || std::mem::take(&mut item.moved);
            item.moved = false;
            if moved {
                let both = both_sides(item);
                let local = Placed::new(item.at, item.turn, item.size);
                item.world = outer.then(&item.fixed.unwrap_or(local));
                item.touched = true;
                let visible = visible && item.shown;
                self.regroup |= visible != item.visible || both != both_sides(item);
                item.visible = visible;
            }
            let (world, visible) = (item.world, item.visible);
            todo.extend(item.children.iter().map(|&c| (c, world, visible, moved)));
        }
    }

    /// Gives every shown node a place in the numbers, so that equal kinds stand together.
    fn group(&mut self) {
        for item in self.items.iter_mut().flatten() {
            item.slot = None;
            item.touched = true;
        }
        #[cfg(feature = "gltf")]
        self.gather_bones();
        let shown = self.items().filter(|(_, i)| i.visible && i.mesh.is_some());
        #[cfg(feature = "gltf")]
        let shown = shown.filter(|(_, i)| i.has_bones());
        let (glass, mut solid): (Vec<_>, Vec<_>) = shown
            .map(|(id, _)| id)
            .partition(|&id| self.item(id).is_some_and(|i| i.material.see_through()));
        solid.sort_by_cached_key(|&id| self.item(id).map(kind));
        self.solid.clear();
        for (index, &id) in solid.iter().enumerate() {
            let same = index > 0 && {
                let [a, b] = [solid[index - 1], id].map(|id| self.item(id).map(kind));
                a == b
            };
            match self.solid.last_mut() {
                Some(batch) if same => batch.count += 1,
                _ => self.solid.push(Batch { item: id, count: 1 }),
            }
        }
        self.numbers.clear();
        self.numbers
            .resize((solid.len() + glass.len()) * INSTANCE, 0.0);
        for (slot, &id) in solid.iter().chain(&glass).enumerate() {
            if let Some(item) = self.items[id].as_mut() {
                item.slot = Some(slot);
            }
        }
        self.glass = glass;
        self.regroup = false;
    }

    fn write(&mut self) {
        for item in self.items.iter_mut().flatten() {
            if !std::mem::take(&mut item.touched) {
                continue;
            }
            let Some(slot) = item.slot else {
                continue;
            };
            let Placed { x, y, z, at } = item.world;
            let rows = [
                x.x, y.x, z.x, at.x, x.y, y.y, z.y, at.y, x.z, y.z, z.z, at.z,
            ];
            let out = &mut self.numbers[slot * INSTANCE..][..INSTANCE];
            out[..12].copy_from_slice(&rows);
            out[12..].copy_from_slice(&item.material.numbers());
            #[cfg(feature = "gltf")]
            if let Some(bent) = &item.bent {
                out[INSTANCE - 1] = bent.first as f32;
            }
        }
    }

    fn draw(&self, id: Id, count: u32) -> Option<SpaceDraw> {
        let item = self.item(id)?;
        Some(SpaceDraw {
            shader: shader(item),
            mesh: Arc::clone(&item.mesh.as_ref()?.data),
            images: images(item),
            first: (item.slot? * INSTANCE) as u32,
            count,
            see_through: item.material.see_through(),
            two_sided: both_sides(item),
        })
    }

    /// The picture for an element of `size` device pixels: the last one if nothing changed.
    pub fn picture(&mut self, size: (u32, u32)) -> Arc<Space> {
        if let Some(last) = &self.last
            && !self.changed
            && last.size == size
        {
            return Arc::clone(last);
        }
        self.place();
        if self.regroup {
            self.group();
        }
        self.write();

        let aspect = size.0 as f32 / size.1.max(1) as f32;
        let mut draws: Vec<SpaceDraw> = self
            .solid
            .iter()
            .filter_map(|batch| self.draw(batch.item, batch.count))
            .collect();
        // Farthest first. Equally far ones keep their order.
        let camera = self.camera;
        let ahead = (camera.target - camera.at).unit_or(Vec3::new(0.0, 0.0, -1.0));
        let distance = |id: &Id| {
            let middle = self.item(*id).map_or(Vec3::ZERO, |item| {
                let around = self.around(item);
                if around.is_empty() {
                    item.world.at
                } else {
                    around.middle()
                }
            });
            match camera.view {
                View::Deep(_) => (middle - camera.at).length(),
                View::Flat(_) => (middle - camera.at).dot(ahead),
            }
        };
        let mut glass: Vec<(f32, Id)> = self.glass.iter().map(|id| (distance(id), *id)).collect();
        glass.sort_by(|a, b| b.0.total_cmp(&a.0));
        draws.extend(glass.iter().filter_map(|&(_, id)| self.draw(id, 1)));

        let lit = self.lights.iter().flatten().copied().collect::<Vec<_>>();
        let lit = if self.lights.is_empty() {
            Light::usual()
        } else {
            lit
        };
        let (globals, depth) = self.shared(&lit, aspect, size);
        self.revision += 1;
        let space = Arc::new(Space {
            id: self.id,
            revision: self.revision,
            size,
            clear: Color::TRANSPARENT,
            globals,
            instances: self.numbers.as_slice().into(),
            depth,
            draws,
        });
        self.changed = false;
        self.last = Some(Arc::clone(&space));
        space
    }

    /// The numbers all draws share, as `Shared` in `scene.wgsl`, and the map for the shadow.
    fn shared(
        &self,
        lights: &[Light],
        aspect: f32,
        size: (u32, u32),
    ) -> (Arc<[f32]>, Option<SpaceDepth>) {
        let camera = self.camera;
        let eye = match camera.view {
            View::Deep(_) => (camera.at, 1.0),
            View::Flat(_) => {
                let back = (camera.at - camera.target).unit_or(Vec3::new(0.0, 0.0, 1.0));
                (back, 0.0)
            }
        };
        let [mut sky, mut ground, mut sun_light] = [[0.0; 3]; 3];
        let mut toward = Vec3::Y;
        let mut softness = None;
        let mut points = Vec::new();
        for light in lights {
            match light.kind {
                Kind::Sun { along, shadow } => {
                    toward = (-along).unit_or(Vec3::Y);
                    sun_light = light.amount();
                    softness = shadow;
                }
                Kind::Around { ground: below } => {
                    sky = light.amount();
                    ground = light.ground(below);
                }
                Kind::Point { at, reach } if points.len() < POINTS * 8 => {
                    let [r, g, b] = light.amount();
                    points.extend([at.x, at.y, at.z, reach, r, g, b, 0.0]);
                }
                Kind::Point { .. } => {}
            }
        }
        let count = (points.len() / 8) as f32;
        points.resize(POINTS * 8, 0.0);

        let (side, spread) = map_size(softness.unwrap_or(0.0), size);
        let depth = softness.and_then(|_| self.sun_map(toward, side));
        let sun_view = depth.as_ref().map_or(Mat4([[0.0; 4]; 4]), |map| {
            // Clip space to the map: x right, y down, from 0 to 1.
            Mat4([
                [0.5, 0.0, 0.0, 0.0],
                [0.0, -0.5, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.5, 0.5, 0.0, 1.0],
            ])
            .then(&map.view)
        });
        let pixel = depth.as_ref().map_or(0.0, |map| map.pixel);
        let vec = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        let rgb = |v: [f32; 3], w: f32| [v[0], v[1], v[2], w];
        let mut out: Vec<f32> = camera.matrix(aspect).numbers().collect();
        out.extend(sun_view.numbers());
        for block in [
            vec(eye.0, eye.1),
            rgb(sky, 0.0),
            rgb(ground, 0.0),
            vec(toward, f32::from(u8::from(depth.is_some()))),
            rgb(sun_light, count),
            [1.0 / side as f32, 1.0 / side as f32, pixel, spread],
        ] {
            out.extend(block);
        }
        out.extend(points);
        #[cfg(feature = "gltf")]
        self.add_bones(&mut out);
        (out.into(), depth.map(|map| map.depth))
    }

    /// The box around what an item shows, in the scene.
    fn around(&self, item: &Item) -> Around {
        #[cfg(feature = "gltf")]
        if let Some(around) = self.around_bent(item) {
            return around;
        }
        let around = item.mesh.as_ref().map_or(Around::NOTHING, |m| m.around);
        around.placed(&item.world)
    }

    /// What the sun sees of everything that throws a shadow.
    fn sun_map(&self, toward: Vec3, side: u32) -> Option<SunMap> {
        let solid: Vec<&Batch> = self
            .solid
            .iter()
            .filter(|b| self.item(b.item).is_some_and(|i| i.shadow))
            .collect();
        let mut around = Around::NOTHING;
        for (_, item) in self.items() {
            if item.slot.is_some() && item.shadow && !item.material.see_through() {
                around.join(&self.around(item));
            }
        }
        if solid.is_empty() || around.is_empty() {
            return None;
        }
        let middle = around.middle();
        let radius = ((around.max - around.min).length() * 0.5).max(1e-4);
        if !radius.is_finite() {
            return None;
        }
        // Room at the edge for the soft part.
        let half = radius * (1.0 + 16.0 / side as f32);
        let from = middle + toward * (radius * 1.01);
        let view =
            Mat4::flat((half, half), 0.0, radius * 2.02).then(&Mat4::view(from, toward, Vec3::Y));
        let draws = solid
            .iter()
            .filter_map(|b| self.draw(b.item, b.count))
            .map(|draw| SpaceDraw {
                images: [None, None, None],
                ..draw
            })
            .collect();
        Some(SunMap {
            view,
            pixel: half * 2.0 / side as f32,
            depth: SpaceDepth {
                size: side,
                #[cfg(not(feature = "gltf"))]
                globals: view.numbers().collect(),
                #[cfg(feature = "gltf")]
                globals: self.map_numbers(&view),
                draws,
            },
        })
    }
}

#[cfg(not(feature = "gltf"))]
fn shader(_: &Item) -> Arc<SpaceShader> {
    Arc::clone(&SHADER)
}

#[cfg(feature = "gltf")]
fn shader(item: &Item) -> Arc<SpaceShader> {
    crate::skin::shader(item).unwrap_or_else(|| Arc::clone(&SHADER))
}

fn images(item: &Item) -> [Option<Image>; 3] {
    let material = &item.material;
    #[cfg(feature = "gltf")]
    let (relief, lamps) = (material.look.relief.clone(), material.look.lamps.clone());
    #[cfg(not(feature = "gltf"))]
    let (relief, lamps) = (None, None);
    [material.picture.clone(), relief, lamps]
}

/// Pixels a side of the shadow's map, and how many of them lie between the seven places it is
/// read at in each direction. A soft shadow needs no fine map.
fn map_size(softness: f32, picture: (u32, u32)) -> (u32, f32) {
    let side = match softness {
        s if s > 0.5 => 512,
        s if s > 0.25 || picture.0.max(picture.1) <= 640 => 1024,
        _ => 2048,
    };
    // At its softest an edge is as wide as a fortieth of everything that throws shadows.
    (side, (softness * 0.025 * side as f32 / 6.0).max(0.35))
}

struct SunMap {
    view: Mat4,
    /// How large one of its pixels is in the scene.
    pixel: f32,
    depth: SpaceDepth,
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (100, 50);

    fn instance(space: &Space, slot: usize) -> &[f32] {
        &space.instances[slot * INSTANCE..][..INSTANCE]
    }

    /// Where the middle of each instance is.
    fn places(space: &Space) -> Vec<[f32; 3]> {
        (0..space.instances.len() / INSTANCE)
            .map(|slot| [3, 7, 11].map(|i| instance(space, slot)[i]))
            .collect()
    }

    #[test]
    fn nothing_changed_is_the_same_picture() {
        let mut tree = Tree::new();
        let id = tree.insert(None, Some(Mesh::cube(1.0)), true);
        let first = tree.picture(SIZE);
        assert!(!tree.set_at(id, Vec3::ZERO), "it is there already");
        assert!(!tree.set_camera(Camera::default()));
        assert!(Arc::ptr_eq(&first, &tree.picture(SIZE)));
        let larger = tree.picture((200, 50));
        assert_eq!(larger.size, (200, 50));
        assert!(larger.revision > first.revision);
    }

    #[test]
    fn moving_a_group_moves_only_what_is_in_it() {
        let mut tree = Tree::new();
        let mesh = Mesh::cube(1.0);
        let group = tree.insert(None, None, true);
        let inside = tree.insert(Some(group), Some(mesh.clone()), true);
        let outside = tree.insert(None, Some(mesh), true);
        tree.set_at(inside, Vec3::new(1.0, 0.0, 0.0));
        tree.set_at(outside, Vec3::new(9.0, 9.0, 9.0));
        let before = tree.picture(SIZE);
        assert_eq!(before.draws.len(), 1, "equal shapes share a draw");
        assert_eq!(before.draws[0].count, 2);

        tree.set_turn(group, Turn::y(90.0));
        let after = tree.picture(SIZE);
        let changed: Vec<usize> = (0..2)
            .filter(|&slot| instance(&before, slot) != instance(&after, slot))
            .collect();
        assert_eq!(changed.len(), 1);
        let [x, y, z] = places(&after)[changed[0]];
        assert!(x.abs() < 1e-6 && y == 0.0 && (z + 1.0).abs() < 1e-6);
        assert!(Arc::ptr_eq(&before.draws[0].mesh, &after.draws[0].mesh));
    }

    #[test]
    fn hidden_and_removed_nodes_take_theirs_along() {
        let mut tree = Tree::new();
        let group = tree.insert(None, None, true);
        for _ in 0..3 {
            tree.insert(Some(group), Some(Mesh::cube(1.0)), true);
        }
        let other = tree.insert(None, Some(Mesh::cube(1.0)), true);
        assert_eq!(tree.picture(SIZE).draws.len(), 4);
        tree.set_shown(group, false);
        assert_eq!(tree.picture(SIZE).draws.len(), 1);
        tree.set_shown(group, true);
        assert_eq!(tree.picture(SIZE).draws.len(), 4);
        tree.remove(group);
        assert_eq!(tree.picture(SIZE).draws.len(), 1);
        tree.remove(other);
        let empty = tree.picture(SIZE);
        assert!(empty.draws.is_empty() && empty.instances.is_empty());
        assert_eq!(tree.items().count(), 0);
    }

    #[test]
    fn see_through_nodes_come_last_and_farthest_first() {
        let mut tree = Tree::new();
        let glass = Material::new(Color::WHITE.with_alpha(0.5));
        let mesh = Mesh::cube(1.0);
        tree.set_camera(Camera::new((0.0, 0.0, 10.0), Vec3::ZERO));
        for z in [3.0, -3.0, 0.0] {
            let id = tree.insert(None, Some(mesh.clone()), true);
            tree.set_at(id, Vec3::new(0.0, 0.0, z));
            tree.set_material(id, glass.clone());
        }
        tree.insert(None, Some(mesh), true);
        let order = |space: &Space| {
            assert!(!space.draws[0].see_through);
            let places = places(space);
            let glass = space.draws[1..].iter();
            glass
                .map(|d| places[d.first as usize / INSTANCE][2])
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&tree.picture(SIZE)), [-3.0, 0.0, 3.0]);
        tree.set_camera(Camera::new((0.0, 0.0, -10.0), Vec3::ZERO).flat(4.0));
        assert_eq!(order(&tree.picture(SIZE)), [3.0, 0.0, -3.0]);
    }

    #[test]
    fn places_that_are_no_numbers_do_no_harm() {
        let mut tree = Tree::new();
        for i in 0..60 {
            let id = tree.insert(None, Some(Mesh::cube(1.0)), true);
            tree.set_material(id, Color::WHITE.with_alpha(0.5).into());
            let z = if i % 3 == 0 { f32::NAN } else { i as f32 };
            tree.set_at(id, Vec3::new(0.0, 0.0, z));
        }
        assert_eq!(tree.picture(SIZE).draws.len(), 60);
    }

    #[test]
    fn a_softer_shadow_is_wider_and_never_read_with_gaps() {
        let width = |soft: f32, picture| {
            let (side, spread) = map_size(soft, picture);
            // Each place blends two pixels, so more than that apart would show steps.
            assert!(spread <= 2.2, "{soft}");
            spread / side as f32
        };
        for picture in [(300, 200), (1920, 1080)] {
            let widths: Vec<f32> = (0..=20).map(|i| width(i as f32 / 20.0, picture)).collect();
            assert!(widths.is_sorted(), "{widths:?}");
        }
    }

    #[test]
    fn a_mirrored_node_shows_its_backs() {
        let mut tree = Tree::new();
        let id = tree.insert(None, Some(Mesh::cube(1.0)), true);
        assert!(!tree.picture(SIZE).draws[0].two_sided);
        tree.set_size(id, Vec3::new(-1.0, 1.0, 1.0));
        assert!(tree.picture(SIZE).draws[0].two_sided);
    }

    #[test]
    fn the_sun_sees_everything_that_throws_a_shadow() {
        let mut tree = Tree::new();
        let light = tree.add_light();
        tree.set_light(light, Light::sun((1.0, -1.0, 0.3)).shadow());
        let floor = tree.insert(None, Some(Mesh::plane(100.0, 100.0)), false);
        for x in [-4.0, 5.0] {
            let id = tree.insert(None, Some(Mesh::ball(1.0)), true);
            tree.set_at(id, Vec3::new(x, 1.0, 0.0));
        }
        let space = tree.picture(SIZE);
        let map = space.depth.as_ref().expect("a shadow");
        assert_eq!(map.draws.len(), 2, "the floor is left out");
        let m = Mat4(std::array::from_fn(|c| {
            std::array::from_fn(|r| map.globals[c * 4 + r])
        }));
        for p in [[-5.0, 1.0, 0.0], [6.0, 2.0, 0.0], [5.0, 0.0, -1.0]] {
            let [x, y, z, w] = m.apply([p[0], p[1], p[2], 1.0]);
            assert!(w == 1.0 && x.abs() <= 1.0 && y.abs() <= 1.0 && (0.0..=1.0).contains(&z));
        }
        tree.set_light(light, Light::sun((1.0, -1.0, 0.3)));
        assert!(tree.picture(SIZE).depth.is_none());
        assert!(tree.item(floor).is_some());
    }
}
