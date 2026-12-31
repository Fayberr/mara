//! Walking the tree in paint order to build the scene and the hit list.
//!
//! Both come out of one walk, so hit testing sees exactly the order, transforms
//! and clips that painting used.

mod brush;
mod canvas;
mod fragment;
mod geom;
mod layers;
mod ops;
mod popup;
mod ramp;
mod sticky;
mod text;
mod video;

pub use canvas::Painter;
pub(crate) use fragment::Fragment;
pub(crate) use geom::{as_affine, local_transform, project_rect, snap_width};
pub(crate) use layers::transform_path;

use crate::overlay::Anchor;
use crate::overlay::popup::PopupLayer;
use crate::scroll::{self, bar::BarPart};
use crate::style::Background;
use crate::text::TextSystem;
use crate::tree::{NodeId, Tree};
use fragment::{Geometry, blend_over, build, visual_bounds};
use geom::{physical_affine, physical_homography};
use layers::{PaddingClip, device_clip, effect_layer, filter_reach, needs_layer};
use mara_scene::{Clip, FillRule, Filter, Layer, Op, Path, RectOp, Scene, Shape};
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
    /// The nearest scroll container above, which sticky elements stick to.
    scroller: Option<sticky::Scrolled>,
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
    /// While painting a popup: everything it covers, shadows included.
    ink: Option<Rect>,
    /// Sticky elements waiting to be painted above what scrolls beneath them.
    held: Vec<(NodeId, Place)>,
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
    let mut walker = Walker {
        tree,
        text,
        scale,
        ops,
        drawn: vec![Rect::ZERO],
        display: DisplayList::default(),
        built: 0,
        videos: Vec::new(),
        ink: None,
        held: Vec::new(),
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
        scroller: None,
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
    let popups = walker.overlays(place, viewport, previous, clear);
    walker.hide_unseen_videos();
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
        }
        popups
    }

    /// The overlay scrollbars of a scroll container, above its content.
    fn scrollbars(&mut self, id: NodeId, (rect, unscrolled): (Rect, Rect), place: Place) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        let Some(scroller) = &node.scroller else {
            return;
        };
        if scroller.alpha <= 0.0 || !node.computed.paint.scrollbar {
            return;
        }
        let l = &node.layout;
        let border = Insets::new(l.border.top, l.border.right, l.border.bottom, l.border.left);
        let overflow = node.computed.layout.overflow;
        let (alpha, color) = (scroller.alpha, node.inherited.text.color);
        let hittable = node.inherited.pointer_events;
        let axes = [
            (
                true,
                overflow.y == Overflow::Scroll,
                scroller.hover_vertical,
            ),
            (
                false,
                overflow.x == Overflow::Scroll,
                scroller.hover_horizontal,
            ),
        ];
        let bars: Vec<(scroll::bar::Bar, bool)> = axes
            .into_iter()
            .filter(|&(_, scrolls, _)| scrolls)
            .filter_map(|(vertical, _, hovered)| {
                let held = hovered || scroller.drag.is_some_and(|d| d.vertical == vertical);
                scroll::bar::bar(
                    vertical,
                    rect.size(),
                    border,
                    node.scroll,
                    node.scroll_max,
                    held,
                )
                .map(|bar| (bar, held))
            })
            .collect();
        for (bar, held) in bars {
            let thumb = self.snap(bar.thumb.translate(unscrolled.origin()), place.shift);
            let strength = if held { 0.55 } else { 0.35 };
            let mut op = RectOp::new(
                Shape::rounded(thumb, thumb.width.min(thumb.height) * 0.5),
                color.with_alpha(color.a * strength * alpha),
            );
            op.transform = physical_affine(place.affine, self.scale, !place.moving);
            self.ops.push(Op::Rect(op));
            self.add(
                place
                    .affine
                    .transform_rect(bar.thumb.translate(rect.origin())),
            );
            let Some(inverse) = place.hit.inverse().filter(|_| hittable) else {
                continue;
            };
            let vertical = bar.vertical;
            for (area, part) in [
                (bar.track, BarPart::Track { vertical }),
                (bar.thumb, BarPart::Thumb { vertical }),
            ] {
                self.display.items.push(HitItem {
                    node: id,
                    shape: Shape::rect(area.translate(rect.origin())),
                    forward: place.hit,
                    inverse,
                    clip: place.clip,
                    part: Some(part),
                });
            }
        }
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
        let flow_ops = self.ops.split_off(mark.0);
        let flow_items = self.display.items.split_off(mark.1);
        let above = raised.partition_point(|entry| entry.z < 0);
        // Neighbours cut the same way share their clip layers, so that a
        // hundred raised rows do not open a hundred of them.
        for run in raised[..above].chunk_by(|a, b| a.clips == b.clips) {
            self.raised(run);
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
        for entry in run {
            self.node(entry.node, entry.place, &mut Vec::new(), &mut Vec::new());
        }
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
        let (z_index, rare) = self.tree.nodes.get(id).map_or((None, false), |n| {
            (n.computed.paint.z_index, n.computed.paint.rare.is_some())
        });
        match z_index {
            Some(z) => {
                raised.push(ZEntry {
                    node: id,
                    z,
                    place,
                    clips: clips.clone(),
                });
                None
            }
            // Only a node with rare paint properties can be sticky.
            None => match rare.then(|| self.hold(id, &place)).flatten() {
                Some(reach) => reach,
                None => self.node(id, place, raised, clips),
            },
        }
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

    /// Paints one node and what is in it. Returns what that may reach.
    fn node(
        &mut self,
        id: NodeId,
        mut place: Place,
        raised: &mut Vec<ZEntry>,
        clips: &mut Vec<PendingClip>,
    ) -> Option<Rect> {
        match self.stick(id, &place) {
            None => self.boxed(id, place, raised, clips),
            Some(stuck) => {
                place.shift = stuck.shift;
                let reach = self.boxed(id, place, raised, clips);
                reach.map(|area| stuck.travel.widen(area))
            }
        }
    }

    /// Paints a node at `place`, its own sticking already counted in.
    fn boxed(
        &mut self,
        id: NodeId,
        mut place: Place,
        raised: &mut Vec<ZEntry>,
        clips: &mut Vec<PendingClip>,
    ) -> Option<Rect> {
        let s = self.scale;
        let suppress_chrome = place.covered_by_text.is_some() && self.has_text_descendant(id);
        let system = &mut *self.text;
        let Some(node) = self.tree.nodes.get_mut(id) else {
            return Some(Rect::ZERO);
        };
        if node.suppressed {
            return Some(Rect::ZERO);
        }
        let layout = node.layout;
        let unscrolled = Rect::new(
            place.origin.x + layout.location.x,
            place.origin.y + layout.location.y,
            layout.size.width,
            layout.size.height,
        );
        // Where the box is on screen, for hit testing, culling and transforms.
        let lag = Point::new(-place.shift.x / s, -place.shift.y / s);
        let rect = unscrolled.translate(lag);
        // Nothing in it changed and all of it is out of view.
        if let Some(reach) = node.reach {
            let reach = reach.translate(rect.origin());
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
        // What moves the picture away from the layout, for the reach.
        let mut shift = Point::ZERO;
        let mut own_transform = None;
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
        let geometry = Geometry::new(
            unscrolled,
            &layout,
            s,
            !place.moving,
            selection_surface,
            place.covered_by_text.is_some(),
            suppress_chrome,
        );

        let mut projection = None;
        let transformed = node.computed.paint.has_transform();
        if transformed {
            let local = local_transform(&node.computed.paint, rect);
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

        if let Some(ink) = &mut self.ink {
            let mut area = popup::shadowed(rect, &node.computed.paint.shadows.0);
            if matches!(node.kind, crate::tree::NodeKind::Text(_))
                && let Some(list) = &node.inherited.look.shadows
            {
                area = area.union(popup::shadowed(rect, &list.0));
            }
            *ink = ink.union(place.affine.transform_rect(area));
        }

        let style = &node.computed.paint;
        let overflow = node.computed.layout.overflow;
        let clipping = overflow.x != Overflow::Visible || overflow.y != Overflow::Visible;
        let opacity = style.opacity;
        let z_index = style.z_index;
        // A stacking context of its own, as in CSS.
        let sticks = place.scroller.is_some() && style.sticky().is_some();
        let scrolls = crate::sticky::scrolls(node);
        let radius = style.radius;
        let smoothing = style.smoothing;
        let visible = node.inherited.visible;
        let hittable = visible && node.inherited.pointer_events;
        let reach = filter_reach(style);
        let has_backdrop = visible && style.has_backdrop();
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
        let layered = needs_layer(style, has_backdrop) || projection.is_some();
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
        if !on_screen && (clipping || has_own_clip) && !has_backdrop {
            let reach = moved(own_clip_logical.unwrap_or_else(|| bounds.outset(reach)));
            node.reach = Some(reach.translate(Point::new(-rect.x, -rect.y)));
            self.forget_subtree_leaves(id);
            return Some(reach);
        }
        // Children can add to this unless they are clipped to the box.
        let mut covered = Some(match own_clip_logical {
            Some(clip_bounds) if projection.is_none() => clip_bounds,
            _ => bounds.outset(reach),
        });

        let layer = (layered || has_own_clip).then(|| {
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
            if let Some(clip) = own_dev_clip {
                layer.clip = Some(clip);
            }
            layer
        });
        let (scroll, scroll_max) = (node.scroll, node.scroll_max);
        let border = Insets::new(
            layout.border.top,
            layout.border.right,
            layout.border.bottom,
            layout.border.left,
        );
        let clip_shape =
            clipping.then(|| PaddingClip::padding_box(rect, border, &node.computed.paint));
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
        let can_wrap_bg = visible
            && on_screen
            && !layered
            && !has_own_clip
            && clip_shape.is_some()
            && border == Insets::ZERO
            && radius != Corners::ZERO
            && !self
                .tree
                .nodes
                .get(id)
                .is_none_or(|n| n.layout_children.is_empty());
        if visible && on_screen {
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
            if let Some(fragment) = &node.fragment
                && !fragment.ops.is_empty()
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
                        _ => None,
                    }
                } else {
                    None
                };
                if let (Some(k), Some(shape)) = (wrap_idx, clip_shape) {
                    let mut bg_op = fragment.ops[k].clone();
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
                    for op in &fragment.ops {
                        let mut op = op.clone();
                        if matrix != Affine::IDENTITY {
                            match &mut op {
                                Op::PushLayer(layer) => {
                                    layer.bounds = matrix.transform_rect(layer.bounds);
                                    transform_filters(layer, matrix);
                                    if let Some(Clip::Shape(shape)) = &mut layer.clip {
                                        shape.rect = matrix.transform_rect(shape.rect);
                                    }
                                }
                                Op::PopLayer => {}
                                _ => ops::transform(&mut op, matrix),
                            }
                        }
                        self.ops.push(op);
                    }
                    self.add(place.affine.transform_rect(bounds));
                }
            }
        } else {
            self.tree.leaf.forget(id);
        }

        if let Some(node) = self.tree.nodes.get(id)
            && !node.bounds.is_empty()
        {
            let on_screen = geom::project_rect(place.hit, rect, rect);
            node.bounds.iter().for_each(|b| b.set(Some(on_screen)));
        }
        if hittable
            && !rect.is_empty()
            && let Some(inverse) = place.hit.inverse()
        {
            let shape = Shape::new(rect, radius, smoothing);
            self.display.items.push(HitItem {
                node: id,
                shape,
                forward: place.hit,
                inverse,
                clip: place.clip,
                part: None,
            });
        }

        if visible && on_screen {
            self.track_video(id);
        }

        let (children, inline_selection) = {
            let node = self.tree.nodes.get(id)?;
            let inline = if let crate::tree::NodeKind::Text(text) = &node.kind
                && let Some((from, to)) = node.selected
                && node.computed.meta.copy_text.is_none()
                && !text.content.boxes.is_empty()
            {
                let len = text.content.text.len();
                let indices: Vec<usize> = text.content.boxes.iter().map(|b| b.index).collect();
                Some((place.surface, from as usize, to as usize, len, indices))
            } else {
                None
            };
            (node.layout_children.clone(), inline)
        };
        if !children.is_empty() {
            let mut inside = place;
            inside.origin = unscrolled.origin();
            if scrolls {
                inside.scroller = Some(sticky::Scrolled {
                    id,
                    outer: unscrolled,
                    shift: place.shift,
                });
            }
            let held = self.held.len();
            let across = (
                unscrolled.x + border.left,
                unscrolled.right() - border.right,
            );
            let down = (
                unscrolled.y + border.top,
                unscrolled.bottom() - border.bottom,
            );
            inside.shift = Point::new(
                place.shift.x + scrolled(across, scroll.x, scroll_max.x, s),
                place.shift.y + scrolled(down, scroll.y, scroll_max.y, s),
            );
            let mut clip_start = None;
            if let Some((at, area, shape, outer)) = early_clip {
                if let Some(inverse) = place.hit.inverse() {
                    self.display.clips.push(HitClip {
                        geom: HitClipGeom::Shape(Shape::new(
                            shape.rect,
                            shape.radii,
                            shape.smoothing,
                        )),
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
                if let Some(inverse) = place.hit.inverse() {
                    self.display.clips.push(HitClip {
                        geom: HitClipGeom::Shape(Shape::new(
                            shape.rect,
                            shape.radii,
                            shape.smoothing,
                        )),
                        inverse,
                        parent: place.clip,
                    });
                    inside.clip = Some(self.display.clips.len() as u32 - 1);
                }
                let area = place.affine.transform_rect(shape.rect);
                inside.cull = place.cull.intersect(area).unwrap_or(Rect::ZERO);
                let outer = (unscrolled, place.shift);
                let layer = shape.layer(place.affine, border, outer, s, !place.moving);
                clip_start = Some((self.open(layer), area));
                clips.push(PendingClip {
                    shape,
                    affine: place.affine,
                    border,
                    outer,
                    moving: place.moving,
                });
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
            if scrolls {
                self.paint_held(held);
            }
            if !clipping && !has_own_clip {
                covered = covered.zip(below).map(|(a, b)| a.union(b));
            }
            if let Some((at, area)) = clip_start {
                self.close_clip(at, area);
                clips.pop();
            }
        }

        if visible && on_screen && place.covered_by_text.is_none() {
            let covered = geometry
                .rect
                .translate(Point::new(-place.shift.x, -place.shift.y));
            self.cover_selected(id, covered, radius, smoothing, place);
        }

        if visible && clipping {
            self.scrollbars(id, (rect, unscrolled), place);
        }

        place.clip = saved_clip;
        place.cull = saved_cull;

        if let Some(at) = layer_start {
            let inner = self.drawn.pop().unwrap_or(Rect::ZERO);
            if !layered {
                if self.ops.len() == at + 1 || own_clip_dev_bounds.is_empty() {
                    self.ops.truncate(at);
                    self.videos.truncate(videos_start);
                    return self.remember(id, covered.map(moved), rect);
                }
                let shown = own_clip_logical
                    .and_then(|c| inner.intersect(c))
                    .unwrap_or(Rect::ZERO);
                self.ops.push(Op::PopLayer);
                self.add(shown);
                return self.remember(id, covered.map(moved), rect);
            }
            // A backdrop effect shows even with nothing drawn on top.
            if opacity <= 0.0
                || (self.ops.len() == at + 1 && !has_backdrop)
                || (has_own_clip && own_clip_dev_bounds.is_empty())
            {
                self.ops.truncate(at);
                // Nothing of it shows, so its videos need no pictures.
                self.videos.truncate(videos_start);
                return self.remember(id, covered.map(moved), rect);
            }
            let mut area = if inner.is_empty() {
                inner
            } else {
                inner.outset(reach)
            };
            if has_backdrop {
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
            self.ops.push(Op::PopLayer);
            self.add(shown);
        }
        self.remember(id, covered.map(moved), rect)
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
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            self.tree.leaf.forget(id);
            if let Some(node) = self.tree.nodes.get(id) {
                stack.extend_from_slice(&node.layout_children);
            }
        }
    }

    /// Tints an element that is selected as a whole.
    fn cover_selected(
        &mut self,
        id: NodeId,
        rect: Rect,
        radius: Corners,
        smoothing: f32,
        place: Place,
    ) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        if node.selected.is_none() || node.computed.meta.copy_text.is_none() {
            return;
        }
        let radii = fragment::scale_corners(radius, self.scale);
        let mut op = RectOp::new(
            Shape::new(rect, radii, smoothing),
            node.inherited.look.selection_color(),
        );
        op.transform = physical_affine(place.affine, self.scale, !place.moving);
        self.ops.push(Op::Rect(op));
    }

    /// Stores what a subtree reaches, relative to the node.
    fn remember(&mut self, id: NodeId, reach: Option<Rect>, rect: Rect) -> Option<Rect> {
        if let Some(node) = self.tree.nodes.get_mut(id) {
            node.reach = reach.map(|r| r.translate(Point::new(-rect.x, -rect.y)));
        }
        reach
    }
}

/// Blurs and shadow offsets of a node's own layers follow its transform.
fn transform_filters(layer: &mut Layer, matrix: Affine) {
    if layer.filters.is_empty() {
        return;
    }
    let [a, b, c, d, _, _] = matrix.0;
    let grow = (a * d - b * c).abs().sqrt();
    layer.filters = layer
        .filters
        .iter()
        .map(|&filter| match filter {
            Filter::Blur(sigma) => Filter::Blur(sigma * grow),
            Filter::DropShadow {
                offset,
                blur,
                color,
            } => Filter::DropShadow {
                offset: Point::new(a * offset.x + c * offset.y, b * offset.x + d * offset.y),
                blur: blur * grow,
                color,
            },
            other => other,
        })
        .collect();
}

/// How many whole device pixels a scroll offset moves content, along one axis
/// of a box from `start` to `end`. At the end of the content it is measured
/// from the far edge, so the last row meets it exactly.
fn scrolled((start, end): (f32, f32), offset: f32, max: f32, scale: f32) -> f32 {
    if offset <= 0.0 {
        0.0
    } else if offset >= max - 0.5 / scale {
        ((end + max) * scale).round() - (end * scale).round()
    } else {
        ((start + offset) * scale).round() - (start * scale).round()
    }
}
