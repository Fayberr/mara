//! A model as a node of a scene.

use super::data::{Shape, Skin};
use super::load::{ModelExt, ModelFile, ModelLoad, ModelSource, ModelState};
use super::play::Play;
use super::shape::Keys;
use crate::element::Shared;
use crate::material::Material;
use crate::node::{Node, Value, group};
use crate::skin::Bones;
use crate::tree::{Id, Tree};
use mara_reactive::{Reactive, Scope, untrack};
use mara_types::Color;
use std::rc::Rc;
use std::sync::Arc;

/// What [`model`] takes: a [`ModelFile`], a [`ModelLoad`], or where to load it from.
#[derive(Clone, Debug)]
pub struct ModelInput(Input);

#[derive(Clone, Debug)]
enum Input {
    File(ModelFile),
    Load(ModelLoad),
    Source(ModelSource),
}

impl From<ModelFile> for ModelInput {
    fn from(file: ModelFile) -> Self {
        Self(Input::File(file))
    }
}

impl From<&ModelFile> for ModelInput {
    fn from(file: &ModelFile) -> Self {
        Self(Input::File(file.clone()))
    }
}

impl From<ModelLoad> for ModelInput {
    fn from(load: ModelLoad) -> Self {
        Self(Input::Load(load))
    }
}

impl<S: Into<ModelSource>> From<S> for ModelInput {
    fn from(source: S) -> Self {
        Self(Input::Source(source.into()))
    }
}

/// What a node needs to become a model.
pub(crate) struct Model {
    from: Input,
    parts: Vec<(Arc<str>, Node)>,
    surfaces: Vec<(Arc<str>, Value<Color>)>,
    pub(super) plays: Vec<Play>,
}

/// A node that shows a model file. It is placed, turned, sized and clicked like any other, and
/// shows nothing until the file is read. Use [`load_model`](ModelExt::load_model) to show how far
/// that is, and why it failed.
///
/// ```
/// use mara_3d::{Turn, model, scene3d};
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn view(cx: Scope) -> Element {
///     let open = cx.signal(false);
///     let angle = animated(move || if open.get() { 70.0 } else { 0.0 }, ms(400));
///     let car = model("car.glb")
///         .at((0.0, 0.0, -1.0))
///         .surface("Paint", Color::hex(0xb91c1c))
///         .part("Door", move |door| {
///             door.turn_rx(move || Turn::y(angle.get()))
///                 .on_click(move || open.update(|open| *open = !*open))
///         });
///     scene3d().node(car).size(300.0).into_element()
/// }
/// # let ui = Ui::new(view, UiConfig::default());
/// ```
pub fn model(from: impl Into<ModelInput>) -> Node {
    Node {
        model: Some(Box::new(Model {
            from: from.into().0,
            parts: Vec::new(),
            surfaces: Vec::new(),
            plays: Vec::new(),
        })),
        ..group()
    }
}

impl Node {
    pub(super) fn of_model(&mut self, what: &str) -> Option<&mut Model> {
        if self.model.is_none() {
            eprintln!("mara: `{what}` is for nodes made by `model` and does nothing here.");
        }
        self.model.as_deref_mut()
    }

    /// Changes the part of a model that has this name in the file: what 3D programs call an
    /// object. `change` gets a [`group`] around the content of the part. Its place, turn and size
    /// come on top of those in the file, a material or a color goes to all shapes in it, and it
    /// can have children and listen to the pointer.
    pub fn part(mut self, name: &str, change: impl FnOnce(Node) -> Node) -> Self {
        if let Some(model) = self.of_model("part") {
            model.parts.push((name.into(), change(group())));
        }
        self
    }

    /// Another color for everything in a model that has the material of this name. Pictures on it
    /// stay and are multiplied with the color.
    pub fn surface(self, name: &str, color: impl Into<Color>) -> Self {
        self.with_surface(name, Value::Fixed(color.into()))
    }

    pub fn surface_rx<C: Into<Color> + 'static>(self, name: &str, color: impl Reactive<C>) -> Self {
        self.with_surface(name, Value::live(move || color.get().into()))
    }

    fn with_surface(mut self, name: &str, color: Value<Color>) -> Self {
        if let Some(model) = self.of_model("surface") {
            model.surfaces.push((name.into(), color));
        }
        self
    }
}

/// What the app gave for the whole model.
pub(crate) struct Whole {
    pub shadow: bool,
    pub material: Option<Value<Material>>,
    pub color: Option<Value<Color>>,
}

impl Shared {
    /// Stands a model in the node `root`, as soon as it is there.
    pub(crate) fn mount_model(self: &Rc<Self>, model: Model, whole: Whole, root: Id, cx: Scope) {
        let (load, loud) = match &model.from {
            Input::File(file) => {
                let file = file.clone();
                return self.stand(&file, model, whole, root, cx);
            }
            Input::Load(load) => (*load, false),
            // Nobody else can see the state of this one.
            Input::Source(source) => (cx.load_model(source.clone()), true),
        };
        let shared = Rc::clone(self);
        let mut waiting = Some((model, whole));
        cx.effect(move || match load.state() {
            ModelState::Loading => {}
            ModelState::Ready(file) => {
                if let Some((model, whole)) = waiting.take() {
                    untrack(|| shared.stand(&file, model, whole, root, cx));
                }
            }
            ModelState::Failed(error) if loud => eprintln!("mara: {error}"),
            ModelState::Failed(_) => {}
        });
    }

    fn stand(self: &Rc<Self>, file: &ModelFile, model: Model, whole: Whole, root: Id, cx: Scope) {
        let Model {
            parts,
            surfaces,
            plays,
            ..
        } = model;
        let nodes = &file.0.nodes;
        // Of each node of the file: the group the app changes, and which one that is.
        let mut hands: Vec<Option<Node>> = nodes.iter().map(|_| None).collect();
        for (name, part) in parts {
            match nodes.iter().position(|n| n.name.as_ref() == Some(&name)) {
                // Given twice, the later one counts.
                Some(at) => hands[at] = Some(part),
                None => missing("part", &name, file.parts()),
            }
        }
        let mut places: Vec<Id> = Vec::with_capacity(nodes.len());
        let mut contents: Vec<Id> = Vec::with_capacity(nodes.len());
        // Where a material and a color come from: the nearest part around that has one.
        let mut dressed: Vec<[Option<usize>; 2]> = Vec::with_capacity(nodes.len());
        let mut clothes = vec![(whole.material, whole.color, [Vec::new(), Vec::new()])];
        for (node, hand) in nodes.iter().zip(&mut hands) {
            let parent = node.parent.map_or(root, |p| contents[p]);
            let id = self.tree.borrow_mut().insert_file_node(parent, node);
            places.push(id);
            let mut from = node.parent.map_or([Some(0); 2], |p| dressed[p]);
            contents.push(match hand.take() {
                Some(mut hand) => {
                    let (material, color) = (hand.material.take(), hand.color.take());
                    let own = clothes.len();
                    if material.is_some() {
                        from[0] = Some(own);
                    }
                    if color.is_some() {
                        from[1] = Some(own);
                    }
                    clothes.push((material, color, [Vec::new(), Vec::new()]));
                    self.mount(hand, Some(id), cx)
                }
                None => id,
            });
            dressed.push(from);
        }

        let mut skins: Vec<(Arc<Skin>, Rc<Bones>)> = Vec::new();
        let mut named: Vec<(Arc<str>, Id)> = Vec::new();
        let mut forms: Vec<(Id, usize, Arc<Keys>)> = Vec::new();
        self.change(|tree| {
            for (index, node) in nodes.iter().enumerate() {
                for shape in &node.shapes {
                    let id = insert(tree, shape, &node.weights, contents[index], whole.shadow);
                    if let Some(skin) = &shape.skin {
                        let known = skins.iter().find(|(s, _)| Arc::ptr_eq(s, skin));
                        let bones = known.map(|(_, bones)| Rc::clone(bones));
                        let bones = bones.unwrap_or_else(|| {
                            let bones = skin.bones.iter().map(|&(i, back)| (contents[i], back));
                            let bones = Rc::new(Bones(bones.collect()));
                            skins.push((Arc::clone(skin), Rc::clone(&bones)));
                            bones
                        });
                        tree.set_bones(id, bones, Arc::clone(&shape.bones));
                    }
                    if let Some(keys) = &shape.keys {
                        forms.push((id, index, Arc::clone(keys)));
                    }
                    if let Some(name) = &shape.surface {
                        named.push((Arc::clone(name), id));
                    }
                    for (kind, from) in dressed[index].iter().enumerate() {
                        if let Some(from) = from {
                            clothes[*from].2[kind].push(id);
                        }
                    }
                }
            }
            true
        });
        for (material, color, [materials, colors]) in clothes {
            if let Some(material) = material {
                material.bind(cx, self.all(materials, Tree::set_material));
            }
            if let Some(color) = color {
                color.bind(cx, self.all(colors, |t, id, c| t.set_paint(id, Some(c))));
            }
        }
        for (name, color) in surfaces {
            let ids: Vec<Id> = named.iter().filter(|n| n.0 == name).map(|n| n.1).collect();
            if ids.is_empty() {
                missing("surface", &name, file.surfaces());
            }
            color.bind(cx, self.all(ids, |t, id, c| t.set_paint(id, Some(c))));
        }
        self.play(file, plays, places, forms, cx);
    }

    /// Hands a value to many nodes.
    fn all<T: Clone + 'static>(
        self: &Rc<Self>,
        ids: Vec<Id>,
        set: fn(&mut Tree, Id, T) -> bool,
    ) -> impl FnMut(T) + 'static {
        let shared = Rc::clone(self);
        move |value: T| {
            shared.change(|tree| {
                let set = ids.iter().map(|&id| set(tree, id, value.clone()));
                set.fold(false, |any, new| any | new)
            });
        }
    }
}

fn insert(tree: &mut Tree, shape: &Shape, weights: &[f32], parent: Id, shadow: bool) -> Id {
    let mesh = match &shape.keys {
        Some(keys) => keys.bent(weights),
        None => shape.mesh.clone(),
    };
    let id = tree.insert(Some(parent), Some(mesh), shadow);
    tree.set_material(id, shape.material.clone());
    id
}

/// Tells the developer about a name that is not in the file, and which ones are.
pub(super) fn missing<'a>(what: &str, name: &str, known: impl Iterator<Item = &'a str>) {
    let mut known: Vec<&str> = known.take(41).collect();
    if known.len() > 40 {
        known[40] = "and more";
    }
    eprintln!(
        "mara: the model has no {what} `{name}`. It has: {}",
        known.join(", ")
    );
}
