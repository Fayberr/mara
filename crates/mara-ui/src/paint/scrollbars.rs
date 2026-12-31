//! Scrollbars, which lie above the content of their container.

use super::geom::{physical_affine, snap_rect, snap_widths};
use super::layers::PaddingClip;
use super::{HitItem, Place, Walker};
use crate::scroll::bar::{Bar, BarPart, bar};
use crate::tree::NodeId;
use mara_scene::{Op, RectOp, Shape};
use mara_types::{Color, Corners, Insets, Point, Rect};

impl Walker<'_> {
    /// Paints them, with `rect` where the box is on screen and `unscrolled`
    /// where it was before scrolling.
    pub(super) fn scrollbars(&mut self, id: NodeId, unscrolled: Rect, rect: Rect, place: Place) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        let paint = &node.computed.paint;
        let style = paint.scrollbar_style();
        let scroller = node.scroller.as_ref();
        let alpha = match style.always {
            true => 1.0,
            false => scroller.map_or(0.0, |s| s.alpha),
        };
        if alpha <= 0.0 || !paint.scrollbar {
            return;
        }
        let bars: Vec<(Bar, bool)> = [true, false]
            .into_iter()
            .filter_map(|vertical| {
                let held = scroller.is_some_and(|s| {
                    let hovered = match vertical {
                        true => s.hover_vertical,
                        false => s.hover_horizontal,
                    };
                    hovered || s.drag.is_some_and(|d| d.vertical == vertical)
                });
                bar(node, vertical, held).map(|bar| (bar, held))
            })
            .collect();
        if bars.is_empty() {
            return;
        }
        let l = &node.layout;
        let border = Insets::new(l.border.top, l.border.right, l.border.bottom, l.border.left);
        let (radius, track) = (style.radius, style.track);
        let text = node.inherited.text.color;
        let fill = |held: bool| match (held, style.color, style.hover_color) {
            (true, _, Some(color)) | (_, Some(color), _) => color,
            (true, ..) => text.with_alpha(text.a * 0.55),
            (false, ..) => text.with_alpha(text.a * 0.35),
        };
        let colors = [fill(false), fill(true)];
        let (hittable, rtl) = (node.inherited.pointer_events, node.is_rtl());
        // A strip reaches into the corners, and so can a thumb without distance.
        let corners = PaddingClip::padding_box(rect, border, paint);
        let cut = (corners.radii != Corners::ZERO && (track.is_some() || style.inset < 2.0))
            .then(|| {
                let outer = (unscrolled, place.shift);
                corners.layer(place.affine, border, outer, self.scale, !place.moving)
            })
            .map(|layer| (self.open(layer), place.affine.transform_rect(corners.rect)));
        let steps = snap_widths(border, self.scale);
        let both = bars.len() == 2;
        for (bar, held) in bars {
            if let Some(track) = track {
                let mut bar = bar;
                if both && bar.vertical {
                    // One of the two fills the corner.
                    bar.strip.height = rect.height - border.top - border.bottom;
                }
                let strip = self.strip(bar, rtl, unscrolled, steps, place.shift);
                self.bar_rect(strip, 0.0, faded(track, alpha), place);
                self.add(
                    place
                        .affine
                        .transform_rect(bar.strip.translate(rect.origin())),
                );
            }
            let thumb = self.snap(bar.thumb.translate(unscrolled.origin()), place.shift);
            let radius = radius.map_or(f32::INFINITY, |r| r * self.scale);
            let radius = radius.min(thumb.width.min(thumb.height) * 0.5);
            self.bar_rect(
                thumb,
                radius,
                faded(colors[usize::from(held)], alpha),
                place,
            );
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
        if let Some((at, area)) = cut {
            self.close_clip(at, area);
        }
    }

    /// The strip of a bar in device pixels, right at the border as that is
    /// painted.
    fn strip(&self, bar: Bar, rtl: bool, outer: Rect, border: Insets, shift: Point) -> Rect {
        let inner = snap_rect(outer, self.scale)
            .inset(border)
            .translate(Point::new(-shift.x, -shift.y));
        let whole = |v: f32| (v * self.scale).round();
        let end = self.snap(bar.strip.translate(outer.origin()), shift);
        match bar.vertical {
            true => {
                let width = whole(bar.strip.width).min(inner.width);
                let left = match bar.left {
                    true => inner.x,
                    false => inner.right() - width,
                };
                Rect::from_ltrb(left, inner.y, left + width, end.bottom())
            }
            false => {
                let height = whole(bar.strip.height).min(inner.height);
                // Up to the corner, which is on the left in right to left.
                let (left, right) = match rtl {
                    true => (end.x, inner.right()),
                    false => (inner.x, end.right()),
                };
                Rect::from_ltrb(left, inner.bottom() - height, right, inner.bottom())
            }
        }
    }

    fn bar_rect(&mut self, rect: Rect, radius: f32, color: Color, place: Place) {
        let mut op = RectOp::new(Shape::rounded(rect, radius), color);
        op.transform = physical_affine(place.affine, self.scale, !place.moving);
        self.ops.push(Op::Rect(op));
    }
}

fn faded(color: Color, alpha: f32) -> Color {
    color.with_alpha(color.a * alpha)
}
