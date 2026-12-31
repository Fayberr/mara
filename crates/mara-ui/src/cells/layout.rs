//! The layout of a table: the cells of all rows as one grid, then the boxes of the rows.

use crate::layout::LayoutTree;
use crate::tree::{NodeId, NodeKind};
use rustc_hash::FxHashMap;
use taffy::geometry::{Line, Point as TPoint, Size as TSize};
use taffy::style::{AlignItemsKeyword, AvailableSpace};
use taffy::{
    LayoutInput, LayoutOutput, LayoutPartialTree, RequestedAxis, RunMode, compute_grid_layout,
    compute_oof_layout,
};

impl LayoutTree<'_> {
    /// Lays out a table: the cells of all its rows as one grid, and the rows around them.
    pub(crate) fn cell_table(&mut self, id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        let key = NodeId::from_taffy(id);
        let cells = match self.tree.tables.tables.get_mut(&key) {
            Some(table) => std::mem::take(&mut table.cells),
            None => Vec::new(),
        };
        // Taffy asks for the children of the table while it runs, and no one else does.
        let rows = std::mem::replace(&mut self.tree.nodes[key].layout_children, cells);
        let mut output = compute_grid_layout(self, id, inputs);
        let performs = inputs.run_mode == RunMode::PerformLayout;
        if performs {
            compute_oof_layout(self, id, &mut output);
        }
        let cells = std::mem::replace(&mut self.tree.nodes[key].layout_children, rows);
        if performs {
            for &cell in &cells {
                self.align_text(cell);
            }
            self.place_rows(key, &cells);
        }
        if let Some(table) = self.tree.tables.tables.get_mut(&key) {
            table.cells = cells;
        }
        output
    }

    /// Text has no style for where it stands in a box that is taller than it.
    fn align_text(&mut self, id: NodeId) {
        let node = &self.tree.nodes[id];
        let Some(given) = self.tree.tables.cells.get(&id).and_then(|cell| cell.given) else {
            return;
        };
        let share = match given.align.keyword() {
            AlignItemsKeyword::Center => 0.5,
            AlignItemsKeyword::End => 1.0,
            _ => return,
        };
        if !matches!(node.kind, NodeKind::Text(_)) {
            return;
        }
        let mut layout = node.layout;
        let inputs = LayoutInput {
            run_mode: RunMode::ComputeSize,
            sizing_mode: taffy::SizingMode::ContentSize,
            axis: RequestedAxis::Vertical,
            known_dimensions: TSize {
                width: Some(layout.size.width),
                height: None,
            },
            known_dimensions_are_definite: TSize {
                width: true,
                height: true,
            },
            parent_size: TSize::NONE,
            available_space: TSize {
                width: AvailableSpace::Definite(layout.size.width),
                height: AvailableSpace::MaxContent,
            },
            vertical_margins_are_collapsible: Line::FALSE,
        };
        let natural = self.compute_child_layout(id.taffy(), inputs).size.height;
        // In whole device pixels, so that the letters stay as sharp as elsewhere.
        let free = (layout.size.height - natural).max(0.0) * share;
        layout.padding.top += (free * self.scale).round() / self.scale;
        self.tree.set_layout(id, layout);
    }

    /// Gives the rows the boxes that their cells make up, and has the cells count from there.
    fn place_rows(&mut self, table: NodeId, cells: &[NodeId]) {
        let Some(state) = self.tree.tables.tables.get(&table) else {
            return;
        };
        let count = state.size.0;
        let rows: Vec<_> = state
            .rows
            .iter()
            .map(|row| (row.id, row.cells.clone()))
            .collect();
        let (mut starts, mut ends) = (vec![None; count], vec![None; count]);
        let mut across: Option<(f32, f32)> = None;
        let mut place_of = FxHashMap::default();
        for &id in cells {
            let Some(given) = self.tree.tables.cells.get(&id).and_then(|cell| cell.given) else {
                continue;
            };
            let l = &self.tree.nodes[id].layout;
            let (left, top) = (l.location.x - l.margin.left, l.location.y - l.margin.top);
            let right = l.location.x + l.size.width + l.margin.right;
            let bottom = l.location.y + l.size.height + l.margin.bottom;
            across = Some(across.map_or((left, right), |(a, b)| (a.min(left), b.max(right))));
            let last = given.row + given.rows - 1;
            if let (Some(start), Some(end)) = (starts.get_mut(given.row), ends.get_mut(last)) {
                *start = Some(start.map_or(top, |at: f32| at.min(top)));
                *end = Some(end.map_or(bottom, |at: f32| at.max(bottom)));
            }
            place_of.insert(id, given.row);
        }
        let own = &self.tree.nodes[table].layout;
        let (left, mut above) = (
            own.border.left + own.padding.left,
            own.border.top + own.padding.top,
        );
        let across = across.unwrap_or((left, left + own.content_box_width()));
        // Rows and lines of their own are numbered together.
        let lines: FxHashMap<NodeId, usize> = self.tree.nodes[table]
            .layout_children
            .iter()
            .enumerate()
            .map(|(at, &id)| (id, at))
            .collect();
        for (order, (id, range)) in rows.into_iter().enumerate() {
            let row = range
                .clone()
                .find_map(|at| place_of.get(&cells[at]).copied())
                .or_else(|| lines.get(&id).copied())
                .filter(|&row| row < count);
            let top = row.and_then(|row| starts[row]).unwrap_or(above);
            // Where no cell ends with this row, the next one tells.
            let bottom = row
                .and_then(|row| ends[row].or_else(|| starts.get(row + 1).copied().flatten()))
                .unwrap_or(top)
                .max(top);
            above = bottom;
            let mut layout = taffy::Layout::with_order(order as u32);
            layout.location = TPoint {
                x: across.0,
                y: top,
            };
            layout.size = TSize {
                width: across.1 - across.0,
                height: bottom - top,
            };
            self.tree.set_layout(id, layout);
            for &cell in &cells[range] {
                let mut layout = self.tree.nodes[cell].layout;
                layout.location.x -= across.0;
                layout.location.y -= top;
                self.tree.set_layout(cell, layout);
            }
        }
    }
}
