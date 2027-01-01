//! Loading without holding up the window, and finding what is loaded already.

use super::buffers::{Source, read_file};
use super::data::Data;
use super::error::{ModelError, Result};
use super::read::read;
use crate::camera::Camera;
use crate::light::Light;
use crate::math::Vec3;
use mara_reactive::{Scope, Signal, untrack};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::SystemTime;

/// Where a model comes from: a path, bytes, or what `include_bytes!` gives.
#[derive(Clone, Debug)]
pub struct ModelSource(From_);

#[derive(Clone, Debug)]
enum From_ {
    Path(PathBuf),
    Bytes(Arc<[u8]>),
    Built(&'static [u8]),
}

impl From<&str> for ModelSource {
    fn from(path: &str) -> Self {
        Self(From_::Path(path.into()))
    }
}

impl From<String> for ModelSource {
    fn from(path: String) -> Self {
        Self(From_::Path(path.into()))
    }
}

impl From<&Path> for ModelSource {
    fn from(path: &Path) -> Self {
        Self(From_::Path(path.into()))
    }
}

impl From<PathBuf> for ModelSource {
    fn from(path: PathBuf) -> Self {
        Self(From_::Path(path))
    }
}

impl From<Vec<u8>> for ModelSource {
    fn from(bytes: Vec<u8>) -> Self {
        Self(From_::Bytes(bytes.into()))
    }
}

impl From<Arc<[u8]>> for ModelSource {
    fn from(bytes: Arc<[u8]>) -> Self {
        Self(From_::Bytes(bytes))
    }
}

impl From<&'static [u8]> for ModelSource {
    fn from(bytes: &'static [u8]) -> Self {
        Self(From_::Built(bytes))
    }
}

impl<const N: usize> From<&'static [u8; N]> for ModelSource {
    fn from(bytes: &'static [u8; N]) -> Self {
        Self(From_::Built(bytes))
    }
}

/// A model that is read: triangles, surfaces, pictures, cameras and movements. Clones are the
/// same model, and the same file opened again while one is alive is the same too.
///
/// ```no_run
/// use mara_3d::{Camera, ModelFile};
///
/// // Waits until it is read. In a view use `load_model`, which does not.
/// let robot = ModelFile::open("robot.glb")?;
/// println!("{:?}", robot.parts().collect::<Vec<_>>());
/// let camera = Camera::default().frame(robot.bounds());
/// # let _ = camera;
/// # Ok::<(), mara_3d::ModelError>(())
/// ```
#[derive(Clone, Debug)]
pub struct ModelFile(pub(crate) Arc<Data>);

/// The same model, not an equal one.
impl PartialEq for ModelFile {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What tells models apart without reading them.
#[derive(Clone, Debug, PartialEq)]
enum Key {
    Path(PathBuf, Option<SystemTime>, u64),
    Bytes(usize, [u64; 2]),
    Built(usize, usize),
}

type Slot = Arc<Mutex<Weak<Data>>>;

static KNOWN: Mutex<Vec<(Key, Slot)>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing is left half done where a reader could have stopped.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The place of a model in the list, which is made if it is not there.
fn slot(source: &From_) -> Slot {
    static HASH: std::sync::LazyLock<[RandomState; 2]> = std::sync::LazyLock::new(Default::default);
    let key = match source {
        From_::Path(path) => {
            let about = std::fs::metadata(path).ok();
            let changed = about.as_ref().and_then(|a| a.modified().ok());
            Key::Path(path.clone(), changed, about.map_or(0, |a| a.len()))
        }
        From_::Bytes(bytes) => Key::Bytes(bytes.len(), [0, 1].map(|i| HASH[i].hash_one(bytes))),
        From_::Built(bytes) => Key::Built(bytes.as_ptr().addr(), bytes.len()),
    };
    let mut known = lock(&KNOWN);
    // Gone models leave; one that somebody is reading right now has a second owner.
    known.retain(|(_, slot)| {
        Arc::strong_count(slot) > 1 || slot.try_lock().is_ok_and(|s| s.strong_count() > 0)
    });
    if let Some((_, slot)) = known.iter().find(|(k, _)| *k == key) {
        return Arc::clone(slot);
    }
    let slot = Slot::default();
    known.push((key, Arc::clone(&slot)));
    slot
}

impl ModelFile {
    /// Reads a `.glb`, or a `.gltf` with the files it names, and waits for it.
    pub fn open(source: impl Into<ModelSource>) -> Result<Self, ModelError> {
        let source = source.into().0;
        let slot = slot(&source);
        // Whoever asks for the same model meanwhile waits here and then finds it.
        let mut slot = lock(&slot);
        if let Some(data) = slot.upgrade() {
            return Ok(Self(data));
        }
        let owned;
        let (bytes, folder): (&[u8], _) = match &source {
            From_::Path(path) => {
                owned = read_file(path)?;
                (&owned, Some(path.parent().unwrap_or(Path::new("")).into()))
            }
            From_::Bytes(bytes) => (bytes, None),
            From_::Built(bytes) => (bytes, None),
        };
        let data = Arc::new(read(&Source::open(bytes, folder)?)?);
        *slot = Arc::downgrade(&data);
        Ok(Self(data))
    }

    /// The names parts can be found by, see [`Node::part`](crate::Node::part).
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.nodes.iter().filter_map(|n| n.name.as_deref())
    }

    /// The names of its surfaces, see [`Node::surface`](crate::Node::surface).
    pub fn surfaces(&self) -> impl Iterator<Item = &str> {
        let shapes = self.0.nodes.iter().flat_map(|n| &n.shapes);
        let mut names: Vec<&str> = shapes.filter_map(|s| s.surface.as_deref()).collect();
        names.sort_unstable();
        names.dedup();
        names.into_iter()
    }

    /// The smallest and the largest corner of the box around it, as it rests.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let around = &self.0.around;
        if around.is_empty() {
            return (Vec3::ZERO, Vec3::ZERO);
        }
        (around.min, around.max)
    }

    pub fn triangles(&self) -> usize {
        let shapes = self.0.nodes.iter().flat_map(|n| &n.shapes);
        shapes.map(|s| s.mesh.triangles()).sum()
    }

    /// The cameras the file brings, with their names. A scene uses one only if it is given it.
    pub fn cameras(&self) -> impl Iterator<Item = (&str, Camera)> {
        self.0
            .cameras
            .iter()
            .map(|(name, camera)| (&**name, *camera))
    }

    /// The suns and point lights the file brings, for a model that stands in the middle.
    pub fn lights(&self) -> impl Iterator<Item = Light> {
        self.0.lights.iter().copied()
    }

    /// What looks different from what the file asks for, in words for its maker.
    pub fn notes(&self) -> &[String] {
        &self.0.notes
    }
}

/// How far a model is.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelState {
    Loading,
    Ready(ModelFile),
    Failed(ModelError),
}

/// A model on its way, made by [`load_model`](ModelExt::load_model). `Copy`, like a signal.
#[derive(Clone, Copy, Debug)]
pub struct ModelLoad(pub(super) Signal<ModelState>);

impl ModelLoad {
    /// Reactive.
    pub fn state(self) -> ModelState {
        self.0.try_get().unwrap_or(ModelState::Loading)
    }

    /// The model once it is there. Reactive.
    pub fn file(self) -> Option<ModelFile> {
        match self.state() {
            ModelState::Ready(file) => Some(file),
            _ => None,
        }
    }
}

/// Loading models; see [`load_model`](Self::load_model).
pub trait ModelExt {
    /// Reads a model in the background.
    ///
    /// ```
    /// use mara_3d::{Camera, ModelExt, ModelState, model, scene3d};
    /// use mara_reactive::Scope;
    /// use mara_ui::prelude::*;
    ///
    /// fn view(cx: Scope) -> Element {
    ///     let robot = cx.load_model("robot.glb");
    ///     let camera = move || match robot.file() {
    ///         Some(file) => Camera::default().frame(file.bounds()),
    ///         None => Camera::default(),
    ///     };
    ///     scene3d()
    ///         .camera_rx(camera)
    ///         .node(model(robot))
    ///         .child(text_rx(move || match robot.state() {
    ///             ModelState::Loading => "Loading".to_owned(),
    ///             ModelState::Ready(_) => String::new(),
    ///             ModelState::Failed(error) => error.to_string(),
    ///         }))
    ///         .size(300.0)
    ///         .into_element()
    /// }
    /// # let ui = Ui::new(view, UiConfig::default());
    /// ```
    fn load_model(self, source: impl Into<ModelSource>) -> ModelLoad;
}

impl ModelExt for Scope {
    fn load_model(self, source: impl Into<ModelSource>) -> ModelLoad {
        let source = source.into();
        // One that is there already shows in the first frame.
        let known = match &source.0 {
            From_::Bytes(_) => None,
            quick => slot(quick).try_lock().ok().and_then(|s| s.upgrade()),
        };
        if let Some(data) = known {
            return ModelLoad(self.signal(ModelState::Ready(ModelFile(data))));
        }
        let state = self.signal(ModelState::Loading);
        let sender = state.sender();
        let run = move || {
            let _turn = Turn::wait();
            // A model is data of others. Should reading one fail in a way nobody thought of, this
            // tells, instead of leaving the app waiting.
            let read = std::panic::catch_unwind(|| ModelFile::open(source));
            sender.set(match read {
                Ok(Ok(file)) => ModelState::Ready(file),
                Ok(Err(error)) => ModelState::Failed(error),
                Err(_) => ModelState::Failed(super::error::broken("reading it panicked")),
            });
        };
        let thread = std::thread::Builder::new().name("mara-model".into());
        if let Err(error) = thread.spawn(run) {
            let error = ModelError::File(format!("no thread to read it: {error}").into());
            untrack(|| state.set(ModelState::Failed(error)));
        }
        ModelLoad(state)
    }
}

/// Two models are read at a time; each may need a lot of memory until it is done.
struct Turn;

static READING: Mutex<u32> = Mutex::new(0);
static DONE: Condvar = Condvar::new();

impl Turn {
    fn wait() -> Self {
        let mut reading = lock(&READING);
        while *reading >= 2 {
            reading = DONE.wait(reading).unwrap_or_else(PoisonError::into_inner);
        }
        *reading += 1;
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *lock(&READING) -= 1;
        DONE.notify_one();
    }
}
