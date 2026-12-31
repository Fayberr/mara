//! Sizing a virtual list: its mounted rows are measured and placed at the
//! offsets of their index.

use super::view::Window;
use crate::layout::{LayoutTree, edges};
use crate::tree::{NodeId, NodeKind};
use taffy::geometry::{Line, Rect, Size};
use taffy::style::{AvailableSpace, Display};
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
        let estimate = state.heights.estimate();
        // As a box: the size it is given, or as tall as all its rows.
        let mut output = compute_leaf_layout(
            inputs,
            self.style(id),
            |handle, parent| self.resolve_calc_value(handle, parent),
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
        let style = &node.computed.layout;
        let (_, mut border, padding) = edges(style, inputs.parent_size.width);
        // Room kept free for scrollbars lies around the rows as the border does.
        let kept = |scrolls| match scrolls {
            taffy::style::Overflow::Scroll => style.scrollbar_width,
            _ => 0.0,
        };
        let rtl = node.is_rtl();
        *(if rtl {
            &mut border.left
        } else {
            &mut border.right
        }) += kept(style.overflow.y);
        border.bottom += kept(style.overflow.x);
        let left = border.left + padding.left;
        let width = (output.size.width - left - border.right - padding.right).max(0.0);
        let scroll = node.scroll.y;
        // The view as it was last painted: what showed whole then is held.
        let painted = Window::of(&node.layout).height;

        // A list that scrolls sideways leaves each row its own width.
        let sideways = node.computed.layout.overflow.x == taffy::style::Overflow::Scroll;
        // Each mounted row, with its index.
        let rows = self.mounted_rows(key);
        let row_inputs = LayoutInput {
            run_mode: RunMode::PerformLayout,
            sizing_mode: SizingMode::InherentSize,
            axis: RequestedAxis::Both,
            known_dimensions: Size {
                width: (!sideways).then_some(width),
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
        let measured: Vec<_> = rows
            .into_iter()
            .map(|(row, index)| {
                let output = self.compute_child_layout(row.taffy(), row_inputs);
                let pending = output.size.height < estimate * 0.5
                    && matches!(&self.tree.nodes[key].kind, NodeKind::VirtualList(state)
                        if !state.heights.is_measured(index))
                    && self.row_size_pending(row);
                (row, index, output, pending)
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
        for &(_, index, ref row, pending) in &measured {
            if !pending {
                heights_changed |= state.heights.set(index, row.size.height);
            }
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
            .map(|&(_, index, _, _)| top + state.heights.top(index) as f32)
            .collect();
        let total = state.heights.total() as f32;
        if let Some(offset) = restored {
            self.tree.shift_scroll(key, offset - scroll);
        }
        let widest = if sideways {
            measured
                .iter()
                .fold(width, |widest, (_, _, row, _)| widest.max(row.size.width))
        } else {
            width
        };
        for ((row, index, child, _), y) in measured.into_iter().zip(places) {
            let mut layout = taffy::Layout::with_order(index as u32);
            let x = match rtl {
                true => left + width - child.size.width,
                false => left,
            };
            layout.location = taffy::geometry::Point { x, y };
            layout.size = child.size;
            layout.scrollable_overflow_rect = child.scrollable_overflow_rect;
            self.tree.set_layout(row, layout);
        }
        // Counted from inside the border.
        let across = match (rtl, sideways) {
            (true, _) => (width - widest, padding.left + width + padding.right),
            (false, true) => (0.0, padding.left + widest + padding.right),
            (false, false) => (0.0, padding.left + widest),
        };
        output.scrollable_overflow_rect = taffy::ScrollableOverflow::new(
            Rect {
                left: across.0,
                right: across.1,
                top: 0.0,
                bottom: padding.top + total + padding.bottom,
            },
            taffy::geometry::Point { x: rtl, y: false },
        );
        output
    }

    /// A tiny row can still be waiting for a leaf's natural size. Fixed-height,
    /// hidden and out-of-flow descendants do not size the row.
    fn row_size_pending(&self, id: NodeId) -> bool {
        let node = &self.tree.nodes[id];
        let style = &node.computed.layout;
        if style.display == Display::None
            || style.position.is_out_of_flow()
            || style.size.height.into_option().is_some()
        {
            return false;
        }
        match &node.kind {
            NodeKind::VirtualList(_) => false,
            NodeKind::Leaf(view) if node.inherited.visible && !node.suppressed => {
                view.size_pending()
            }
            // Its content is built once its width is known.
            NodeKind::Box(_) if self.container_pending(id) => true,
            _ => node
                .layout_children
                .iter()
                .any(|&child| self.row_size_pending(child)),
        }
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
                let index = state.heights.index_near(slot.id, guess)?;
                Some((row, index))
            })
            .collect()
    }
}
