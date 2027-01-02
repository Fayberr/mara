//! Walking the tree in paint order to build the scene and the hit list.
//!
//! Both come out of one walk, so hit testing sees exactly the order, transforms
//! and clips that painting used.

mod brush;
mod canvas;
mod contour;
#[cfg(feature = "effects")]
mod effects;
mod fragment;
mod frame;
mod gap_lines;
mod geom;
mod layers;
mod masks;
mod moved_brush;
mod ops;
mod outline;
mod oval;
mod popup;
mod ramp;
mod rim;
mod scrollbars;
mod shared;
mod sticky;
mod text;
mod tiles;
mod video;

pub(crate) use canvas::Drawing;
pub use canvas::{
    DrawGroup, DrawImage, DrawText, Fill, Painter, PathText, PathTextSide, Pattern, TextSide,
    TextSize, text_on_path,
};
pub(crate) use contour::Contour;
pub(crate) use fragment::{Fragment, scale_corners};
pub(crate) use geom::{as_affine, local_transform, project_rect, snap_width};
pub(crate) use layers::transform_path;
#[cfg(feature = "export")]
pub(crate) use ops::scale_for_export;
#[cfg(feature = "pdf")]
pub(crate) use ops::{stroke_reach, transform};
pub(crate) use shared::{SharedPaint, shared_paint};

#[cfg(feature = "effects")]
use crate::effect::EffectSlot;
use crate::element::BoxLayout;
use crate::overlay::Anchor;
use crate::overlay::popup::PopupLayer;
use crate::scroll::bar::BarPart;
use crate::style::Background;
use crate::text::BoxAlign;
use crate::text::TextSystem;
use crate::tree::{NodeId, Tree};
use fragment::{Geometry, blend_over, build, visual_bounds};
use geom::{physical_affine, physical_homography};
use layers::{PaddingClip, device_clip, effect_layer, filter_reach, filters_fill, needs_layer};
use mara_scene::{Brush, Clip, FillRule, Layer, Op, Path, RectOp, Scene, Shape};
use mara_types::{Affine, Color, Corners, Homography, Insets, Point, Rect, Size};
use popup::PopupRoot;
use std::sync::Arc;
use taffy::style::Overflow;

/// One hittable box, in paint order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HitItem {
    pub node: NodeId,
    /// Before transforms, in logical window pixels.
    pub shape: Shape,
    /// From `shape`'s space to the window.
    pub forward: Homography,
    pub inverse: Homography,
    pub clip: Option<u32>,
    /// Set for the parts of a scrollbar, which belong to their container.
    pub part: Option<BarPart>,
}

#[derive(Clone, Debug)]
pub(crate) enum HitClipGeom {
    Shape(Shape),
    Path(Arc<Path>, FillRule),
}

#[derive(Clone, Debug)]
pub(crate) struct HitClip {
    pub geom: HitClipGeom,
    pub inverse: Homography,
    pub parent: Option<u32>,
}

impl HitClip {
    pub(crate) fn contains(&self, point: Point) -> bool {
        match &self.geom {
            HitClipGeom::Shape(shape) => shape.contains(point),
            HitClipGeom::Path(path, rule) => path.contains(point, *rule),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct DisplayList {
    pub items: Vec<HitItem>,
    pub clips: Vec<HitClip>,
}

/// Where a node's parent put it.
#[derive(Clone, Copy)]
struct Place {
    /// The parent's content box origin before any scrolling.
    origin: Point,
    /// Device pixels the content here has scrolled. Everything is laid out and
    /// snapped to pixels unscrolled and then moved by this, so a scroll step
    /// moves every box by the same whole number of pixels.
    shift: Point,
    /// Into the space of the current layer.
    affine: Affine,
    /// Into the window.
    hit: Homography,
    clip: Option<u32>,
    /// Visible area in the current layer's space.
    cull: Rect,
    /// Inside something that is being animated across pixels.
    moving: bool,
    /// Effective opaque background color behind this node.
    surface: Color,
    /// When inside an inline element covered by an ancestor `rich_text`
    /// selection, holds the surface behind that selection band.
    covered_by_text: Option<Color>,
}

/// A clip between a stacking context and a descendant with a `z_index`.
#[derive(Clone, Copy, PartialEq)]
struct PendingClip {
    shape: PaddingClip,
    affine: Affine,
    border: Insets,
    outer: (Rect, Point),
    moving: bool,
}

struct ZEntry {
    node: NodeId,
    z: i32,
    place: Place,
    clips: Vec<PendingClip>,
    /// The [`Walker::view`] it was found in.
    view: Option<Rect>,
}

struct Walker<'a> {
    tree: &'a mut Tree,
    text: &'a mut TextSystem,
    scale: f32,
    ops: Vec<Op>,
    /// Union of what has been drawn, per open layer.
    drawn: Vec<Rect>,
    display: DisplayList,
    built: u64,
    /// Videos whose pictures are on screen.
    videos: Vec<NodeId>,
    /// Elements on screen with effects that have a running time.
    #[cfg(feature = "effects")]
    timed: Vec<NodeId>,
    /// The depths in `drawn` at which layers wait to change all of the group around them.
    clearing: Vec<usize>,
    /// While painting a popup: everything it covers, shadows included.
    ink: Option<Rect>,
    /// The view of the nearest scroll container above, inside its border, in
    /// device pixels on screen. Sticky elements are held in it. `None` while
    /// nothing in the window has ever been sticky.
    view: Option<Rect>,
    /// Sticky elements waiting to be painted above what scrolls beneath them.
    held: Vec<sticky::Held>,
    /// What takes the place of something else, see [`shared`].
    shared: shared::Moving,
    shared_paint: Option<&'static SharedPaint>,
    /// Reused while culling subtrees beside a leaf with a scheduled wakeup.
    culled: Vec<NodeId>,
}

const EVERYWHERE: Rect = Rect::new(-1.0e7, -1.0e7, 2.0e7, 2.0e7);

pub(crate) struct Painted {
    pub scene: Scene,
    pub display: DisplayList,
    pub fragments_built: u64,
    pub popups: Vec<PopupLayer>,
}

/// `ops` is the list of the previous scene, emptied, to fill again.
pub(crate) fn paint(
    tree: &mut Tree,
    text: &mut TextSystem,
    viewport: Size,
    scale: f32,
    clear: Color,
    previous: &[PopupLayer],
    ops: Vec<Op>,
) -> Painted {
    let root = tree.root;
    tree.forget_bounds();
    let shared_paint = tree.shared.paint;
    let mut walker = Walker {
        tree,
        text,
        scale,
        ops,
        drawn: vec![Rect::ZERO],
        display: DisplayList::default(),
        built: 0,
        videos: Vec::new(),
        #[cfg(feature = "effects")]
        timed: Vec::new(),
        clearing: Vec::new(),
        ink: None,
        view: None,
        held: Vec::new(),
        shared: shared::Moving::default(),
        shared_paint,
        culled: Vec::new(),
    };
    let mut place = Place {
        origin: Point::ZERO,
        shift: Point::ZERO,
        affine: Affine::IDENTITY,
        hit: Homography::IDENTITY,
        clip: None,
        cull: Rect::new(0.0, 0.0, viewport.width, viewport.height),
        moving: false,
        surface: clear,
        covered_by_text: None,
    };
    let popped = walker.tree.overlay_roots().into_iter().any(|r| {
        walker
            .tree
            .overlay_state(r)
            .is_some_and(|s| s.popup && !s.vanished)
    });
    if popped {
        // The pointer may then be outside the window, where nothing of the
        // window's own content is.
        walker.display.clips.push(HitClip {
            geom: HitClipGeom::Shape(Shape::rect(place.cull)),
            inverse: Homography::IDENTITY,
            parent: None,
        });
        place.clip = Some(0);
    }
    walker.context(&[root], place);
    if let Some(paint) = shared_paint {
        (paint.paint_lifted)(&mut walker, place);
    }
    let popups = walker.overlays(place, viewport, previous, clear);
    if shared_paint.is_some() {
        walker
            .tree
            .shared
            .note(std::mem::take(&mut walker.shared.seen));
        walker.tree.end_unseen();
    }
    walker.hide_unseen_videos();
    #[cfg(feature = "effects")]
    walker.keep_effects_running();
    let size = (
        (viewport.width * scale).round().max(0.0) as u32,
        (viewport.height * scale).round().max(0.0) as u32,
    );
    let scene = Scene::from_ops(size, clear, std::mem::take(&mut walker.ops));
    Painted {
        scene,
        display: walker.display,
        fragments_built: walker.built,
        popups,
    }
}

impl Walker<'_> {
    /// Paints each overlay above everything painted so far. Those that are
    /// popups go into scenes of their own.
    fn overlays(
        &mut self,
        window: Place,
        viewport: Size,
        previous: &[PopupLayer],
        clear: Color,
    ) -> Vec<PopupLayer> {
        let mut popups = Vec::new();
        let whole = Rect::new(0.0, 0.0, viewport.width, viewport.height);
        for root in self.tree.overlay_roots() {
            let Some(node) = self.tree.nodes.get(root) else {
                continue;
            };
            if node.suppressed {
                continue;
            }
            let exiting = node.exiting;
            let Some(state) = self.tree.overlay_state(root) else {
                continue;
            };
            let (options, position) = (state.options, state.position);
            let (popup, key) = (state.popup, state.key);
            if state.vanished {
                continue;
            }
            // An anchored overlay is only as large as its content, so what
            // covers the window for it is added here.
            if options.anchor != Anchor::Window {
                if let Some(scrim) = options.scrim.filter(|_| !exiting) {
                    let area = geom::snap_rect(whole, self.scale);
                    self.ops
                        .push(Op::Rect(RectOp::new(Shape::rect(area), scrim)));
                }
                if options.modal && !exiting {
                    self.display.items.push(HitItem {
                        node: root,
                        shape: Shape::rect(whole),
                        forward: Homography::IDENTITY,
                        inverse: Homography::IDENTITY,
                        clip: None,
                        part: None,
                    });
                }
            }
            if popup && options.anchor != Anchor::Window {
                let popup = PopupRoot {
                    root,
                    key,
                    position,
                    passive: options.passive,
                };
                let before = previous.iter().find(|p| p.info.id == key);
                popups.extend(self.popup(popup, window, clear, before));
                continue;
            }
            let mut place = window;
            place.origin = position;
            self.context(&[root], place);
            if let Some(paint) = self.shared_paint {
                (paint.paint_lifted)(self, place);
            }
        }
        popups
    }

    /// Snaps a box given before scrolling to device pixels.
    fn snap(&self, unscrolled: Rect, shift: Point) -> Rect {
        geom::snap_rect(unscrolled, self.scale).translate(Point::new(-shift.x, -shift.y))
    }

    fn add(&mut self, area: Rect) {
        if let Some(top) = self.drawn.last_mut() {
            *top = top.union(area);
        }
    }

    fn open(&mut self, layer: Layer) -> usize {
        self.ops.push(Op::PushLayer(layer));
        self.drawn.push(Rect::ZERO);
        self.ops.len() - 1
    }

    /// Paints `children` as one stacking context: negative `z_index` below the
    /// flow, the rest above it. Returns what they reach, if it can be told.
    fn context(&mut self, children: &[NodeId], place: Place) -> Option<Rect> {
        let mark = (self.ops.len(), self.display.items.len());
        let held = self.held.len();
        let seen = self.shared.seen.len();
        let mut raised = Vec::new();
        let mut clips = Vec::new();
        let mut reach = Some(Rect::ZERO);
        for &child in children {
            let inner = self.child(child, place, &mut raised, &mut clips);
            reach = reach.zip(inner).map(|(a, b)| a.union(b));
        }
        // Above the flow, and below what is raised over it.
        self.paint_held(held);
        if raised.is_empty() {
            return reach;
        }
        // Stable, so equal values keep tree order.
        raised.sort_by_key(|entry: &ZEntry| entry.z);
        let flow_seen = self.shared.seen.len();
        let flow_ops = self.ops.split_off(mark.0);
        let flow_items = self.display.items.split_off(mark.1);
        let above = raised.partition_point(|entry| entry.z < 0);
        // Neighbours cut the same way share their clip layers, so that a
        // hundred raised rows do not open a hundred of them.
        for run in raised[..above].chunk_by(|a, b| a.clips == b.clips) {
            self.raised(run);
        }
        if seen != flow_seen {
            self.shared
                .moved_down(seen..flow_seen, self.ops.len() - mark.0);
        }
        self.ops.extend(flow_ops);
        self.display.items.extend(flow_items);
        for run in raised[above..].chunk_by(|a, b| a.clips == b.clips) {
            self.raised(run);
        }
        // Raised elements are painted out of place, so nothing above them can
        // be skipped as a whole.
        None
    }

    /// Paints raised elements that are cut by the same clips.
    fn raised(&mut self, run: &[ZEntry]) {
        let clips = run.first().map_or(&[][..], |entry| &entry.clips);
        let open: Vec<(usize, Rect)> = clips
            .iter()
            .map(|clip| {
                let layer = clip.shape.layer(
                    clip.affine,
                    clip.border,
                    clip.outer,
                    self.scale,
                    !clip.moving,
                );
                let area = clip.affine.transform_rect(clip.shape.rect);
                (self.open(layer), area)
            })
            .collect();
        let view = self.view;
        for entry in run {
            self.view = entry.view;
            self.node_stuck(entry.node, entry.place);
        }
        self.view = view;
        for (at, area) in open.into_iter().rev() {
            self.close_clip(at, area);
        }
    }

    fn child(
        &mut self,
        id: NodeId,
        place: Place,
        raised: &mut Vec<ZEntry>,
        clips: &mut Vec<PendingClip>,
    ) -> Option<Rect> {
        self.node(id, &place, raised, clips, true)
    }

    /// Opens a clip around the content of a box, for painting and for hits.
    fn cut(
        &mut self,
        shape: PaddingClip,
        border: Insets,
        outer: (Rect, Point),
        place: Place,
        inside: &mut Place,
        clips: &mut Vec<PendingClip>,
    ) -> (usize, Rect) {
        if let Some(inverse) = place.hit.inverse() {
            self.display.clips.push(HitClip {
                geom: shape.hit(),
                inverse,
                parent: inside.clip,
            });
            inside.clip = Some(self.display.clips.len() as u32 - 1);
        }
        let area = place.affine.transform_rect(shape.rect);
        inside.cull = inside.cull.intersect(area).unwrap_or(Rect::ZERO);
        let layer = shape.layer(place.affine, border, outer, self.scale, !place.moving);
        clips.push(PendingClip {
            shape,
            affine: place.affine,
            border,
            outer,
            moving: place.moving,
        });
        (self.open(layer), area)
    }

    fn close_clip(&mut self, at: usize, area: Rect) {
        let inner = self.drawn.pop().unwrap_or(Rect::ZERO);
        if self.ops.len() == at + 1 {
            self.ops.pop();
            return;
        }
        let shown = inner.intersect(area).unwrap_or(Rect::ZERO);
        self.ops.push(Op::PopLayer);
        self.add(shown);
    }

    /// Paints one node and what is in it, with its own sticking already counted
    /// into `place`. Returns what that may reach.
    #[inline(never)]
    fn node(
        &mut self,
        id: NodeId,
        place: &Place,
        raised: &mut Vec<ZEntry>,
        clips: &mut Vec<PendingClip>,
        defer: bool,
    ) -> Option<Rect> {
        // Most of a long list ends here, so it is kept apart from all that painting needs.
        let Some(node) = self.tree.nodes.get(id) else {
            return Some(Rect::ZERO);
        };
        if defer {
            if let Some(z) = node.computed.paint.z_index {
                raised.push(ZEntry {
                    node: id,
                    z,
                    place: *place,
                    clips: clips.clone(),
                    view: self.view,
                });
                return None;
            }
            // Only a node with rare paint properties can be sticky.
            if node.computed.paint.rare.is_some() {
                if let Some(reach) = self.hold(id, place) {
                    return reach;
                }
                // The node was present when checking its paint properties.
                return self.node(id, place, raised, clips, false);
            }
        }
        if node.suppressed {
            return Some(Rect::ZERO);
        }
        // Nothing in it changed and all of it is out of view.
        if let Some(reach) = node.reach {
            let at = node.layout.location;
            let reach = reach.translate(Point::new(
                place.origin.x + at.x - place.shift.x / self.scale,
                place.origin.y + at.y - place.shift.y / self.scale,
            ));
            if place
                .affine
                .transform_rect(reach)
                .intersect(place.cull)
                .is_none()
            {
                self.forget_subtree_leaves(id);
                return Some(reach);
            }
        }
        self.node_in_view(id, *place, raised, clips)
    }

    #[inline(never)]
    fn node_in_view(
        &mut self,
        id: NodeId,
        mut place: Place,
        raised: &mut Vec<ZEntry>,
        clips: &mut Vec<PendingClip>,
    ) -> Option<Rect> {
        let s = self.scale;
        let suppress_chrome = place.covered_by_text.is_some() && self.has_text_descendant(id);
        let notch = self.tree.notch(id);
        let cut_to = self.tree.parts.mask(id);
        let system = &mut *self.text;
        let Some(node) = self.tree.nodes.get_mut(id) else {
            return Some(Rect::ZERO);
        };
        let motion = if node.listed { self.shared_paint } else { None };
        if let Some(paint) = motion
            && self.shared.lifts(id, node)
        {
            if (paint.lift)(self, id, place) {
                return None;
            }
            return self.node(id, &place, raised, clips, false);
        }
        let mut layout = node.layout;
        let mut unscrolled = Rect::new(
            place.origin.x + layout.location.x,
            place.origin.y + layout.location.y,
            layout.size.width,
            layout.size.height,
        );
        // Where the box is on screen, for hit testing, culling and transforms.
        let lag = Point::new(-place.shift.x / s, -place.shift.y / s);
        let mut rect = unscrolled.translate(lag);
        // What moves the picture away from the layout, for the reach.
        let mut shift = Point::ZERO;
        let mut own_transform = None;
        place.moving |= node.driven;
        if let Some(anim) = &node.anim {
            place.moving |= anim.moves();
            // A glide shifts the picture toward where layout has put it.
            let offset = anim.offset();
            shift = offset;
            if offset != Point::ZERO {
                let shift = Affine::translate(offset.x, offset.y);
                place.affine = place.affine * shift;
                place.hit = place.hit * Homography::from(shift);
            }
        }
        if !suppress_chrome
            && let Some(Background::Color(c)) = &node.computed.paint.bg
            && c.a > 0.0
        {
            place.surface = blend_over(*c, place.surface);
        }
        let selection_surface = place
            .covered_by_text
            .or_else(|| node.selected.is_some().then_some(place.surface));
        let mut projection = None;
        let transformed = node.computed.paint.has_transform();
        if transformed {
            let (local, hide) = geom::node_transform(&node.computed.paint, rect);
            if hide {
                node.reach = None;
                self.forget_subtree_leaves(id);
                return Some(Rect::ZERO);
            }
            own_transform = Some(local);
            place.hit = place.hit * local;
            match as_affine(local) {
                Some(affine) => place.affine = place.affine * affine,
                None => {
                    projection = Some(Homography::from(place.affine) * local);
                    place.affine = Affine::IDENTITY;
                    place.cull = EVERYWHERE;
                }
            }
        }

        // A plain shift keeps the text exactly as it is laid out at rest.
        let shifted = projection.is_none() && ops::is_translation(place.affine);
        let geometry = Geometry::new(
            unscrolled,
            &layout,
            s,
            !place.moving || shifted,
            selection_surface,
            place.covered_by_text.is_some(),
            suppress_chrome,
        );
        let mut geometry = match notch {
            Some(notch) => geometry.notched(unscrolled, notch),
            None => geometry,
        };
        let (mut morph, notes) = (None, self.shared.seen.len());
        let start = self.ops.len();
        if let Some(paint) = motion {
            let mut at = shared::At {
                place,
                layout,
                unscrolled,
                lag,
                geometry,
            };
            morph = (paint.enter)(&mut self.shared, id, node, self.tree.shared.now, &mut at, s);
            if morph.is_some() {
                place = at.place;
                (layout, unscrolled, geometry) = (at.layout, at.unscrolled, at.geometry);
                rect = unscrolled.translate(lag);
            }
        }
        let quiet = self.shared.is_quiet();
        // Painted by itself, so nothing in it can be above or below what is outside.
        let apart = motion.is_some() && (quiet || morph.is_some());

        if let Some(ink) = &mut self.ink {
            let mut area = popup::shadowed(rect, &node.computed.paint.shadows.0);
            if matches!(node.kind, crate::tree::NodeKind::Text(_))
                && let Some(list) = &node.inherited.look.shadows
            {
                area = area.union(popup::shadowed(rect, &list.0));
            }
            if let Some(outline) = node.computed.paint.outline() {
                area = area.union(rect.outset(outline.reach()));
            }
            if let Some(frame) = node.computed.paint.frame() {
                area = area.union(rect.outset(frame.outset.max(0.0)));
            }
            // A drawing is not kept to its box.
            if let crate::tree::NodeKind::Canvas { area: drawn, .. } = &node.kind {
                let content = geometry.content.translate(lag);
                area = area.union(drawn.translate(content.origin()));
            }
            *ink = ink.union(place.affine.transform_rect(area));
        }

        let style = &node.computed.paint;
        let overflow = node.computed.layout.overflow;
        let clipping = overflow.x != Overflow::Visible || overflow.y != Overflow::Visible;
        let clip_children = clipping
            || (!node.layout_children.is_empty() && video::clips_placeholder(&node.kind, style));
        let opacity = style.opacity;
        let z_index = style.z_index;
        // A stacking context of its own, as in CSS.
        let sticks = self.view.is_some() && style.sticky().is_some();
        let radius = style.radius;
        let oval = style.odd_contour(rect, 1.0);
        let bent = style.is_bent();
        let smoothing = style.smoothing;
        let visible = node.inherited.visible;
        let hittable = visible && node.inherited.pointer_events;
        let reach = filter_reach(style);
        #[cfg(feature = "effects")]
        let over = visible
            .then(|| style.effect(EffectSlot::Over).cloned())
            .flatten();
        #[cfg(feature = "effects")]
        let box_shape = {
            let by = Point::new(-place.shift.x, -place.shift.y);
            Shape::new(
                geometry.rect.translate(by),
                scale_corners(radius, s),
                smoothing,
            )
        };
        // An effect reaches further where it is scaled up, as all it paints does.
        #[cfg(feature = "effects")]
        let spread = over.as_ref().map_or(reach, |effect| {
            reach + effect.distance() * effects::growth(place.affine)
        });
        #[cfg(feature = "effects")]
        let reach = over
            .as_ref()
            .map_or(reach, |effect| spread.max(reach + effect.distance()));
        #[cfg(not(feature = "effects"))]
        let spread = reach;
        let has_backdrop = visible && style.has_backdrop();
        let fills = visible && filters_fill(style);
        #[cfg(feature = "effects")]
        let fills = fills || over.is_some();
        let outlined = !suppress_chrome && visible && style.outline().is_some();
        let own_clip_def = style.clip().cloned();
        let own_clip = own_clip_def.as_ref().and_then(|c| {
            let dev_rect = geometry
                .rect
                .translate(Point::new(-place.shift.x, -place.shift.y));
            let size = Size::new(dev_rect.width / s, dev_rect.height / s);
            if place.moving {
                return c.resolve(size);
            }
            // The layout box, seen from the painted one.
            let at = geometry.rect;
            let layout = Rect::new(
                unscrolled.x - at.x / s,
                unscrolled.y - at.y / s,
                unscrolled.width,
                unscrolled.height,
            );
            c.resolve_placed(size, layout)
        });
        // Where the clip's own coordinates start: with the painted box, so that
        // clicks follow what is seen.
        let clip_origin = if place.moving {
            rect.origin()
        } else {
            Point::new(
                (geometry.rect.x - place.shift.x) / s,
                (geometry.rect.y - place.shift.y) / s,
            )
        };
        let blend = style.blend;
        // Then it matters to its whole group, also where it draws nothing or is out of view.
        let clears = blend.clears_outside();
        let masked = style.mask_layers().is_some();
        let layered = needs_layer(style, has_backdrop) || projection.is_some() || cut_to.is_some();
        let has_own_clip = own_clip.is_some();
        let matrix = physical_affine(place.affine, s, !place.moving);
        let (own_dev_clip, own_clip_dev_bounds, own_clip_logical) = match &own_clip {
            Some(resolved) => {
                let dev_rect = geometry
                    .rect
                    .translate(Point::new(-place.shift.x, -place.shift.y));
                let to_device = matrix * Affine::new(s, 0.0, 0.0, s, dev_rect.x, dev_rect.y);
                let reuse = self.tree.clip_cache.get(&id);
                let (clip, dev_bounds) = device_clip(resolved, to_device, reuse);
                match &clip {
                    Clip::Path(arc, _) => {
                        self.tree.clip_cache.insert(id, arc.clone());
                    }
                    Clip::Shape(_) => {
                        self.tree.clip_cache.remove(&id);
                    }
                }
                let local_bounds = match resolved {
                    crate::style::ResolvedClip::Shape(shape) => shape.rect,
                    crate::style::ResolvedClip::Path(path, _) => {
                        path.bounds().unwrap_or(Rect::ZERO)
                    }
                };
                let win_bounds = if local_bounds.is_empty() {
                    Rect::ZERO
                } else {
                    place
                        .affine
                        .transform_rect(local_bounds.translate(clip_origin))
                };
                (Some(clip), dev_bounds, Some(win_bounds))
            }
            None => (None, Rect::ZERO, None),
        };
        let node = self.tree.nodes.get_mut(id)?;

        let content = geometry.content.translate(lag);
        let bounds = visual_bounds(node, rect, content, system, s);
        let on_screen = match own_clip_logical {
            Some(clip_bounds) if projection.is_none() => {
                clip_bounds.intersect(place.cull).is_some()
            }
            _ => place
                .affine
                .transform_rect(bounds.outset(reach))
                .intersect(place.cull)
                .is_some(),
        };
        // In the parent's space, after this node's own movement.
        let moved = move |area: Rect| {
            let area = match own_transform {
                Some(matrix) if !area.is_empty() => project_rect(matrix, area, EVERYWHERE),
                _ => area,
            };
            area.translate(shift)
        };
        // Nothing inside a clipping box can show outside it.
        if !on_screen && (clip_children || has_own_clip) && !has_backdrop && !fills && !clears {
            let reach = moved(own_clip_logical.unwrap_or_else(|| bounds.outset(reach)));
            node.reach = Some(reach.translate(Point::new(-rect.x, -rect.y)));
            self.forget_subtree_leaves(id);
            return Some(reach);
        }
        // Children can add to this unless they are clipped to the box.
        let mut covered = (!clears && morph.is_none()).then(|| match own_clip_logical {
            Some(clip_bounds) if projection.is_none() => clip_bounds,
            _ => bounds.outset(reach),
        });

        #[cfg(feature = "effects")]
        let (timed_start, live) = (
            self.timed.len(),
            self.live_effects(id, visible && on_screen),
        );
        #[cfg(feature = "effects")]
        let node = self.tree.nodes.get_mut(id)?;
        let mut layer = (layered || has_own_clip).then(|| {
            let area = if place.affine == Affine::IDENTITY {
                geom::snap_rect(unscrolled, s).translate(Point::new(-place.shift.x, -place.shift.y))
            } else {
                geom::snap_rect(place.affine.transform_rect(rect), s)
            };
            let mut layer = if layered {
                effect_layer(&node.computed.paint, area, s, has_backdrop)
            } else {
                Layer::new(own_clip_dev_bounds)
            };
            layer.projection = projection.map(|p| physical_homography(p, s));
            #[cfg(feature = "effects")]
            if let Some(backdrop) = &mut layer.backdrop
                && let Some(effect) = node.computed.paint.effect(EffectSlot::Behind)
            {
                effects::behind(backdrop, effect, box_shape, matrix, s, live);
            }
            #[cfg(feature = "effects")]
            if over.is_some() {
                // It changes only what is in the layer.
                layer.isolated = true;
            }
            if let Some(clip) = own_dev_clip {
                layer.clip = Some(clip);
            }
            layer
        });
        let (scroll, scroll_max, pulled) = (node.scroll, node.scroll_max, node.pulled());
        let border = Insets::new(
            layout.border.top,
            layout.border.right,
            layout.border.bottom,
            layout.border.left,
        );
        // The view: inside the room kept for scrollbars too.
        let frame = crate::layout::frame(&layout);
        let kept = frame != border;
        let clip_shape = clip_children.then(|| {
            let mut clip = PaddingClip::padding_box(rect, frame, &node.computed.paint);
            clip.exact = morph.is_some();
            if kept {
                clip.radii = Corners::ZERO;
                clip.down = Corners::ZERO;
                clip.bent = None;
            }
            clip
        });
        // The corners are those of the whole box, so they are cut on their own.
        let corners = (clip_children && kept)
            .then(|| PaddingClip {
                exact: morph.is_some(),
                ..PaddingClip::padding_box(rect, border, &node.computed.paint)
            })
            .filter(|clip| clip.radii != Corners::ZERO);
        // Renderers know a backdrop only with round corners. Another outline has to cut it, but
        // not what else is on the layer, so it gets one of its own below. With an effect on both
        // of them it stays on the layer, with those corners square.
        if bent
            && visible
            && on_screen
            && projection.is_none()
            && let Some(layer) = &mut layer
            && layer.opacity >= 1.0
            && layer.blend == mara_scene::BlendMode::Normal
            && layer.filters.is_empty()
            && layer.mask.is_none()
            && !masked
            && cut_to.is_none()
            && !has_own_clip
            && layer.backdrop.is_some()
        {
            let backdrop = layer.backdrop.take();
            let box_clip = PaddingClip::padding_box(rect, Insets::ZERO, &node.computed.paint);
            let outer = (unscrolled, place.shift);
            let mut below = box_clip.layer(place.affine, Insets::ZERO, outer, s, !place.moving);
            below.backdrop = backdrop;
            let area = place.affine.transform_rect(rect);
            self.ops.extend([Op::PushLayer(below), Op::PopLayer]);
            self.add(area);
        }
        let layer_start = layer.map(|layer| self.open(layer));
        let videos_start = self.videos.len();
        let saved_clip = place.clip;
        let saved_cull = place.cull;
        if let Some(resolved) = &own_clip {
            if let Some(inverse) = place.hit.inverse() {
                let geom = match resolved {
                    crate::style::ResolvedClip::Shape(shape) => {
                        let mut s = *shape;
                        s.rect = s.rect.translate(clip_origin);
                        HitClipGeom::Shape(s)
                    }
                    crate::style::ResolvedClip::Path(path, rule) => {
                        let by = Affine::translate(clip_origin.x, clip_origin.y);
                        let moved = transform_path(path, by);
                        HitClipGeom::Path(Arc::new(moved), *rule)
                    }
                };
                self.display.clips.push(HitClip {
                    geom,
                    inverse,
                    parent: place.clip,
                });
                place.clip = Some(self.display.clips.len() as u32 - 1);
            }
            if let Some(clip_bounds) = own_clip_logical
                && projection.is_none()
            {
                place.cull = place.cull.intersect(clip_bounds).unwrap_or(Rect::ZERO);
            }
        }

        let mut early_clip = None;
        // Where the picture of the content begins, and the background if that is in it.
        let (mut content_from, mut wrapped) = (usize::MAX, None);
        let mut fading = None;
        // The border, if it is to be painted over the content.
        let mut rim = Vec::new();
        let can_wrap_bg = visible
            && morph.is_none()
            && on_screen
            && !layered
            && !has_own_clip
            && clip_shape.is_some()
            && frame == Insets::ZERO
            && (radius != Corners::ZERO || oval.is_some())
            && !self
                .tree
                .nodes
                .get(id)
                .is_none_or(|n| n.layout_children.is_empty());
        if motion.is_some() {
            self.note(id, |seen, at| {
                seen.all.start = start;
                seen.chrome = at;
            });
        }
        if visible && on_screen && !quiet {
            let occluded = self.tree.leaf.window_occluded;
            let node = self.tree.nodes.get_mut(id)?;
            let behind = video::watch(&node.kind, occluded);
            let stale = node.paint_dirty
                || behind
                || node
                    .fragment
                    .as_ref()
                    .is_none_or(|f| f.geometry != geometry);
            if stale {
                let leaves = &mut self.tree.leaf;
                #[cfg(feature = "effects")]
                {
                    leaves.live = live;
                }
                let fills = self.tree.span_fills.get(&id).map_or(&[][..], |f| f);
                node.fragment = Some(build(node, id, geometry, &mut *self.text, leaves, fills));
                node.paint_dirty = false;
                self.built += 1;
            }
            if let Some(fragment) = &mut node.fragment
                && fragment.shift != place.shift
            {
                let by = Point::new(
                    fragment.shift.x - place.shift.x,
                    fragment.shift.y - place.shift.y,
                );
                ops::translate_all(&mut fragment.ops, by);
                fragment.shift = place.shift;
            }
            if morph.is_none()
                && let Some(fragment) = &node.fragment
                && !fragment.own().is_empty()
            {
                let matrix = physical_affine(place.affine, s, !place.moving);
                let [ma, mb, mc, md, _, _] = matrix.0;
                let axis_uniform =
                    mb == 0.0 && mc == 0.0 && ma > 0.0 && md > 0.0 && (ma - md).abs() <= 1e-4;
                // Wrap a borderless rounded `overflow: hidden` box's own
                // background inside its padding clip layer (removing its
                // duplicate rounded corner) so rim grouping covers background
                // and children together without a grey outline.
                let wrap_idx = if can_wrap_bg && axis_uniform {
                    let first_non_shadow = fragment
                        .ops
                        .iter()
                        .position(|op| !matches!(op, Op::Shadow(sh) if !sh.inset));
                    match first_non_shadow {
                        Some(k)
                            if fragment.ops.len() == k + 1
                                && matches!(
                                    &fragment.ops[k],
                                    Op::Rect(r) if r.transform == Affine::IDENTITY
                                        && r.shape.radii != Corners::ZERO
                                ) =>
                        {
                            Some(k)
                        }
                        // The same for an ellipse, whose background is a path.
                        Some(0)
                            if fragment.ops.len() == 1
                                && oval.is_some()
                                && matches!(
                                    &fragment.ops[0],
                                    Op::Path(p) if p.transform == Affine::IDENTITY
                                ) =>
                        {
                            Some(0)
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let (Some(k), Some(shape)) = (wrap_idx, clip_shape) {
                    let mut bg_op = match &fragment.ops[k] {
                        Op::Path(path) => {
                            let area = geometry.rect;
                            let shift = Point::new(-place.shift.x, -place.shift.y);
                            let brush = path.brush.clone();
                            Op::Rect(RectOp::new(Shape::rect(area.translate(shift)), brush))
                        }
                        op => op.clone(),
                    };
                    let shadows = (k > 0).then(|| fragment.ops[..k].to_vec());
                    if let Some(shadows) = shadows {
                        for mut op in shadows {
                            if matrix != Affine::IDENTITY {
                                ops::transform(&mut op, matrix);
                            }
                            self.ops.push(op);
                        }
                    }
                    let outer = (unscrolled, place.shift);
                    let layer = shape.layer(place.affine, border, outer, s, !place.moving);
                    let clip_bounds = layer.bounds;
                    let area = place.affine.transform_rect(shape.rect);
                    let at = self.open(layer);
                    early_clip = Some((at, area, shape, outer));
                    content_from = at;
                    wrapped = Some(at + 1);
                    if matrix != Affine::IDENTITY {
                        ops::transform(&mut bg_op, matrix);
                    }
                    if let Op::Rect(r) = &mut bg_op
                        && (r.shape.rect.x - clip_bounds.x).abs() <= 1e-2
                        && (r.shape.rect.y - clip_bounds.y).abs() <= 1e-2
                        && (r.shape.rect.width - clip_bounds.width).abs() <= 1e-2
                        && (r.shape.rect.height - clip_bounds.height).abs() <= 1e-2
                    {
                        r.shape.radii = Corners::ZERO;
                        r.shape.smoothing = 0.0;
                    }
                    self.ops.push(bg_op);
                    self.add(place.affine.transform_rect(bounds));
                } else {
                    let from = self.ops.len();
                    if motion.is_some() {
                        content_from = from + fragment.content_start();
                    }
                    self.ops.extend_from_slice(fragment.own());
                    if matrix != Affine::IDENTITY {
                        // Lines under a text stay with its letters.
                        let text = matches!(node.kind, crate::tree::NodeKind::Text(_));
                        let letters = if place.moving && shifted {
                            geom::glyph_steps(matrix)
                        } else {
                            matrix
                        };
                        for op in &mut self.ops[from..] {
                            let with_letters = text || matches!(op, Op::Glyphs(_));
                            ops::transform(op, if with_letters { letters } else { matrix });
                        }
                    }
                    // Cut along the inside of a round border, content would mix with what is
                    // behind the border. It goes beneath the border instead.
                    let curved = corners.or(clip_shape).is_some_and(|clip| clip.is_curved());
                    if curved
                        && motion.is_none()
                        && !node.layout_children.is_empty()
                        && fragment.content_start() == fragment.own().len()
                    {
                        let count = fragment::rim_ops(node, &geometry);
                        rim = self.ops.split_off(self.ops.len() - count);
                    }
                    self.add(place.affine.transform_rect(bounds));
                }
            }
        } else if !quiet {
            self.tree.leaf.forget(id);
        }
        if let Some(paint) = motion {
            match &morph {
                Some(morph) => {
                    let bounds = (visible && on_screen && !quiet).then_some(bounds);
                    fading = (paint.own)(self, id, morph, place, bounds);
                }
                None => {
                    self.note(id, |seen, at| {
                        seen.content.start = content_from.min(at);
                        seen.skip = wrapped;
                    });
                }
            }
            // Measures the content alone.
            self.drawn.push(Rect::ZERO);
            if visible && on_screen {
                self.add(place.affine.transform_rect(bounds));
            }
        }

        if let Some(node) = self.tree.nodes.get(id)
            && !node.bounds.is_empty()
            && !self.is_lifted()
        {
            let on_screen = geom::project_rect(place.hit, rect, rect);
            node.bounds.iter().for_each(|b| b.set(Some(on_screen)));
        }
        if hittable
            && !rect.is_empty()
            && let Some(inverse) = place.hit.inverse()
        {
            let shape = Shape::new(rect, radius, smoothing);
            let mut clip = place.clip;
            if let Some(oval) = &oval {
                // Items are kept for every box, so an oval one is cut to its shape instead
                // of having a larger one.
                let path = oval.path();
                self.display.clips.push(HitClip {
                    geom: HitClipGeom::Path(Arc::new(path), FillRule::NonZero),
                    inverse,
                    parent: place.clip,
                });
                clip = Some(self.display.clips.len() as u32 - 1);
            }
            self.display.items.push(HitItem {
                node: id,
                shape,
                forward: place.hit,
                inverse,
                clip,
                part: None,
            });
        }

        if visible && on_screen && !quiet {
            self.track_video(id);
        }

        let (children, inline_selection, is_table) = {
            let node = self.tree.nodes.get(id)?;
            let table = matches!(node.kind, crate::tree::NodeKind::Box(BoxLayout::Table));
            let inline = if let crate::tree::NodeKind::Text(text) = &node.kind
                && let Some((from, to)) = node.selected
                && node.computed.meta.copy_text.is_none()
                && !text.content.boxes.is_empty()
            {
                let len = text.content.text.len();
                let indices = text.content.boxes.iter().map(|b| {
                    // One beside the text is not on the band of its lines.
                    let beside = matches!(b.align, BoxAlign::StartSide | BoxAlign::EndSide);
                    if beside { usize::MAX } else { b.index }
                });
                let indices: Vec<usize> = indices.collect();
                Some((place.surface, from as usize, to as usize, len, indices))
            } else {
                None
            };
            (self.tree.placed_children(id).to_vec(), inline, table)
        };
        if !children.is_empty() {
            let mut children = children;
            if is_table && self.tree.tables.paints_backwards(id) {
                children.reverse();
            }
            if let Some(shape) = cut_to {
                children.retain(|&child| child != shape);
            }
            let mut inside = place;
            inside.origin = unscrolled.origin();
            if let Some(morph) = &morph {
                inside.origin = morph.origin;
                inside.affine = place.affine * morph.zoom;
                inside.hit = place.hit * Homography::from(morph.zoom);
            }
            // Cutting off and scrolling is what makes a scroll container.
            let (above, held) = (self.view, self.held.len());
            if clipping && self.tree.sticky {
                self.view = Some(sticky::view(unscrolled, frame, place.shift, s));
            }
            let across = (unscrolled.x + frame.left, unscrolled.right() - frame.right);
            let down = (unscrolled.y + frame.top, unscrolled.bottom() - frame.bottom);
            inside.shift = Point::new(
                place.shift.x
                    + scrolled(across, scroll.x, scroll_max.x, s)
                    + (pulled.x * s).round(),
                place.shift.y + scrolled(down, scroll.y, scroll_max.y, s) + (pulled.y * s).round(),
            );
            let (mut clip_start, mut corner_start) = (None, None);
            if let Some((at, area, shape, outer)) = early_clip {
                if let Some(inverse) = place.hit.inverse() {
                    self.display.clips.push(HitClip {
                        geom: shape.hit(),
                        inverse,
                        parent: place.clip,
                    });
                    inside.clip = Some(self.display.clips.len() as u32 - 1);
                }
                inside.cull = place.cull.intersect(area).unwrap_or(Rect::ZERO);
                clip_start = Some((at, area));
                clips.push(PendingClip {
                    shape,
                    affine: place.affine,
                    border,
                    outer,
                    moving: place.moving,
                });
            } else if let Some(shape) = clip_shape {
                let outer = (unscrolled, place.shift);
                if let Some(corners) = corners {
                    corner_start =
                        Some(self.cut(corners, border, outer, place, &mut inside, clips));
                }
                clip_start = Some(self.cut(shape, frame, outer, place, &mut inside, clips));
                // Raised elements are painted after the border and keep the clip along its inside.
                if !rim.is_empty()
                    && let Some((at, _)) = corner_start.or(clip_start)
                    && let Some(node) = self.tree.nodes.get(id)
                {
                    let middle = PaddingClip::to_middle(rect, border, &node.computed.paint);
                    let layer = middle.layer(place.affine, border, outer, s, !place.moving);
                    self.ops[at] = Op::PushLayer(layer);
                }
            }
            let lined = |node: &crate::tree::Node| {
                let paint = &node.computed.paint;
                paint.rare.is_some() && paint.gap_lines().is_some()
            };
            if visible && self.tree.nodes.get(id).is_some_and(lined) {
                let lines = self.gap_lines(id, inside);
                if !clip_children && !has_own_clip {
                    covered = covered.map(|area| area.union(lines));
                }
            }
            // The window is a context too, so nothing can sink below it.
            let below = if let Some((surface, from, to, len, ref indices)) = inline_selection {
                let mut below = Some(Rect::ZERO);
                for child in children {
                    let mut child_place = inside;
                    let order = self.tree.nodes.get(child).map(|n| n.layout.order as usize);
                    if let Some(at) = order.and_then(|i| indices.get(i).copied())
                        && at >= from
                        && (at < to || (to == len && at == len))
                    {
                        child_place.covered_by_text = Some(surface);
                    }
                    let inner = self.child(child, child_place, raised, clips);
                    below = below.zip(inner).map(|(a, b)| a.union(b));
                }
                below
            } else if layered
                || has_own_clip
                || transformed
                || z_index.is_some()
                || sticks
                || apart
                || id == self.tree.root
            {
                self.context(&children, inside)
            } else {
                let mut below = Some(Rect::ZERO);
                for child in children {
                    let inner = self.child(child, inside, raised, clips);
                    below = below.zip(inner).map(|(a, b)| a.union(b));
                }
                below
            };
            // A scroll container that is no context still keeps its sticky
            // elements to itself, so that what comes after it stays above them.
            if clipping {
                self.paint_held(held);
            }
            self.view = above;
            if !clip_children && !has_own_clip {
                covered = covered.zip(below).map(|(a, b)| a.union(b));
            }
            for (at, area) in [clip_start, corner_start].into_iter().flatten() {
                self.close_clip(at, area);
                clips.pop();
            }
        }
        self.ops.append(&mut rim);

        if let Some(paint) = motion {
            let area = self.drawn.pop().unwrap_or(Rect::ZERO);
            self.add(area);
            if let (Some(at), Some(morph)) = (fading, &morph) {
                let clip = clip_shape.map(|shape| (shape, frame, (unscrolled, place.shift)));
                (paint.close)(self, id, at, morph, place, clip);
            }
            let window = place.hit;
            self.note(id, |seen, at| {
                seen.content.end = at;
                seen.area = seen
                    .area
                    .union(shared::in_window(area, place.affine, window));
            });
        }

        if visible && on_screen && place.covered_by_text.is_none() {
            let covered = geometry
                .rect
                .translate(Point::new(-place.shift.x, -place.shift.y));
            self.cover_selected(id, covered, place);
        }

        if visible && clipping {
            self.scrollbars(id, unscrolled, rect, place);
        }
        if outlined && on_screen {
            self.outline(id, &geometry, place);
        }

        place.clip = saved_clip;
        place.cull = saved_cull;

        if let Some(at) = layer_start {
            let depth = self.drawn.len();
            let inner = self.drawn.pop().unwrap_or(Rect::ZERO);
            if !layered {
                if self.ops.len() == at + 1 || own_clip_dev_bounds.is_empty() {
                    self.ops.truncate(at);
                    self.videos.truncate(videos_start);
                    #[cfg(feature = "effects")]
                    self.timed.truncate(timed_start);
                    return self.remember(id, covered.map(moved), rect);
                }
                let shown = own_clip_logical
                    .and_then(|c| inner.intersect(c))
                    .unwrap_or(Rect::ZERO);
                self.ops.push(Op::PopLayer);
                self.add(shown);
                return self.remember(id, covered.map(moved), rect);
            }
            // A backdrop effect shows even with nothing drawn on top. Masks reach no further
            // than the box, which is out of view then.
            let hidden = opacity <= 0.0
                || (masked && !on_screen)
                || (self.ops.len() == at + 1 && !has_backdrop && !fills)
                || (has_own_clip && own_clip_dev_bounds.is_empty());
            let groups = self.clearing.iter().any(|&at| at >= depth);
            if groups {
                self.clearing.retain(|&at| at < depth);
            }
            if hidden {
                self.ops.truncate(at);
                if clears {
                    // Nothing of it is there, so nothing in common with what is below.
                    let mut layer = Layer::new(Rect::ZERO);
                    layer.blend = blend;
                    self.ops.push(Op::PushLayer(layer));
                    self.ops.push(Op::PopLayer);
                    self.clearing.push(self.drawn.len());
                }
                // Nothing of it shows, so its videos need no pictures.
                self.videos.truncate(videos_start);
                #[cfg(feature = "effects")]
                self.timed.truncate(timed_start);
                return self.remember(id, covered.map(moved), rect);
            }
            #[cfg(feature = "effects")]
            let inner = match &over {
                Some(effect) => {
                    self.ops
                        .push(effects::over(effect, box_shape, matrix, s, live));
                    inner.union(place.affine.transform_rect(rect))
                }
                None => inner,
            };
            let mut area = if inner.is_empty() {
                inner
            } else {
                inner.outset(spread)
            };
            if has_backdrop || fills {
                area = area.union(place.affine.transform_rect(rect));
            }
            // Edges that are whole pixels but for float error must stay so, or a
            // scrolled layer would grow and shrink by one.
            let mut device = Rect::from_ltrb(
                (area.x * s + 1.0 / 64.0).floor(),
                (area.y * s + 1.0 / 64.0).floor(),
                (area.right() * s - 1.0 / 64.0).ceil(),
                (area.bottom() * s - 1.0 / 64.0).ceil(),
            );
            if has_own_clip && projection.is_none() && reach == 0.0 {
                device = device.intersect(own_clip_dev_bounds).unwrap_or(Rect::ZERO);
            }
            let mut shown = area;
            if let Some(Op::PushLayer(layer)) = self.ops.get_mut(at) {
                layer.bounds = if area.is_empty() { Rect::ZERO } else { device };
                if let Some(matrix) = projection {
                    shown = project_rect(matrix, area, EVERYWHERE);
                } else if let Some(clip_bounds) = own_clip_logical {
                    shown = area.intersect(clip_bounds).unwrap_or(Rect::ZERO);
                }
            }
            if groups && let Some(inside) = self.ops.get_mut(at + 1..) {
                layers::spread_clearing(inside, device);
            }
            let filtered = |op: Option<&Op>| matches!(op, Some(Op::PushLayer(layer)) if !layer.filters.is_empty());
            if (masked || cut_to.is_some())
                && notes < self.shared.seen.len()
                && filtered(self.ops.get(at))
            {
                self.shared.inserted(notes, at);
            }
            if masked {
                self.mask(id, at, geometry, place);
            }
            if let Some(shape) = cut_to
                && masks::keep(at, &mut self.ops)
            {
                let mut inside = place;
                inside.origin = unscrolled.origin();
                self.drawn.push(Rect::ZERO);
                self.context(&[shape], inside);
                self.drawn.pop();
                self.ops.push(Op::PopLayer);
            }
            self.ops.push(Op::PopLayer);
            if clears {
                // What it draws keeps its bounds, and a layer around it takes those of the
                // group once they are known.
                if let Some(Op::PushLayer(layer)) = self.ops.get_mut(at) {
                    layer.blend = mara_scene::BlendMode::Normal;
                    layer.isolated = true;
                }
                let mut whole = Layer::new(device);
                whole.blend = blend;
                self.ops.insert(at, Op::PushLayer(whole));
                if notes < self.shared.seen.len() {
                    self.shared.inserted(notes, at);
                }
                self.ops.push(Op::PopLayer);
                self.clearing.push(self.drawn.len());
            }
            self.add(shown);
        }
        self.remember(id, covered.map(moved), rect)
    }

    /// Puts the masks of a node on its layer, which began at `at`.
    fn mask(&mut self, id: NodeId, at: usize, geometry: Geometry, place: Place) {
        let Some(node) = self.tree.nodes.get_mut(id) else {
            return;
        };
        let known = |f: &Fragment| f.geometry == geometry && !node.paint_dirty;
        if !node.inherited.visible && !node.fragment.as_ref().is_some_and(known) {
            // Then it has drawn nothing itself, while what is in it may be seen.
            let leaves = &mut self.tree.leaf;
            node.fragment = Some(build(node, id, geometry, &mut *self.text, leaves, &[]));
            node.paint_dirty = false;
            self.tree.leaf.forget(id);
        }
        let Some(fragment) = &node.fragment else {
            return;
        };
        let by = Point::new(
            fragment.shift.x - place.shift.x,
            fragment.shift.y - place.shift.y,
        );
        let to = physical_affine(place.affine, self.scale, !place.moving)
            * Affine::translate(by.x, by.y);
        masks::apply(fragment.masks(), to, at, &mut self.ops);
    }

    /// Whether `id` is a text node or contains one, distinguishing inline
    /// text pills from icons or color swatches.
    fn has_text_descendant(&self, id: NodeId) -> bool {
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            let Some(node) = self.tree.nodes.get(cur) else {
                continue;
            };
            if matches!(node.kind, crate::tree::NodeKind::Text(_)) {
                return true;
            }
            stack.extend_from_slice(&node.layout_children);
        }
        false
    }

    /// Clears scheduled wakeups for any leaves inside a culled subtree.
    fn forget_subtree_leaves(&mut self, root: NodeId) {
        if self.tree.leaf.wakes.is_empty() && self.tree.leaf.frames.is_empty() {
            return;
        }
        self.culled.push(root);
        while let Some(id) = self.culled.pop() {
            self.tree.leaf.forget(id);
            if let Some(node) = self.tree.nodes.get(id) {
                self.culled.extend_from_slice(&node.layout_children);
            }
        }
    }

    /// Tints an element that is selected as a whole.
    fn cover_selected(&mut self, id: NodeId, rect: Rect, place: Place) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        if node.selected.is_none() || node.computed.meta.copy_text.is_none() {
            return;
        }
        let color = node.inherited.look.selection_color();
        let contour = node.computed.paint.contour(rect, self.scale);
        let mut op = contour.fill(Brush::Solid(color));
        let matrix = physical_affine(place.affine, self.scale, !place.moving);
        ops::transform(&mut op, matrix);
        self.ops.push(op);
    }

    /// Stores what a subtree reaches, relative to the node.
    fn remember(&mut self, id: NodeId, reach: Option<Rect>, rect: Rect) -> Option<Rect> {
        if let Some(node) = self.tree.nodes.get_mut(id) {
            node.reach = reach.map(|r| r.translate(Point::new(-rect.x, -rect.y)));
            if node.listed {
                self.shared.finish(id, self.ops.len());
            }
        }
        reach
    }
}

/// How many whole device pixels a scroll offset moves content, along one axis
/// of a box from `start` to `end`. At the end of the content it is measured
/// from the far edge, so the last row meets it exactly. Right to left counts down from the
/// right edge.
fn scrolled((start, end): (f32, f32), offset: f32, max: f32, scale: f32) -> f32 {
    if offset < 0.0 {
        turned(start, end, offset, max, scale)
    } else if offset == 0.0 {
        0.0
    } else if offset >= max - 0.5 / scale {
        ((end + max) * scale).round() - (end * scale).round()
    } else {
        ((start + offset) * scale).round() - (start * scale).round()
    }
}

#[cold]
fn turned(start: f32, end: f32, offset: f32, max: f32, scale: f32) -> f32 {
    if -offset >= max - 0.5 / scale {
        geom::pixel((start - max) * scale) - geom::pixel(start * scale)
    } else {
        geom::pixel((end + offset) * scale) - geom::pixel(end * scale)
    }
}
