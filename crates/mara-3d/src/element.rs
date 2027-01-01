//! A scene as an element.

use crate::camera::Camera;
use crate::light::Light;
use crate::math::Vec3;
use crate::node::{Children, Node, Value};
use crate::orbit::Orbit;
use crate::pick::Listener;
use crate::pin::{Frame, Pin};
use crate::tree::{Id, Tree};
use mara_reactive::{Reactive, Scope, Signal, untrack};
use mara_scene::{Op, Scene, SpaceOp};
use mara_types::{Color, CursorIcon, Rect, Size};
use mara_ui::{
    Element, Interactive, IntoElement, Leaf, LeafCx, Outline, Overflow, StyleParts, Styled,
    TouchAction, column, dynamic, graphics_card, leaf, show_else,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The nodes of a scene and how the element hears that they changed.
pub(crate) struct Shared {
    pub tree: RefCell<Tree>,
    changes: Signal<u64>,
    /// Whether the app gave something to show without it.
    stand_in: bool,
    /// The processor paints the window, and that is settled.
    missing: Signal<bool>,
    /// The listening nodes under the pointer, and those that were pressed.
    pub hovered: RefCell<Vec<Listener>>,
    pub pressed: RefCell<Vec<Listener>>,
    pub cursor: Signal<Option<CursorIcon>>,
    /// What the picture was last painted for. Known only if something is pinned to the scene.
    pub frame: Signal<Option<Frame>>,
    pins: bool,
    /// Nobody sees the scene, so movements without an end wait.
    #[cfg(feature = "gltf")]
    pub asleep: Signal<bool>,
    /// A movement changed the scene, which has not been painted since.
    #[cfg(feature = "gltf")]
    unseen: Cell<bool>,
}

impl Shared {
    /// Changes the scene, which is painted again if `change` says that something is different.
    pub fn change(&self, change: impl FnOnce(&mut Tree) -> bool) {
        let changed = change(&mut self.tree.borrow_mut());
        if changed {
            self.changes.update(|n| *n += 1);
        }
    }

    /// [`change`](Self::change) for every frame of a movement. If the one before was never
    /// painted, the scene is out of view.
    #[cfg(feature = "gltf")]
    pub fn animate(&self, change: impl FnOnce(&mut Tree) -> bool) {
        let mut changed = false;
        let sleeps = self.unseen.get();
        self.change(|tree| {
            changed = change(tree);
            changed
        });
        if changed {
            self.unseen.set(true);
            if sleeps {
                self.asleep.set(true);
            }
        }
    }

    /// The scene is painted, so it is seen.
    #[cfg(feature = "gltf")]
    fn seen(&self) {
        self.unseen.set(false);
        if untrack(|| self.asleep.get()) {
            self.asleep.set(false);
        }
    }

    /// Whether the app's stand-in is shown instead. Reactive.
    pub fn is_replaced(&self) -> bool {
        self.stand_in && self.missing.get()
    }

    /// Runs the current effect or memo again whenever the scene changes.
    pub fn follow_changes(&self) {
        self.changes.get();
    }

    /// It is settled that the processor paints this window.
    fn no_card(&self) {
        if untrack(|| self.missing.get()) {
            return;
        }
        self.missing.set(true);
        if !self.stand_in {
            eprintln!(
                "mara: a 3D scene is shown as a gray box, because no graphics card paints this \
                 window. Give it a `stand_in`, and build with the feature `gpu`."
            );
        }
    }

    fn setter<T: 'static>(
        self: &Rc<Self>,
        id: Id,
        set: fn(&mut Tree, Id, T) -> bool,
    ) -> impl FnMut(T) + 'static {
        let shared = Rc::clone(self);
        move |value| shared.change(|tree| set(tree, id, value))
    }

    /// Adds `node` and keeps it up to date as long as `cx` lives.
    pub(crate) fn mount(self: &Rc<Self>, node: Node, parent: Option<Id>, cx: Scope) -> Id {
        let mut tree = self.tree.borrow_mut();
        let id = tree.insert(parent, node.mesh, node.shadow);
        tree.listen(id, node.handlers);
        let scene = tree.id();
        drop(tree);
        if let Some(spot) = node.spot {
            spot.hold(scene, id, cx);
        }
        node.at.bind(cx, self.setter::<Vec3>(id, Tree::set_at));
        node.turn.bind(cx, self.setter(id, Tree::set_turn));
        node.size.bind(cx, self.setter(id, Tree::set_size));
        node.shown.bind(cx, self.setter(id, Tree::set_shown));
        let (material, color) = (node.material, node.color);
        #[cfg(feature = "gltf")]
        let (material, color) = match node.model {
            Some(model) => {
                let whole = crate::gltf::Whole {
                    shadow: node.shadow,
                    material,
                    color,
                };
                self.mount_model(*model, whole, id, cx);
                (None, None)
            }
            None => (material, color),
        };
        if let Some(material) = material {
            material.bind(cx, self.setter(id, Tree::set_material));
        }
        if let Some(color) = color {
            color.bind(cx, self.setter(id, |t, id, c| t.set_paint(id, Some(c))));
        }
        for children in node.children {
            self.mount_children(children, Some(id), cx);
        }
        id
    }

    fn mount_children(self: &Rc<Self>, children: Children, parent: Option<Id>, cx: Scope) {
        let make = match children {
            Children::One(node) => {
                self.mount(*node, parent, cx);
                return;
            }
            Children::Live(make) => make,
        };
        let shared = Rc::clone(self);
        let mut current: Option<(Scope, Vec<Id>)> = None;
        cx.effect(move || {
            // What it makes besides nodes, such as an animation, lasts until it runs again.
            let nodes = make();
            let scope = cx.child_scope();
            untrack(|| {
                let old = current.take();
                if let Some((scope, _)) = &old {
                    scope.dispose();
                }
                shared.change(|tree| {
                    let ids = old.iter().flat_map(|(_, ids)| ids);
                    ids.for_each(|&id| tree.remove(id));
                    true
                });
                let ids = nodes
                    .into_iter()
                    .map(|node| shared.mount(node, parent, scope))
                    .collect();
                current = Some((scope, ids));
            });
        });
    }
}

struct Picture {
    shared: Rc<Shared>,
}

impl Leaf for Picture {
    fn measure(&mut self, _: &mut LeafCx<'_>, _: Option<f32>) -> Size {
        Size::ZERO
    }

    fn resizes(&self) -> bool {
        false
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        let shared = &self.shared;
        let size = (rect.width.round() as u32, rect.height.round() as u32);
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let frame = Some(Frame {
            size,
            scale: cx.scale,
        });
        if shared.pins && untrack(|| shared.frame.get()) != frame {
            shared.frame.set(frame);
        }
        let space = shared.tree.borrow_mut().picture(size);
        #[cfg(feature = "gltf")]
        shared.seen();
        out.push(Op::Space(SpaceOp::new(space, rect)));
    }
}

/// A 3D scene as an element, made by [`scene3d`].
#[must_use = "an element does nothing until it is mounted"]
pub struct Scene3d {
    root: Element,
    camera: Value<Camera>,
    lights: Vec<Value<Light>>,
    nodes: Vec<Children>,
    stand_in: Option<StandIn>,
    orbit: Option<Orbit>,
    /// Elements that follow a place.
    pins: Vec<Pin>,
    /// Ordinary elements on top.
    over: Vec<Element>,
}

type StandIn = Rc<dyn Fn(Scope) -> Element>;

impl std::fmt::Debug for Scene3d {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scene3d").finish_non_exhaustive()
    }
}

/// An element that shows nodes in 3D. Give it a size; its background shows behind the scene, and
/// its corners cut it. Without a light of its own it has a sun and a soft sky.
///
/// It is painted again when a signal one of its nodes reads changes, and at no other time.
///
/// ```
/// use mara_3d::{Camera, Mesh, Turn, node, scene3d};
/// use mara_reactive::Scope;
/// use mara_ui::{Color, Element, IntoElement, Styled};
///
/// fn view(cx: Scope) -> Element {
///     let angle = cx.signal(30.0);
///     scene3d()
///         .camera(Camera::new((0.0, 1.5, 4.0), (0.0, 0.0, 0.0)))
///         .node(
///             node(Mesh::cube(1.0))
///                 .material(Color::hex(0x2563eb))
///                 .turn_rx(move || Turn::y(angle.get())),
///         )
///         .size(300.0)
///         .into_element()
/// }
/// ```
pub fn scene3d() -> Scene3d {
    Scene3d {
        root: column().overflow(Overflow::Hidden),
        camera: Value::Fixed(Camera::default()),
        lights: Vec::new(),
        nodes: Vec::new(),
        stand_in: None,
        orbit: None,
        pins: Vec::new(),
        over: Vec::new(),
    }
}

impl Scene3d {
    pub fn camera(mut self, camera: Camera) -> Self {
        self.camera = Value::Fixed(camera);
        self
    }

    pub fn camera_rx(mut self, camera: impl Reactive<Camera>) -> Self {
        self.camera = Value::live(camera);
        self
    }

    /// Lets people turn, move and zoom the camera, see [`Orbit`]. The camera is then the
    /// orbit's. The picture can be reached with Tab, so give the element an `aria_label`.
    pub fn orbit(mut self, orbit: Orbit) -> Self {
        self.camera = Value::live(move || orbit.camera());
        self.orbit = Some(orbit);
        self
    }

    /// Adds a light. With the first one the usual lights go.
    pub fn light(mut self, light: Light) -> Self {
        self.lights.push(Value::Fixed(light));
        self
    }

    pub fn light_rx(mut self, light: impl Reactive<Light>) -> Self {
        self.lights.push(Value::live(light));
        self
    }

    pub fn node(mut self, node: Node) -> Self {
        self.nodes.push(Children::One(Box::new(node)));
        self
    }

    pub fn nodes(mut self, nodes: impl IntoIterator<Item = Node>) -> Self {
        let nodes = nodes.into_iter().map(|n| Children::One(Box::new(n)));
        self.nodes.extend(nodes);
        self
    }

    /// Nodes made by a function, see [`Node::children_rx`].
    pub fn nodes_rx(mut self, nodes: impl Fn() -> Vec<Node> + 'static) -> Self {
        self.nodes.push(Children::Live(Rc::new(nodes)));
        self
    }

    /// What is shown instead where no graphics card paints the window. Without it there is a
    /// gray box.
    pub fn stand_in<E: IntoElement>(mut self, view: impl Fn(Scope) -> E + 'static) -> Self {
        self.stand_in = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// An element that follows a node or a place, see [`pin`](crate::pin). Later ones lie on top.
    pub fn pin(mut self, pin: Pin) -> Self {
        self.pins.push(pin);
        self
    }

    pub fn pins(mut self, pins: impl IntoIterator<Item = Pin>) -> Self {
        self.pins.extend(pins);
        self
    }

    /// An ordinary element on top of the scene.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.over.push(child.into_element());
        self
    }
}

impl Styled for Scene3d {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Scene3d {
    fn element_mut(&mut self) -> &mut Element {
        &mut self.root
    }
}

/// What is made into nodes when the element is mounted, where its scope is known.
struct Content {
    camera: Value<Camera>,
    lights: Vec<Value<Light>>,
    nodes: Vec<Children>,
    orbit: Option<Orbit>,
    pins: Vec<Pin>,
}

fn mount(content: Content, stand_in: Option<StandIn>, cx: Scope) -> Element {
    let shared = Rc::new(Shared {
        tree: RefCell::new(Tree::new()),
        changes: cx.signal(0),
        stand_in: stand_in.is_some(),
        missing: cx.signal(false),
        hovered: RefCell::default(),
        pressed: RefCell::default(),
        cursor: cx.signal(None),
        frame: cx.signal(None),
        pins: !content.pins.is_empty(),
        #[cfg(feature = "gltf")]
        asleep: cx.signal(false),
        #[cfg(feature = "gltf")]
        unseen: Cell::new(false),
    });
    let missing = shared.missing;
    let this = Rc::clone(&shared);
    cx.effect(move || match graphics_card() {
        Some(false) => this.no_card(),
        Some(true) => {
            this.missing.set(false);
        }
        None => {}
    });
    let this = Rc::clone(&shared);
    content
        .camera
        .bind(cx, move |camera| this.change(|t| t.set_camera(camera)));
    for light in content.lights {
        let index = shared.tree.borrow_mut().add_light();
        let this = Rc::clone(&shared);
        light.bind(cx, move |light| this.change(|t| t.set_light(index, light)));
    }
    for nodes in content.nodes {
        shared.mount_children(nodes, None, cx);
    }
    let changes = shared.changes;
    let orbit = content.orbit;
    let pins = content.pins.into_iter();
    let pins: Vec<Element> = pins.map(|pin| shared.pinned(pin, cx)).collect();
    let picture = move |_: Scope| {
        let view = Picture {
            shared: Rc::clone(&shared),
        };
        listen(fill(leaf(view, changes)), &shared, orbit)
    };
    let scene = match stand_in {
        Some(stand_in) => show_else(
            missing,
            move |cx| fill(column().child(stand_in(cx))),
            picture,
        ),
        None => picture(cx),
    };
    if pins.is_empty() {
        return scene;
    }
    fill(column().child(scene).children(pins))
}

/// Brings pointer events to the nodes and to the orbit.
fn listen(element: Element, shared: &Rc<Shared>, orbit: Option<Orbit>) -> Element {
    let cursor = shared.cursor;
    let [down, moved, up, left, clicked] = std::array::from_fn(|_| Rc::clone(shared));
    let element = element
        .focusable(orbit.is_some())
        .cursor_rx(move || cursor.get().unwrap_or_default())
        .on_pointer_down(move |e| down.pointer_down(e))
        .on_pointer_move(move |e| moved.pointer_moved(e))
        .on_pointer_up(move |e| up.pointer_up(e))
        .on_pointer_leave(move |_| left.pointer_left())
        .on_click_event(move |e| clicked.clicked(e));
    let Some(orbit) = orbit else {
        return element;
    };
    let ring = Outline::new(3.0, Color::hex(0x2563eb)).offset(-3.0);
    element
        .touch_action(TouchAction::None)
        .focus_visible(move |s| s.outline_with(ring.clone()))
        .on_pointer_down(move |e| orbit.pointer_down(e))
        .on_pointer_move(move |e| orbit.pointer_moved(e))
        .on_pointer_up(move |_| orbit.released())
        .on_pointer_cancel(move |_| orbit.released())
        .on_wheel(move |e| orbit.wheel(e))
        .on_pinch(move |e| orbit.pinch(e))
        .on_key_down(move |e| orbit.key(e))
}

fn fill(element: Element) -> Element {
    element.absolute().inset(0.0)
}

impl IntoElement for Scene3d {
    fn into_element(self) -> Element {
        let content = Cell::new(Some(Content {
            camera: self.camera,
            lights: self.lights,
            nodes: self.nodes,
            orbit: self.orbit,
            pins: self.pins,
        }));
        let stand_in = self.stand_in;
        // Reads no signal itself, so it runs once.
        let scene = dynamic(move |cx| match content.take() {
            Some(content) => untrack(|| mount(content, stand_in.clone(), cx)),
            None => column(),
        });
        self.root.child(scene).children(self.over)
    }
}
