//! Painting an overlay that leaves the window into a scene of its own.

use super::geom::snap_rect;
use super::{EVERYWHERE, Place, Walker};
use crate::overlay::popup::PopupLayer;
use crate::tree::NodeId;
use mara_scene::host::{Popup, PopupKind};
use mara_scene::{Clip, Op, RectOp, Scene};
use mara_types::{Affine, Color, Corners, IntRect, Point, Rect};

/// Logical pixels around the content, so that an entrance animation of a few
/// pixels does not resize the popup window.
const SLACK: f32 = 4.0;
/// No popup window is larger than this on a side, in physical pixels.
const LARGEST: i32 = 8192;

pub(super) struct PopupRoot {
    pub root: NodeId,
    pub key: u64,
    pub position: Point,
    /// Never takes the pointer: tooltips.
    pub passive: bool,
}

impl Walker<'_> {
    /// Paints one overlay the way [`Walker::overlays`] does, but moved to the
    /// top left of a surface just large enough for it and its shadows.
    pub(super) fn popup(
        &mut self,
        popup: PopupRoot,
        window: Place,
        clear: Color,
        previous: Option<&PopupLayer>,
    ) -> Option<PopupLayer> {
        let s = self.scale;
        let size = self.tree.nodes.get(popup.root)?.layout.size;
        let boxed = Rect::new(popup.position.x, popup.position.y, size.width, size.height);
        let previous = previous.filter(|p| p.info.id == popup.key);
        let main = std::mem::take(&mut self.ops);
        let drawn = std::mem::replace(&mut self.drawn, vec![Rect::ZERO]);
        let marks = (self.display.items.len(), self.display.clips.len());
        let seen = self.shared.seen.len();

        // The surface's place depends on what is painted: paint where it was
        // last time, and again only if that turns out wrong.
        let mut origin = match previous {
            Some(p) => (p.info.area.x, p.info.area.y),
            None => {
                let around = physical(boxed, s);
                (around.x, around.y)
            }
        };
        let mut area = IntRect::default();
        for _ in 0..2 {
            self.ops.clear();
            self.display.items.truncate(marks.0);
            self.display.clips.truncate(marks.1);
            let shift = Point::new(-(origin.0 as f32) / s, -(origin.1 as f32) / s);
            let place = Place {
                origin: popup.position,
                shift: Point::ZERO,
                affine: Affine::translate(shift.x, shift.y),
                clip: None,
                cull: EVERYWHERE,
                ..window
            };
            self.ink = Some(Rect::ZERO);
            self.context(&[popup.root], place);
            if let Some(paint) = self.shared_paint {
                (paint.paint_lifted)(self, place);
            }
            let ink = self.ink.take().unwrap_or(Rect::ZERO);
            let ink = ink.translate(Point::new(-shift.x, -shift.y));
            area = surface(ink.union(boxed).outset(SLACK), boxed, previous, s);
            if (area.x, area.y) == origin {
                break;
            }
            origin = (area.x, area.y);
        }

        self.shared.elsewhere(seen);
        let ops = std::mem::replace(&mut self.ops, main);
        self.drawn = drawn;
        if area.is_empty() {
            return None;
        }
        let mut scene = Scene::new((area.width as u32, area.height as u32), Color::TRANSPARENT);
        let content = self.popup_content(popup.root, area);
        let panel = Rect::new(
            content.x as f32,
            content.y as f32,
            content.width as f32,
            content.height as f32,
        );
        for mut op in ops {
            if self.tree.popup_square {
                square(&mut op, panel);
            }
            // Glass would read the transparency behind it and let the desktop
            // show through unblurred. Put the window's color there instead.
            if let Op::PushLayer(layer) = &op
                && let Some(backdrop) = &layer.backdrop
                && layer.projection.is_none()
            {
                scene.push(Op::Rect(RectOp::new(backdrop.shape, clear)));
            }
            scene.push(op);
        }
        let input = match popup.passive {
            true => IntRect::default(),
            false => content,
        };
        Some(PopupLayer {
            info: Popup {
                id: popup.key,
                area,
                input,
                content,
                kind: match popup.passive {
                    true => PopupKind::Tooltip,
                    false => PopupKind::Menu,
                },
            },
            scene,
            anchored: boxed,
            scale: s,
        })
    }

    /// The part of the surface the content covers, without its shadow.
    fn popup_content(&self, root: NodeId, area: IntRect) -> IntRect {
        let content = self.tree.nodes.get(root).and_then(|n| {
            let child = n.layout_children.first().copied()?;
            self.tree.window_rect(child)
        });
        let Some(content) = content else {
            return IntRect::default();
        };
        // The pixels it is painted on, which may be fewer than those it touches.
        let at = painted(content, self.scale);
        at.intersect(area).map_or_else(IntRect::default, |r| {
            IntRect::new(r.x - area.x, r.y - area.y, r.width, r.height)
        })
    }
}

/// Where nothing blends, a rounded corner of the panel would leave a hole or a
/// ragged edge, so what covers all of `panel` gets square ones. Shapes that are
/// round on purpose, with corners large for their size, stay.
fn square(op: &mut Op, panel: Rect) {
    let (shape, transform) = match op {
        Op::Rect(rect) => (&mut rect.shape, rect.transform),
        Op::Border(border) => (&mut border.shape, border.transform),
        Op::PushLayer(layer) => match &mut layer.clip {
            Some(Clip::Shape(shape)) => (shape, Affine::IDENTITY),
            _ => return,
        },
        _ => return,
    };
    let at = transform.transform_rect(shape.rect);
    let covers = [
        at.x - panel.x,
        at.y - panel.y,
        at.right() - panel.right(),
        at.bottom() - panel.bottom(),
    ]
    .iter()
    .all(|off| off.abs() < 1.5);
    let r = shape.radii;
    let largest = r
        .top_left
        .max(r.top_right)
        .max(r.bottom_right)
        .max(r.bottom_left);
    if covers && largest * 3.0 <= panel.width.min(panel.height) {
        shape.radii = Corners::ZERO;
    }
}

/// The whole pixels that cover `rect`.
fn physical(rect: Rect, scale: f32) -> IntRect {
    // A hair of float error must not add a pixel row.
    let down = |v: f32| (v * scale + 0.01).floor() as i32;
    let up = |v: f32| (v * scale - 0.01).ceil() as i32;
    let (left, top) = (down(rect.x), down(rect.y));
    let width = (up(rect.right()) - left).clamp(0, LARGEST);
    let height = (up(rect.bottom()) - top).clamp(0, LARGEST);
    IntRect::new(left, top, width, height)
}

/// The whole pixels a box at `rect` is painted on.
fn painted(rect: Rect, scale: f32) -> IntRect {
    let r = snap_rect(rect, scale);
    let side = |v: f32| (v as i32).clamp(0, LARGEST);
    IntRect::new(r.x as i32, r.y as i32, side(r.width), side(r.height))
}

/// The surface for `wanted`. While the overlay's box and the scale stay as they
/// are, the surface only grows, so an animation does not resize the window each
/// frame.
fn surface(wanted: Rect, boxed: Rect, previous: Option<&PopupLayer>, scale: f32) -> IntRect {
    let wanted = physical(wanted, scale);
    match previous {
        Some(p) if p.anchored == boxed && p.scale == scale => {
            let old = p.info.area;
            IntRect::from_ltrb(
                old.x.min(wanted.x),
                old.y.min(wanted.y),
                old.right().max(wanted.right()),
                old.bottom().max(wanted.bottom()),
            )
        }
        _ => wanted,
    }
}

/// The box of a node with its drop shadows.
pub(super) fn shadowed(rect: Rect, shadows: &[crate::style::Shadow]) -> Rect {
    shadows.iter().filter(|s| !s.inset).fold(rect, |all, s| {
        // Three sigma, where sigma is half the blur radius.
        let grow = (s.spread + 1.5 * s.blur).max(0.0);
        all.union(rect.translate(s.offset).outset(grow))
    })
}
