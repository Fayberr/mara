//! Ordinary elements that follow a place in a scene.

use crate::camera::View;
use crate::element::Shared;
use crate::math::Vec3;
use crate::pick::Ray;
use crate::tree::{Id, Tree};
use mara_reactive::{Scope, Signal, signal, untrack};
use mara_scene::SpaceId;
use mara_ui::{Element, IntoElement, Styled, column, pct, row};
use std::rc::Rc;

/// A handle to a node of a scene, by which a [`pin`] finds it. Give it to the node with
/// [`Node::spot`](crate::Node::spot). `Copy`.
#[derive(Clone, Copy, Debug)]
pub struct Spot(Signal<Option<(SpaceId, Id)>>);

impl Default for Spot {
    fn default() -> Self {
        Self::new()
    }
}

impl Spot {
    /// Call it while building a view, which owns it.
    pub fn new() -> Self {
        Self(signal(None))
    }

    /// Names the node, as long as `cx` lives.
    pub(crate) fn hold(self, scene: SpaceId, id: Id, cx: Scope) {
        let here = Some((scene, id));
        untrack(|| self.0.set(here));
        cx.on_cleanup(move || {
            if untrack(|| self.0.try_get()).flatten() == here {
                self.0.set(None);
            }
        });
    }
}

/// What a [`pin`] is stuck to.
#[derive(Clone, Copy, Debug)]
pub struct PinTo(To);

#[derive(Clone, Copy, Debug)]
enum To {
    Spot(Spot),
    Place(Vec3),
}

impl From<Spot> for PinTo {
    fn from(spot: Spot) -> Self {
        Self(To::Spot(spot))
    }
}

impl From<Vec3> for PinTo {
    fn from(place: Vec3) -> Self {
        Self(To::Place(place))
    }
}

impl From<(f32, f32, f32)> for PinTo {
    fn from(place: (f32, f32, f32)) -> Self {
        Self(To::Place(place.into()))
    }
}

/// An element that follows a place in a scene, made by [`pin`].
#[must_use = "it shows nothing until a scene has it"]
pub struct Pin {
    to: To,
    at: Option<Vec3>,
    offset: (f32, f32),
    above: Option<f32>,
    hides: bool,
    full_until: Option<f32>,
    click_through: bool,
    element: Element,
}

impl std::fmt::Debug for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pin")
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

/// Sticks an element to a node, or to a place in the scene, and centers it there. It stays an
/// ordinary element on top of the picture: it can be clicked, focused and read out, and its text
/// is sharp. It is not shown while its place is behind the camera.
///
/// Moving the camera or the node only moves the element; nothing is laid out again.
///
/// ```
/// use mara_3d::{Camera, Mesh, Orbit, Spot, node, pin, scene3d};
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
///
/// fn view(_: Scope) -> Element {
///     let moon = Spot::new();
///     scene3d()
///         .orbit(Orbit::new(Camera::default()))
///         .node(node(Mesh::ball(1.0)))
///         .node(node(Mesh::ball(0.3)).at((1.8, 0.0, 0.0)).spot(moon))
///         // Over the moon, and gone while the earth is in front of it.
///         .pin(pin(moon, "Moon").above(24.0).hide_behind())
///         .size(300.0)
///         .into_element()
/// }
/// # let ui = Ui::new(view, UiConfig::default());
/// ```
pub fn pin(to: impl Into<PinTo>, element: impl IntoElement) -> Pin {
    Pin {
        to: to.into().0,
        at: None,
        offset: (0.0, 0.0),
        above: None,
        hides: false,
        full_until: None,
        click_through: false,
        element: element.into_element(),
    }
}

impl Pin {
    /// The place on the node, counted from its middle before its size and turn, as
    /// [`Hit::local`](crate::Hit::local) gives it.
    pub fn at(mut self, local: impl Into<Vec3>) -> Self {
        self.at = Some(local.into());
        self
    }

    /// Moves it on the screen, in logical pixels to the right and down.
    pub fn offset(mut self, x: f32, y: f32) -> Self {
        self.offset = (x, y);
        self
    }

    /// Puts it over the place instead of on it, with this gap below it.
    pub fn above(mut self, gap: f32) -> Self {
        self.above = Some(gap);
        self
    }

    /// Hides it while something is in front of its place. The node it is stuck to counts only if
    /// [`at`](Self::at) names a place on it. Looks through all triangles in the way whenever the
    /// scene changes, so use it with care on models of very many.
    pub fn hide_behind(mut self) -> Self {
        self.hides = true;
        self
    }

    /// Makes it smaller the farther away it is, beginning at this distance from the camera.
    /// Without perspective it keeps its size.
    pub fn smaller_beyond(mut self, distance: f32) -> Self {
        self.full_until = Some(distance);
        self
    }

    /// Lets the pointer through to the scene, for labels that only say something.
    pub fn click_through(mut self) -> Self {
        self.click_through = true;
        self
    }
}

/// Where the picture of a scene is painted: its size in device pixels, and how many of them are
/// one logical pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub size: (u32, u32),
    pub scale: f32,
}

/// Where an element is now: logical pixels from the top left, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    at: (f32, f32),
    size: f32,
}

impl Shared {
    /// The element of `pin`, which covers the picture and is moved with its place.
    pub(crate) fn pinned(self: &Rc<Self>, pin: Pin, cx: Scope) -> Element {
        let Pin {
            to,
            at,
            offset,
            above,
            hides,
            full_until,
            click_through,
            element,
        } = pin;
        let shared = Rc::clone(self);
        let now = cx.memo(move || {
            shared.follow_changes();
            if shared.is_replaced() {
                return None;
            }
            let frame = shared.frame.get()?;
            let mut tree = shared.tree.borrow_mut();
            tree.place();
            let (place, node) = match to {
                To::Place(place) => (place, None),
                To::Spot(spot) => {
                    let (scene, id) = spot.0.try_get()??;
                    let node = tree.item(id).filter(|i| i.visible && scene == tree.id())?;
                    (node.world.point(at.unwrap_or(Vec3::ZERO)), Some(id))
                }
            };
            // Its own shape is always around the middle of a node.
            let around = node.filter(|_| at.is_none());
            shown(&tree, frame, place, full_until)
                .filter(|_| !hides || !tree.covered(place, around))
        });
        // Where it is while hidden does not matter, and it need not jump there.
        let size = move || now.get().map_or(1.0, |n| n.size);
        let frame = self.frame;
        let moved = move || {
            let (Some(now), Some(frame)) = (now.get(), frame.get()) else {
                return (0.0, 0.0);
            };
            let (wide, high) = (frame.size.0 as f32, frame.size.1 as f32);
            // Counted from the middle of the cover, on whole device pixels, so that text stays
            // sharp and does not tremble.
            let x = (now.at.0 * frame.scale - wide * 0.5).round() / frame.scale;
            let y = (now.at.1 * frame.scale - high * 0.5).round() / frame.scale;
            (x, y)
        };
        let content = row().shrink(0.0).translate(offset.0, offset.1);
        let content = if click_through {
            content
        } else {
            content.pointer_events(true)
        };
        let cover = column()
            .absolute()
            .left(0.0)
            .right(0.0)
            .top(0.0)
            .align(mara_ui::Align::Center)
            .pointer_events(false)
            .visible_rx(move || now.get().is_some())
            .translate_rx(moved)
            .scale_rx(size);
        match above {
            // Its lower edge is at half the height, where the place is.
            Some(gap) => cover
                .bottom(pct(50.0))
                .transform_origin(0.5, 1.0)
                .justify(mara_ui::Justify::End)
                .padding_bottom(gap),
            None => cover.bottom(0.0).justify(mara_ui::Justify::Center),
        }
        .child(content.child(element))
    }
}

/// Where `place` is on the picture, if the camera can see it.
fn shown(tree: &Tree, frame: Frame, place: Vec3, full_until: Option<f32>) -> Option<Shown> {
    let camera = tree.camera();
    let (wide, high) = (frame.size.0.max(1) as f32, frame.size.1.max(1) as f32);
    let matrix = camera.matrix(wide / high);
    let [x, y, z, w] = matrix.apply([place.x, place.y, place.z, 1.0]);
    // Too near or behind, and too far.
    if !(w > 0.0 && z >= 0.0 && z <= w) {
        return None;
    }
    let size = match (full_until, camera.view) {
        (Some(full), View::Deep(_)) => {
            let distance = (place - camera.at).length().max(1e-6);
            (full / distance).clamp(0.0, 1.0)
        }
        _ => 1.0,
    };
    let at = (
        (x / w * 0.5 + 0.5) * wide / frame.scale,
        (0.5 - y / w * 0.5) * high / frame.scale,
    );
    (at.0.is_finite() && at.1.is_finite()).then_some(Shown { at, size })
}

impl Tree {
    /// Whether something drawn is between the camera and `place`, other than `node` and what is
    /// in it. See-through things do not count.
    fn covered(&self, place: Vec3, node: Option<Id>) -> bool {
        let camera = self.camera();
        let to = match camera.view {
            View::Deep(_) => place - camera.at,
            View::Flat(_) => {
                let ahead = (camera.target - camera.at).unit_or(Vec3::new(0.0, 0.0, -1.0));
                ahead * (place - camera.at).dot(ahead)
            }
        };
        let distance = to.length();
        let ray = Ray {
            from: place - to,
            along: to.unit_or(Vec3::new(0.0, 0.0, -1.0)),
        };
        // A place on a surface is not behind it, though numbers are not exact.
        let most = distance * 0.995;
        let within = |mut id: Id| {
            while let Some(item) = self.item(id) {
                if Some(id) == node {
                    return true;
                }
                match item.parent {
                    Some(parent) => id = parent,
                    None => break,
                }
            }
            false
        };
        self.items().any(|(id, item)| {
            item.visible
                && !item.material.see_through()
                && item.mesh.is_some()
                && !(node.is_some() && within(id))
                && self.met(item, ray, most).is_some()
        })
    }
}
