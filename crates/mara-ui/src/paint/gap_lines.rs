//! The lines between the children of a box.

use super::contour::Contour;
use super::geom::{physical_affine, snap_width};
use super::rim::Rim;
use super::{Place, Walker, ops};
use crate::style::BorderStyle;
use crate::tree::NodeId;
use mara_scene::Brush;
use mara_types::{Affine, Corners, Insets, Point, Rect};

impl Walker<'_> {
    /// Paints them behind the children, into the space `inside` a box whose border box starts
    /// at `inside.origin`. Like an outline they are made anew each time. Returns what they
    /// reach.
    pub(super) fn gap_lines(&mut self, id: NodeId, inside: Place) -> Rect {
        let lines = self.tree.nodes.get(id);
        let Some(lines) = lines.and_then(|node| node.computed.paint.gap_lines()) else {
            return Rect::ZERO;
        };
        let s = self.scale;
        let matrix = physical_affine(inside.affine, s, !inside.moving);
        let mut reach = Rect::ZERO;
        for segment in self.tree.gap_segments(id) {
            let Some(line) = lines[usize::from(segment.upright)] else {
                continue;
            };
            let width = snap_width(line.width, s);
            let (near, beside) = match segment.upright {
                true => (inside.origin.y, inside.origin.x),
                false => (inside.origin.x, inside.origin.y),
            };
            // The ends are whole pixels as those of the children are.
            let from = ((near + segment.from) * s).round();
            let to = ((near + segment.to) * s).round();
            let at = ((beside + segment.at) * s - width * 0.5).round();
            if to <= from {
                continue;
            }
            let (rect, widths) = match segment.upright {
                true => (
                    Rect::new(at, from, width, to - from),
                    Insets::new(0.0, 0.0, 0.0, width),
                ),
                false => (
                    Rect::new(from, at, to - from, width),
                    Insets::new(width, 0.0, 0.0, 0.0),
                ),
            };
            let rect = rect.translate(Point::new(-inside.shift.x, -inside.shift.y));
            let area = Rect::new(rect.x / s, rect.y / s, rect.width / s, rect.height / s);
            reach = reach.union(area);
            let area = inside.affine.transform_rect(area);
            if area.intersect(inside.cull).is_none() {
                continue;
            }
            let brush = Brush::Solid(line.color);
            let first = self.ops.len();
            Rim {
                outer: Contour::round(rect, Corners::ZERO, 0.0),
                widths,
                brushes: std::array::from_fn(|_| brush.clone()),
                // A line has no inside, so it is carved or raised as a whole, as in CSS.
                style: match line.style {
                    BorderStyle::Inset => BorderStyle::Ridge,
                    BorderStyle::Outset => BorderStyle::Groove,
                    style => style,
                },
                dash_offset: None,
            }
            .draw(&mut self.ops);
            if matrix != Affine::IDENTITY {
                for op in &mut self.ops[first..] {
                    ops::transform(op, matrix);
                }
            }
            self.add(area);
        }
        reach
    }
}
