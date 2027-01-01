//! Describing what stands in a scene.

use crate::material::Material;
use crate::math::{Turn, Vec3};
use crate::mesh::Mesh;
use crate::pick::{Handlers, Hit, Kind};
use crate::pin::Spot;
use mara_reactive::{Reactive, Scope};
use mara_types::{Color, CursorIcon};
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
    pub(crate) material: Option<Value<Material>>,
    pub(crate) color: Option<Value<Color>>,
    pub(crate) at: Value<Vec3>,
    pub(crate) turn: Value<Turn>,
    pub(crate) size: Value<Vec3>,
    pub(crate) shown: Value<bool>,
    pub(crate) shadow: bool,
    pub(crate) handlers: Handlers,
    pub(crate) children: Vec<Children>,
    pub(crate) spot: Option<Spot>,
    #[cfg(feature = "gltf")]
    pub(crate) model: Option<Box<crate::gltf::Model>>,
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
        material: None,
        color: None,
        at: Value::Fixed(Vec3::ZERO),
        turn: Value::Fixed(Turn::NONE),
        size: Value::Fixed(Vec3::ONE),
        shown: Value::Fixed(true),
        shadow: true,
        handlers: Handlers::default(),
        children: Vec::new(),
        spot: None,
        #[cfg(feature = "gltf")]
        model: None,
    }
}

impl Node {
    pub fn material(mut self, material: impl Into<Material>) -> Self {
        self.material = Some(Value::Fixed(material.into()));
        self
    }

    pub fn material_rx<M: Into<Material> + 'static>(mut self, material: impl Reactive<M>) -> Self {
        self.material = Some(Value::live(move || material.get().into()));
        self
    }

    /// Another color on the same material, whose pictures stay and are multiplied with it.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(Value::Fixed(color.into()));
        self
    }

    pub fn color_rx<C: Into<Color> + 'static>(mut self, color: impl Reactive<C>) -> Self {
        self.color = Some(Value::live(move || color.get().into()));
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

    /// Lets a [`pin`](crate::pin) find it by this handle.
    pub fn spot(mut self, spot: Spot) -> Self {
        self.spot = Some(spot);
        self
    }

    /// Throws no shadow itself, as a floor or the sky should not.
    pub fn no_shadow(mut self) -> Self {
        self.shadow = false;
        self
    }

    /// A click or a tap on it or on something in it. Like all pointer events, it goes to the
    /// nearest node that shows there, and then to the groups around that one.
    ///
    /// Nodes are out of reach for the keyboard and for screen readers, so offer the same with
    /// ordinary elements too.
    pub fn on_click<R>(mut self, mut run: impl FnMut() -> R + 'static) -> Self {
        self.handlers.add(Kind::Click, move |_| run());
        self
    }

    /// Like [`on_click`](Self::on_click), with the place.
    pub fn on_click_event<R>(mut self, run: impl FnMut(&mut Hit) -> R + 'static) -> Self {
        self.handlers.add(Kind::Click, run);
        self
    }

    pub fn on_pointer_down<R>(mut self, run: impl FnMut(&mut Hit) -> R + 'static) -> Self {
        self.handlers.add(Kind::Down, run);
        self
    }

    pub fn on_pointer_up<R>(mut self, run: impl FnMut(&mut Hit) -> R + 'static) -> Self {
        self.handlers.add(Kind::Up, run);
        self
    }

    pub fn on_pointer_move<R>(mut self, run: impl FnMut(&mut Hit) -> R + 'static) -> Self {
        self.handlers.add(Kind::Move, run);
        self
    }

    /// The pointer came over it. Seen when the pointer moves, not when the node does.
    pub fn on_pointer_enter<R>(mut self, run: impl FnMut(&mut Hit) -> R + 'static) -> Self {
        self.handlers.add(Kind::Enter, run);
        self
    }

    /// The pointer left it and everything in it.
    pub fn on_pointer_leave<R>(mut self, mut run: impl FnMut() -> R + 'static) -> Self {
        self.handlers.add(Kind::Leave, move |_| run());
        self
    }

    /// The look of the pointer over it.
    pub fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.handlers.cursor = Some(cursor);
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
