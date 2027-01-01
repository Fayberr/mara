//! 3D scenes as elements of Mara.
//!
//! [`scene3d`] is an element like any other. What stands in it are [`node`]s with a [`Mesh`] and
//! a [`Material`], seen by a [`Camera`] and lit by [`Light`]s. Signals move all of it.
//!
//! It needs a window that the graphics card paints, so an app enables the features `gpu` and
//! `3d` of `mara` and finds this crate as `mara::space`.
//!
//! The renderer knows nothing about nodes: a scene becomes a [`mara_scene::Space`], which an app
//! with its own shaders can write itself.

mod camera;
mod element;
#[cfg(feature = "gltf")]
mod gltf;
mod light;
mod material;
mod math;
mod mesh;
mod node;
mod orbit;
mod pick;
mod pin;
#[cfg(feature = "gltf")]
mod skin;
mod tree;

pub use camera::{Camera, View};
pub use element::{Scene3d, scene3d};
#[cfg(feature = "gltf")]
pub use gltf::{
    ModelError, ModelExt, ModelFile, ModelInput, ModelLoad, ModelSource, ModelState, Play, model,
};
pub use light::Light;
pub use mara_scene::SpaceMeshError as MeshError;
pub use material::Material;
pub use math::{Turn, Vec3};
pub use mesh::{Mesh, Vertex};
pub use node::{Node, group, node};
pub use orbit::Orbit;
pub use pick::Hit;
pub use pin::{Pin, PinTo, Spot, pin};
