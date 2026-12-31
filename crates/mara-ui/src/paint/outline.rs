//! The line around a box that no layout knows of.

use super::brush::brush_for;
use super::contour::Contour;
use super::fragment::{Geometry, scale_corners};
use super::geom::{physical_affine, snap_width};
use super::rim::Rim;
use super::{Place, Walker, ops};
use crate::tree::NodeId;
use mara_types::{Affine, Insets, Point};

impl Walker<'_> {
    /// Paints an outline over what is in the box. Few elements have one, so it is made
    /// anew in every frame that paints them instead of taking room in every fragment.
    pub(super) fn outline(&mut self, id: NodeId, geometry: &Geometry, place: Place) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        let style = &node.computed.paint;
        let Some(outline) = style.outline() else {
            return;
        };
        let s = self.scale;
        let rect = geometry
            .rect
            .translate(Point::new(-place.shift.x, -place.shift.y));
        let width = snap_width(outline.width, s);
        // Whole pixels toward the box, as browsers have it.
        let offset = outline.offset * s;
        let offset = (offset + 1e-3_f32.copysign(offset)).trunc();
        let outer = Contour::round(rect, scale_corners(style.radius, s), style.smoothing)
            .outset(offset + width);
        let room = outer.rect.width.min(outer.rect.height);
        if room <= 0.0 {
            return;
        }
        let brush = brush_for(&outline.paint, outer.rect, s);
        let rim = Rim {
            outer,
            widths: Insets::from(width.min(room * 0.5)),
            brushes: std::array::from_fn(|_| brush.clone()),
            style: outline.style,
            dash_offset: outline.dash_offset.map(|by| by * s),
        };
        let from = self.ops.len();
        rim.draw(&mut self.ops);
        let matrix = physical_affine(place.affine, s, !place.moving);
        if matrix != Affine::IDENTITY {
            for op in &mut self.ops[from..] {
                ops::transform(op, matrix);
            }
        }
        // In logical pixels, as everything a layer has to hold.
        let drawn = outer.rect;
        let reach =
            mara_types::Rect::new(drawn.x / s, drawn.y / s, drawn.width / s, drawn.height / s);
        self.add(place.affine.transform_rect(reach));
    }
}
