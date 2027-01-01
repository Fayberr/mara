//! Models from glTF 2.0 files (feature `gltf`).
//!
//! `buffers` and `json` take a file apart without trusting it, `shape` and `pictures` make of it
//! what a scene draws, `read` puts it together, `load` does so beside the window, and `mount`
//! stands a model in a scene. `clip` holds the movements of a file and `play` shows them.

mod buffers;
mod clip;
mod data;
mod error;
mod json;
mod load;
mod mount;
mod pictures;
mod play;
mod read;
mod shape;

pub(crate) use data::FileNode;
pub use error::ModelError;
pub use load::{ModelExt, ModelFile, ModelLoad, ModelSource, ModelState};
pub(crate) use mount::{Model, Whole};
pub use mount::{ModelInput, model};
pub use play::Play;
