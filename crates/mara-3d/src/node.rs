//! Describing what stands in a scene.

use crate::material::Material;
use crate::math::{Turn, Vec3};
use crate::mesh::Mesh;
use mara_reactive::{Reactive, Scope};
use std::rc::Rc;

/// A value that stays, or one that is read again when what it depends on changes.
pub(crate) enum Value<T> {
    Fixed(T),
    Live(Box<dyn Fn() -> T>),
}

impl<T: 'static> Value<T> {
    pub fn live(source: impl Reactive<T>) -> Self {
        Self::Live(Box::new(move || source.get()))
    }

    /// Hands the value to `set`, now and whenever it changes.
    pub fn bind(self, cx: Scope, mut set: impl FnMut(T) + 'static) {
        match self {
            Self::Fixed(value) => set(value),
            Self::Live(source) => cx.effect(move || set(source())),
        }
    }
}

pub(crate) enum Children {
    One(Box<Node>),
    Live(Rc<dyn Fn() -> Vec<Node>>),
}

/// Something in a scene: a shape, or a group of others that move together. Places, turns and
/// sizes count from the node around it.
///
/// ```
/// use mara_3d::{Mesh, Turn, group, node};
/// use mara_reactive::Scope;
/// use mara_ui::{Color, animated, ms, Ease};
///
/// # let cx = Scope::new_root();
/// let open = cx.signal(false);
/// # mara_reactive::with_owner(cx, || {
/// let angle = animated(move || if open.get() { -110.0 } else { 0.0 }, (ms(400), Ease::OUT));
/// // The lid turns around its back edge, which is where its group stands.
/// let chest = group()
///     .child(node(Mesh::cube((2.0, 1.0, 1.0))).material(Color::hex(0x92400e)))
///     .child(
///         group()
///             .at((0.0, 0.5, -0.5))
///             .turn_rx(move || Turn::x(angle.get()))
///             .child(node(Mesh::cube((2.0, 0.2, 1.0))).at((0.0, 0.1, 0.5))),
///     );
/// # let _ = chest;
/// # });
/// ```
#[must_use = "a node shows nothing until a scene has it"]
pub struct Node {
    pub(crate) mesh: Option<Mesh>,
    pub(crate) material: Value<Material>,
    pub(crate) at: Value<Vec3>,
    pub(crate) turn: Value<Turn>,
    pub(crate) size: Value<Vec3>,
    pub(crate) shown: Value<bool>,
    pub(crate) shadow: bool,
    pub(crate) children: Vec<Children>,
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("mesh", &self.mesh)
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}

/// A node with a shape.
pub fn node(mesh: Mesh) -> Node {
    Node {
        mesh: Some(mesh),
        ..group()
    }
}

/// A node that only holds others.
pub fn group() -> Node {
    Node {
        mesh: None,
        material: Value::Fixed(Material::default()),
        at: Value::Fixed(Vec3::ZERO),
        turn: Value::Fixed(Turn::NONE),
        size: Value::Fixed(Vec3::ONE),
        shown: Value::Fixed(true),
        shadow: true,
        children: Vec::new(),
    }
}

impl Node {
    pub fn material(mut self, material: impl Into<Material>) -> Self {
        self.material = Value::Fixed(material.into());
        self
    }

    pub fn material_rx<M: Into<Material> + 'static>(mut self, material: impl Reactive<M>) -> Self {
        self.material = Value::live(move || material.get().into());
        self
    }

    /// Where its middle is.
    pub fn at(mut self, at: impl Into<Vec3>) -> Self {
        self.at = Value::Fixed(at.into());
        self
    }

    pub fn at_rx<P: Into<Vec3> + 'static>(mut self, at: impl Reactive<P>) -> Self {
        self.at = Value::live(move || at.get().into());
        self
    }

    /// How it is turned around its middle.
    pub fn turn(mut self, turn: Turn) -> Self {
        self.turn = Value::Fixed(turn);
        self
    }

    pub fn turn_rx(mut self, turn: impl Reactive<Turn>) -> Self {
        self.turn = Value::live(turn);
        self
    }

    /// How many times as large it is: one number, or one for each direction.
    pub fn size(mut self, size: impl Into<Vec3>) -> Self {
        self.size = Value::Fixed(size.into());
        self
    }

    pub fn size_rx<S: Into<Vec3> + 'static>(mut self, size: impl Reactive<S>) -> Self {
        self.size = Value::live(move || size.get().into());
        self
    }

    /// Hides it and everything in it while `false`.
    pub fn shown_rx(mut self, shown: impl Reactive<bool>) -> Self {
        self.shown = Value::live(shown);
        self
    }

    /// Throws no shadow itself, as a floor or the sky should not.
    pub fn no_shadow(mut self) -> Self {
        self.shadow = false;
        self
    }

    pub fn child(mut self, child: Node) -> Self {
        self.children.push(Children::One(Box::new(child)));
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = Node>) -> Self {
        let children = children.into_iter().map(|c| Children::One(Box::new(c)));
        self.children.extend(children);
        self
    }

    /// Nodes made by a function, which runs again when a signal it reads changes. All of them
    /// are then made anew, so let the nodes read what only moves or colors them.
    pub fn children_rx(mut self, children: impl Fn() -> Vec<Node> + 'static) -> Self {
        self.children.push(Children::Live(Rc::new(children)));
        self
    }
}
