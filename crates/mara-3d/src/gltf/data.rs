//! A model as it is kept: everything a scene needs, shared by all who show it.

use super::clip::Clip;
use super::shape::Keys;
use crate::camera::Camera;
use crate::light::Light;
use crate::material::Material;
use crate::math::{Around, Placed, Turn, Vec3};
use crate::mesh::Mesh;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Data {
    /// Outer ones before what is in them.
    pub nodes: Vec<FileNode>,
    pub cameras: Vec<(Arc<str>, Camera)>,
    pub lights: Vec<Light>,
    pub clips: Vec<Clip>,
    pub around: Around,
    /// What looks different from what the file asks for.
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct FileNode {
    pub name: Option<Arc<str>>,
    pub parent: Option<usize>,
    pub at: Vec3,
    pub turn: Turn,
    pub size: Vec3,
    /// A matrix, which can be more than place, turn and size together.
    pub fixed: Option<Placed>,
    pub shapes: Vec<Shape>,
    /// How much of each shape key shows at rest.
    pub weights: Arc<[f32]>,
}

impl FileNode {
    pub fn local(&self) -> Placed {
        self.fixed
            .unwrap_or_else(|| Placed::new(self.at, self.turn, self.size))
    }
}

/// A mesh with its surface.
#[derive(Clone, Debug)]
pub(crate) struct Shape {
    pub mesh: Mesh,
    pub material: Material,
    /// The name of the material.
    pub surface: Option<Arc<str>>,
    pub skin: Option<Arc<Skin>>,
    /// The bones that bend it, and a box around what each of them moves.
    pub bones: Arc<[(u32, Around)]>,
    pub keys: Option<Arc<Keys>>,
}

/// Bones: which node each one is, and what brings the mesh to it.
#[derive(Debug)]
pub(crate) struct Skin {
    pub bones: Vec<(usize, Placed)>,
}
