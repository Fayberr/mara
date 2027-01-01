//! Nodes that come from model files: their shaders, and meshes that bones bend.

use crate::gltf::FileNode;
use crate::math::{Around, Mat4, Placed, Vec3};
use crate::mesh::{Mesh, RICH, SKINNED};
use crate::tree::{Id, Item, ROWS, Tree};
use mara_scene::SpaceShader;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

/// Bones of one scene, each three rows of four numbers. As in `shaders/skinned.wgsl`.
const MOST: usize = 1280;
/// Numbers of `Shared` in `shaders/shared.wgsl`.
const SHARED: usize = 120;

/// The shader of files, for meshes that are still or bend, and surfaces that are whole or cut.
macro_rules! rich {
    ($close:expr, $corner:expr, $end:expr, $vertex:expr) => {
        LazyLock::new(|| {
            Arc::new(SpaceShader {
                wgsl: concat!(
                    include_str!("shaders/shared.wgsl"),
                    $close,
                    include_str!("shaders/light.wgsl"),
                    include_str!($corner),
                    include_str!("shaders/rich.wgsl"),
                    include_str!($end)
                )
                .into(),
                vertex: $vertex,
                instance: ROWS,
            })
        })
    };
}

const PLACES: &[u8] = &[3, 3, 2, 4, 4];
const BENT: &[u8] = &[3, 3, 2, 4, 4, 4, 4];
/// Ends `Shared` with the places of the bones: three rows each.
macro_rules! bones {
    () => {
        "    bones: array<vec4<f32>, 3840>,\n}\n"
    };
}

static STILL: [LazyLock<Arc<SpaceShader>>; 2] = [
    rich!("}\n", "shaders/still.wgsl", "shaders/solid.wgsl", PLACES),
    rich!("}\n", "shaders/still.wgsl", "shaders/cut.wgsl", PLACES),
];
static BENDING: [LazyLock<Arc<SpaceShader>>; 2] = [
    rich!(bones!(), "shaders/skinned.wgsl", "shaders/solid.wgsl", BENT),
    rich!(bones!(), "shaders/skinned.wgsl", "shaders/cut.wgsl", BENT),
];

/// The shader an item from a file needs. `None` if the usual one does.
pub(crate) fn shader(item: &Item) -> Option<Arc<SpaceShader>> {
    let cut = usize::from(item.material.look.cut.is_some());
    match item.mesh.as_ref()?.data.stride() {
        RICH => Some(Arc::clone(&STILL[cut])),
        SKINNED => Some(Arc::clone(&BENDING[cut])),
        _ => None,
    }
}

/// The nodes that are bones, and what brings a mesh to each.
#[derive(Debug)]
pub(crate) struct Bones(pub Vec<(Id, Placed)>);

/// A mesh that bones bend.
#[derive(Debug)]
pub(crate) struct Bent {
    bones: Rc<Bones>,
    /// A box around what each bone moves.
    parts: Arc<[(u32, Around)]>,
    /// Where its bones start among those of the scene.
    pub first: usize,
}

/// All bones the scene shows now.
#[derive(Debug, Default)]
pub(crate) struct Skins {
    shown: Vec<Rc<Bones>>,
    told: bool,
}

impl Item {
    /// Whether there is room for its bones, if it has any.
    pub(crate) fn has_bones(&self) -> bool {
        self.bent.as_ref().is_none_or(|bent| bent.first < MOST)
    }
}

impl Tree {
    /// A node as the file places it.
    pub fn insert_file_node(&mut self, parent: Id, node: &FileNode) -> Id {
        let id = self.insert(Some(parent), None, true);
        self.set_at(id, node.at);
        self.set_turn(id, node.turn);
        self.set_size(id, node.size);
        self.set_fixed(id, node.fixed);
        id
    }

    pub fn set_bones(&mut self, id: Id, bones: Rc<Bones>, parts: Arc<[(u32, Around)]>) {
        self.set_bent(
            id,
            Bent {
                bones,
                parts,
                first: 0,
            },
        );
    }

    /// Gives the bones of everything visible a place among the numbers of the scene, as long as
    /// there is room.
    pub(crate) fn gather_bones(&mut self) {
        let mut shown: Vec<(Rc<Bones>, usize)> = Vec::new();
        let mut count = 0;
        let mut hidden = false;
        for item in self.items_mut().filter(|i| i.visible) {
            let Some(bent) = &mut item.bent else {
                continue;
            };
            let known = shown.iter().find(|(b, _)| Rc::ptr_eq(b, &bent.bones));
            bent.first = match known {
                Some((_, first)) => *first,
                None if count + bent.bones.0.len() > MOST => {
                    hidden = true;
                    MOST
                }
                None => {
                    let first = count;
                    count += bent.bones.0.len();
                    shown.push((Rc::clone(&bent.bones), first));
                    first
                }
            };
        }
        self.skins.shown = shown.into_iter().map(|(bones, _)| bones).collect();
        if hidden && !std::mem::replace(&mut self.skins.told, true) {
            eprintln!(
                "mara: a 3D scene shows models with more than {MOST} bones together. Those \
                 beyond that are left out."
            );
        }
    }

    fn bone(&self, (node, back): &(Id, Placed)) -> Placed {
        self.item(*node)
            .map_or(Placed::HERE, |node| node.world.then(back))
    }

    /// Writes the places of all bones after the numbers of `Shared`.
    pub(crate) fn add_bones(&self, out: &mut Vec<f32>) {
        for bone in self.skins.shown.iter().flat_map(|bones| &bones.0) {
            let Placed { x, y, z, at } = self.bone(bone);
            out.extend([x.x, y.x, z.x, at.x]);
            out.extend([x.y, y.y, z.y, at.y]);
            out.extend([x.z, y.z, z.z, at.z]);
        }
    }

    /// What the shaders need for the map of the sun: its view, and the bones where they expect
    /// them.
    pub(crate) fn map_numbers(&self, view: &Mat4) -> Arc<[f32]> {
        let mut out: Vec<f32> = view.numbers().collect();
        if !self.skins.shown.is_empty() {
            out.resize(SHARED, 0.0);
            self.add_bones(&mut out);
        }
        out.into()
    }

    /// The box around a mesh as its bones bend it.
    pub(crate) fn around_bent(&self, item: &Item) -> Option<Around> {
        let bent = item.bent.as_ref()?;
        let mut around = Around::NOTHING;
        for (index, part) in bent.parts.iter() {
            if let Some(bone) = bent.bones.0.get(*index as usize) {
                around.join(&part.placed(&self.bone(bone)));
            }
        }
        Some(around)
    }

    /// The mesh of an item as its bones bend it, in the scene. `None` if it has no bones.
    pub(crate) fn bent(&self, item: &Item) -> Option<Mesh> {
        let bent = item.bent.as_ref()?;
        let mesh = item.mesh.as_ref()?;
        let bones: Vec<Placed> = bent.bones.0.iter().map(|b| self.bone(b)).collect();
        let (rows, _) = mesh.data.vertices().as_chunks::<SKINNED>();
        let mut numbers = Vec::with_capacity(rows.len() * 3);
        for v in rows {
            let at = Vec3::new(v[0], v[1], v[2]);
            let mut out = Vec3::ZERO;
            for (joint, weight) in v[16..20].iter().zip(&v[20..24]) {
                if let Some(bone) = bones.get(*joint as usize).filter(|_| *weight > 0.0) {
                    out = out + bone.point(at) * *weight;
                }
            }
            numbers.extend(out.array());
        }
        Mesh::from_numbers(3, numbers, mesh.data.indices()).ok()
    }
}
