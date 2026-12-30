//! Sizing a virtual list: its mounted rows are measured and placed at the
//! offsets of their index.

use super::view::Window;
use crate::layout::{LayoutTree, edges};
use crate::tree::{NodeId, NodeKind};
use taffy::geometry::{Line, Rect, Size};
use taffy::style::AvailableSpace;
use taffy::{
    LayoutInput, LayoutOutput, LayoutPartialTree, RequestedAxis, RunMode, SizingMode,
    compute_leaf_layout,
};

impl LayoutTree<'_> {
    pub(crate) fn virtual_list(&mut self, id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        let key = NodeId::from_taffy(id);
        let node = &self.tree.nodes[key];
        let NodeKind::VirtualList(state) = &node.kind else {
            return LayoutOutput::HIDDEN;
        };
        let total = state.heights.total() as f32;
        // As a box: the size it is given, or as tall as all its rows.
        let mut output = compute_leaf_layout(
            inputs,
            &*node.computed.layout,
            |_, _| 0.0,
            |known, available| Size {
                width: known.width.unwrap_or(match available.width {
                    AvailableSpace::Definite(width) => width,
                    _ => 0.0,
                }),
                height: known.height.unwrap_or(total),
            },
        );
        if inputs.run_mode != RunMode::PerformLayout {
            return output;
        }
        let (_, border, padding) = edges(&node.computed.layout, inputs.parent_size.width);
        let left = border.left + padding.left;
        let width = (output.size.width - left - border.right - padding.right).max(0.0);
        let scroll = node.scroll.y;
        // The view as it was last painted: what showed whole then is held.
        let painted = Window::of(&node.layout).height;

        // Each mounted row, with its index.
        let rows = self.mounted_rows(key);
        let row_inputs = LayoutInput {
            run_mode: RunMode::PerformLayout,
            sizing_mode: SizingMode::InherentSize,
            axis: RequestedAxis::Both,
            known_dimensions: Size {
                width: Some(width),
                height: None,
            },
            known_dimensions_are_definite: Size {
                width: true,
                height: true,
            },
            parent_size: Size {
                width: Some(width),
                height: None,
            },
            available_space: Size {
                width: AvailableSpace::Definite(width),
                height: AvailableSpace::MaxContent,
            },
            vertical_margins_are_collapsible: Line::FALSE,
        };
        let measured: Vec<(NodeId, usize, LayoutOutput)> = rows
            .into_iter()
            .map(|(row, index)| {
                let output = self.compute_child_layout(row.taffy(), row_inputs);
                (row, index, output)
            })
            .collect();

        let NodeKind::VirtualList(state) = &mut self.tree.nodes[key].kind else {
            return output;
        };
        let scale = self.scale;
        state.scale = scale;
        // What is being read must stay where it is when rows move or resize.
        let pending_anchor = state.anchor.take();
        let had_pending = pending_anchor.is_some();
        let anchor = pending_anchor.or_else(|| {
            state
                .heights
                .anchor(scroll, border.top, padding.top, painted, scale)
        });
        let mut heights_changed = false;
        for &(_, index, ref row) in &measured {
            heights_changed |= state.heights.set(index, row.size.height);
        }
        let hint = state.mounted.start;
        let resized = std::mem::replace(&mut state.width, width) != width;
        // A row that was scrolled to is held where it was asked to be instead.
        let window = Window {
            height: output.size.height - border.top - border.bottom,
            border_top: border.top,
            padding_top: padding.top,
            padding_bottom: padding.bottom,
        };
        let sought = state
            .seek
            .as_mut()
            .and_then(|seek| seek.target(&state.heights, window, scale));
        let restored = sought.or_else(|| {
            (had_pending || heights_changed || resized)
                .then_some(anchor)
                .flatten()
                .and_then(|a| state.heights.restore(&a, hint, resized, border.top, scale))
        });
        let top = border.top + padding.top;
        // Keep layout y unrounded so sibling bounds and baseline steps stay
        // consistent with unrounded row heights; painting, seek, and anchor
        // all round tops via the same `(y * scale).round()` rule.
        let places: Vec<f32> = measured
            .iter()
            .map(|&(_, index, _)| top + state.heights.top(index) as f32)
            .collect();
        let total = state.heights.total() as f32;
        if let Some(offset) = restored {
            self.tree.shift_scroll(key, offset - scroll);
        }
        for ((row, index, child), y) in measured.into_iter().zip(places) {
            let mut layout = taffy::Layout::with_order(index as u32);
            layout.location = taffy::geometry::Point { x: left, y };
            layout.size = child.size;
            layout.scrollable_overflow_rect = child.scrollable_overflow_rect;
            self.tree.set_layout(row, layout);
        }
        output.scrollable_overflow_rect = taffy::ScrollableOverflow::new(
            Rect {
                left: 0.0,
                right: left + width,
                top: 0.0,
                bottom: top + total + padding.bottom,
            },
            taffy::geometry::Point { x: false, y: false },
        );
        output
    }

    /// The row boxes of a list with the index each one shows.
    fn mounted_rows(&self, list: NodeId) -> Vec<(NodeId, usize)> {
        let node = &self.tree.nodes[list];
        let NodeKind::VirtualList(state) = &node.kind else {
            return Vec::new();
        };
        let Some(fragment) = node.children.first().and_then(|&f| self.tree.nodes.get(f)) else {
            return Vec::new();
        };
        let NodeKind::Fragment { slots } = &fragment.kind else {
            return Vec::new();
        };
        slots
            .iter()
            .zip(&fragment.children)
            .enumerate()
            .filter_map(|(position, (slot, &row))| {
                let guess = state.mounted.start + position;
                let index = if state.heights.id(guess) == Some(slot.id) {
                    guess
                } else {
                    // The data changed and the rows are about to be listed anew.
                    (0..state.heights.len()).find(|&i| state.heights.id(i) == Some(slot.id))?
                };
                Some((row, index))
            })
            .collect()
    }
}
