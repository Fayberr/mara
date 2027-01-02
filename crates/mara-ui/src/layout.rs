//! Taffy's layout algorithms running directly on the node tree.

use crate::anim::NodeAnim;
use crate::element::BoxLayout;
use crate::leaf::LeafCx;
use crate::style::ImageFit;
use crate::text::{BoxAlign, InlineBox, TextSystem};
use crate::tree::{Node, NodeId, NodeKind, Tree};
use mara_types::{Point, Size};
use std::time::Instant;
use taffy::geometry::Line;
use taffy::geometry::Size as TSize;
use taffy::style::{AvailableSpace, Display};
use taffy::{
    Baselines, CacheTree, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer,
    LayoutInput, LayoutOutput, LayoutPartialTree, RunMode, TraversePartialTree,
    compute_cached_layout, compute_flexbox_layout, compute_grid_lanes_layout, compute_grid_layout,
    compute_hidden_layout, compute_leaf_layout, compute_oof_layout, compute_root_layout,
};
use taffy::{RequestedAxis, SizingMode};

#[cfg(test)]
mod tests;

mod cache;
mod caption;
mod fit;
mod gaps;
mod least;
mod order;
mod present;
mod sized;
use cache::uses_parent_size;
pub(crate) use caption::{Notch, Part, Parts};
pub(crate) use fit::Fits;
pub(crate) use gaps::Gaps;
pub(crate) use order::Ordered;
pub(crate) use sized::{Ranges, SizedStyles, key as sized_key};
use sized::{answer, style_of};

pub(crate) struct LayoutTree<'a> {
    pub(crate) tree: &'a mut Tree,
    pub(crate) text: &'a mut TextSystem,
    pub(crate) scale: f32,
}

impl LayoutTree<'_> {
    fn node(&self, id: taffy::NodeId) -> &Node {
        &self.tree.nodes[NodeId::from_taffy(id)]
    }

    pub(crate) fn style(&self, id: taffy::NodeId) -> &taffy::Style {
        let id = NodeId::from_taffy(id);
        style_of(&self.tree.sized, id, &self.tree.nodes[id])
    }

    fn node_mut(&mut self, id: taffy::NodeId) -> &mut Node {
        &mut self.tree.nodes[NodeId::from_taffy(id)]
    }

    fn leaf(&mut self, id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        let key = NodeId::from_taffy(id);
        let inline = self.inline_groups(key);
        if !inline.is_empty() {
            self.size_inline(key, &inline);
        }
        let held = self.size_held(key);
        let node = &mut self.tree.nodes[key];
        let Node {
            computed,
            kind,
            inherited,
            sized,
            ..
        } = node;
        let styles = &self.tree.sized;
        let style = match *sized {
            true => styles.get(&sized_key(key)).map(|sized| &sized.style),
            false => None,
        };
        let system = &mut *self.text;
        let scale = self.scale;
        let leaf_state = &self.tree.leaf;
        let mut baseline = None;
        let mut output = compute_leaf_layout(
            inputs,
            style.unwrap_or(&computed.layout),
            |handle, parent| answer(styles, handle, parent),
            |known, available| match kind {
                NodeKind::Text(text) => {
                    let style = &inherited.text;
                    // A known width counts the padding and the border as well. The available
                    // one is then the same without them.
                    let max = match available.width {
                        AvailableSpace::Definite(width) => Some(width),
                        AvailableSpace::MaxContent => None,
                        AvailableSpace::MinContent => {
                            Some(text.measure(system, style, None, scale).min_content_width())
                        }
                    };
                    let shaped = text.measure(system, style, max, scale);
                    baseline = Some(shaped.first_baseline());
                    let mut size = shaped.size();
                    if available.height == AvailableSpace::MinContent
                        && crate::text::cuts_to_height(style)
                    {
                        size.height = text.first_line(system, style, max, scale);
                    }
                    TSize {
                        width: known.width.unwrap_or(size.width),
                        height: known.height.unwrap_or(size.height),
                    }
                }
                NodeKind::Leaf(view) => {
                    let max = match available.width {
                        AvailableSpace::Definite(width) => Some(width),
                        AvailableSpace::MaxContent => None,
                        AvailableSpace::MinContent => Some(0.0),
                    };
                    let mut cx = LeafCx::new(system, &inherited.text, scale, leaf_state);
                    let size = view.measure(&mut cx, max);
                    TSize {
                        width: known.width.unwrap_or(size.width),
                        height: known.height.unwrap_or(size.height),
                    }
                }
                NodeKind::Image { image, .. } => {
                    with_aspect(known, Size::new(image.size.0 as f32, image.size.1 as f32))
                }
                // Fixed, so that no picture ever moves the page around.
                NodeKind::Video(_) => with_aspect(known, VIDEO_SIZE),
                NodeKind::Path(data) => {
                    let natural = data
                        .view_box
                        .or_else(|| data.path.bounds())
                        .map_or(Size::ZERO, |r| r.size());
                    with_aspect(known, natural)
                }
                _ => TSize {
                    width: known.width.unwrap_or(0.0),
                    height: known.height.unwrap_or(0.0),
                },
            },
        );
        if let Some(baseline) = baseline {
            let (_, border, padding) = edges(&computed.layout, inputs.parent_size.width);
            output.baselines = Baselines::from_first(Some(border.top + padding.top + baseline));
        }
        if !inline.is_empty() && inputs.run_mode == RunMode::PerformLayout {
            self.place_inline(key, &inline, output.size.width, inputs.parent_size.width);
        }
        if !held.is_empty() && inputs.run_mode == RunMode::PerformLayout {
            self.place_held(key, &held, output.size, inputs.parent_size.width);
        }
        if inputs.run_mode == RunMode::PerformLayout
            && matches!(self.tree.nodes[key].kind, NodeKind::Video(_))
        {
            self.place_filling(key, output.size, inputs.parent_size.width);
        }
        output
    }

    /// The layout of one node, whatever kind of box it is.
    fn compute_own(&mut self, id: taffy::NodeId, mut inputs: LayoutInput) -> LayoutOutput {
        let tree = self;
        let node = tree.node(id);
        if matches!(node.kind, NodeKind::VirtualList(_)) {
            return tree.virtual_list(id, inputs);
        }
        match node.kind {
            NodeKind::Box(BoxLayout::ByWidth | BoxLayout::BySize) => {
                tree.hold_container(id, &mut inputs);
            }
            NodeKind::Box(BoxLayout::Table) if node.computed.layout.display != Display::None => {
                return tree.cell_table(id, inputs);
            }
            _ => {}
        }
        let node = tree.node(id);
        let display = node.computed.layout.display;
        // Text is a leaf even with inline elements inside: it places them, and so
        // does a leaf that holds elements.
        let leaf = node.layout_children.is_empty()
            || matches!(
                node.kind,
                NodeKind::Text(_) | NodeKind::Leaf(_) | NodeKind::Video(_)
            );
        let mut output = match (display, leaf) {
            (Display::None, _) => compute_hidden_layout(tree, id),
            (Display::Flex, false) => compute_flexbox_layout(tree, id, inputs),
            (Display::Grid, false) => compute_grid_layout(tree, id, inputs),
            (Display::GridLanes, false) => compute_grid_lanes_layout(tree, id, inputs),
            _ => tree.leaf(id, inputs),
        };
        if inputs.run_mode == RunMode::PerformLayout {
            compute_oof_layout(tree, id, &mut output);
        }
        output
    }

    /// For each inline box of a text node, the boxes that stand in it.
    fn inline_groups(&self, id: NodeId) -> Vec<Vec<NodeId>> {
        let node = &self.tree.nodes[id];
        if !matches!(node.kind, NodeKind::Text(_)) {
            return Vec::new();
        }
        node.children
            .iter()
            .map(|child| {
                let mut group = Vec::new();
                self.tree.flatten(std::slice::from_ref(child), &mut group);
                group
            })
            .collect()
    }

    /// The layout of an inline element at its natural size, with its margins.
    fn natural(&mut self, id: NodeId) -> (LayoutOutput, taffy::geometry::Rect<f32>) {
        let inputs = LayoutInput {
            run_mode: RunMode::PerformLayout,
            sizing_mode: SizingMode::InherentSize,
            axis: RequestedAxis::Both,
            known_dimensions: TSize::NONE,
            known_dimensions_are_definite: TSize {
                width: true,
                height: true,
            },
            parent_size: TSize::NONE,
            available_space: TSize {
                width: AvailableSpace::MaxContent,
                height: AvailableSpace::MaxContent,
            },
            vertical_margins_are_collapsible: Line::FALSE,
        };
        let output = self.compute_child_layout(id.taffy(), inputs);
        let (margin, ..) = edges(&self.tree.nodes[id].computed.layout, None);
        (output, margin)
    }

    /// Tells a leaf that places its own children how big they are.
    fn size_held(&mut self, id: NodeId) -> Vec<NodeId> {
        let node = &self.tree.nodes[id];
        if !matches!(&node.kind, NodeKind::Leaf(view) if view.holds_elements()) {
            return Vec::new();
        }
        let children = node.layout_children.clone();
        let sizes: Vec<_> = children
            .iter()
            .map(|&child| {
                let (output, margin) = self.natural(child);
                let size = Size::new(
                    output.size.width + margin.left + margin.right,
                    output.size.height + margin.top + margin.bottom,
                );
                (size, output.baselines.first.map(|at| at + margin.top))
            })
            .collect();
        if let Some(NodeKind::Leaf(view)) = self.tree.nodes.get_mut(id).map(|n| &mut n.kind) {
            view.child_sizes(&sizes);
        }
        children
    }

    /// Moves the children of such a leaf to where it wants them.
    fn place_held(
        &mut self,
        id: NodeId,
        children: &[NodeId],
        size: TSize<f32>,
        parent_width: Option<f32>,
    ) {
        let Node {
            computed,
            kind,
            inherited,
            ..
        } = &mut self.tree.nodes[id];
        let NodeKind::Leaf(view) = kind else {
            return;
        };
        let (_, border, padding) = edges(&computed.layout, parent_width);
        let left = border.left + padding.left;
        let top = border.top + padding.top;
        let content = Size::new(
            (size.width - left - border.right - padding.right).max(0.0),
            (size.height - top - border.bottom - padding.bottom).max(0.0),
        );
        let mut cx = LeafCx::new(self.text, &inherited.text, self.scale, &self.tree.leaf);
        let places = view.place_children(&mut cx, content);
        for (index, &child) in children.iter().enumerate() {
            let place = places.get(index).copied().flatten();
            let (output, margin) = self.natural(child);
            let (_, child_border, child_padding) =
                edges(&self.tree.nodes[child].computed.layout, None);
            let mut layout = taffy::Layout::with_order(index as u32);
            let at = place.map_or(Point::ZERO, |r| r.origin());
            layout.location = taffy::geometry::Point {
                x: left + at.x + margin.left,
                y: top + at.y + margin.top,
            };
            layout.size = output.size;
            layout.scrollable_overflow_rect = output.scrollable_overflow_rect;
            layout.border = child_border;
            layout.padding = child_padding;
            layout.margin = margin;
            self.tree.set_layout(child, layout);
            self.tree.nodes[child].suppressed = place.is_none();
        }
    }

    /// Stretches each child over the content box, as a video does with its
    /// placeholder.
    fn place_filling(&mut self, id: NodeId, size: TSize<f32>, parent_width: Option<f32>) {
        let node = &self.tree.nodes[id];
        if node.layout_children.is_empty() {
            return;
        }
        let (_, border, padding) = edges(&node.computed.layout, parent_width);
        let children = node.layout_children.clone();
        let content = TSize {
            width: (size.width - border.left - border.right - padding.left - padding.right)
                .max(0.0),
            height: (size.height - border.top - border.bottom - padding.top - padding.bottom)
                .max(0.0),
        };
        for (index, child) in children.into_iter().enumerate() {
            let inputs = LayoutInput {
                run_mode: RunMode::PerformLayout,
                sizing_mode: SizingMode::InherentSize,
                axis: RequestedAxis::Both,
                known_dimensions: content.map(Some),
                known_dimensions_are_definite: TSize {
                    width: true,
                    height: true,
                },
                parent_size: content.map(Some),
                available_space: content.map(AvailableSpace::Definite),
                vertical_margins_are_collapsible: Line::FALSE,
            };
            let output = self.compute_child_layout(child.taffy(), inputs);
            let (_, child_border, child_padding) =
                edges(&self.tree.nodes[child].computed.layout, None);
            let mut layout = taffy::Layout::with_order(index as u32);
            layout.location = taffy::geometry::Point {
                x: border.left + padding.left,
                y: border.top + padding.top,
            };
            layout.size = output.size;
            layout.scrollable_overflow_rect = output.scrollable_overflow_rect;
            layout.border = child_border;
            layout.padding = child_padding;
            self.tree.set_layout(child, layout);
        }
    }

    /// Reserves room in the text for its inline elements.
    fn size_inline(&mut self, id: NodeId, groups: &[Vec<NodeId>]) {
        let mut sizes = Vec::with_capacity(groups.len());
        for group in groups {
            let (mut width, mut height) = (0.0_f32, 0.0_f32);
            let mut baseline = None;
            for &child in group {
                let (output, margin) = self.natural(child);
                width += output.size.width + margin.left + margin.right;
                height = height.max(output.size.height + margin.top + margin.bottom);
                baseline = baseline.or(output.baselines.first.map(|at| at + margin.top));
            }
            sizes.push((width, height, baseline));
        }
        if let Some(NodeKind::Text(text)) = self.tree.nodes.get_mut(id).map(|n| &mut n.kind) {
            let boxes: Vec<InlineBox> = text
                .content
                .boxes
                .iter()
                .zip(sizes)
                .map(|(slot, (width, height, own))| InlineBox {
                    width,
                    height,
                    align: match slot.align {
                        BoxAlign::Raised { by, .. } => BoxAlign::Raised {
                            baseline: own.unwrap_or(height),
                            by,
                        },
                        exact @ (BoxAlign::Top
                        | BoxAlign::Middle
                        | BoxAlign::Bottom
                        | BoxAlign::StartSide
                        | BoxAlign::EndSide) => exact,
                        // Text inside the element lines up with the text around it; anything
                        // else, such as an icon or a picture, is centered on the capitals.
                        _ => own.map_or(BoxAlign::CapHeight, BoxAlign::OwnBaseline),
                    },
                    ..*slot
                })
                .collect();
            text.set_boxes(&boxes);
        }
    }

    /// Moves the inline elements to where the text put their boxes.
    fn place_inline(
        &mut self,
        id: NodeId,
        groups: &[Vec<NodeId>],
        width: f32,
        parent_width: Option<f32>,
    ) {
        let node = &mut self.tree.nodes[id];
        let Node {
            computed,
            kind,
            inherited,
            ..
        } = node;
        let NodeKind::Text(text) = kind else {
            return;
        };
        let (_, border, padding) = edges(&computed.layout, parent_width);
        let content = width - border.left - border.right - padding.left - padding.right;
        let shaped = text.measure(
            self.text,
            &inherited.text,
            Some(content.max(0.0)),
            self.scale,
        );
        for (index, group) in groups.iter().enumerate() {
            let placed = shaped.boxes().iter().find(|b| b.id == index as u64);
            let mut x = border.left + padding.left + placed.map_or(0.0, |b| b.rect.x);
            let y = border.top + padding.top + placed.map_or(0.0, |b| b.rect.y);
            for &child in group {
                let (output, margin) = self.natural(child);
                let (_, child_border, child_padding) =
                    edges(&self.tree.nodes[child].computed.layout, None);
                let mut layout = taffy::Layout::with_order(index as u32);
                layout.location = taffy::geometry::Point {
                    x: x + margin.left,
                    y: y + margin.top,
                };
                layout.size = output.size;
                layout.scrollable_overflow_rect = output.scrollable_overflow_rect;
                layout.border = child_border;
                layout.padding = child_padding;
                layout.margin = margin;
                x += output.size.width + margin.left + margin.right;
                self.tree.set_layout(child, layout);
                // Cut off with the text, so it must not show.
                self.tree.nodes[child].suppressed = placed.is_none();
            }
        }
    }
}

pub(crate) type Sides = taffy::geometry::Rect<f32>;

/// Margin, border and padding in pixels.
pub(crate) fn edges(style: &taffy::Style, parent_width: Option<f32>) -> (Sides, Sides, Sides) {
    use taffy::util::ResolveOrZero;
    let none = |_, _| 0.0;
    (
        style.margin.resolve_or_zero(parent_width, none),
        style.border.resolve_or_zero(parent_width, sized::border),
        style.padding.resolve_or_zero(parent_width, none),
    )
}

/// What lies around the view of a box: its border, and the room kept free for
/// scrollbars.
pub(crate) fn frame(layout: &taffy::Layout) -> mara_types::Insets {
    let (border, bars) = (layout.border, layout.scrollbar_size);
    let mut frame = mara_types::Insets::new(
        border.top,
        border.right,
        border.bottom + bars.height,
        border.left,
    );
    if bars.width != 0.0 {
        // The bar stands where lines end.
        *(match layout.scrollable_overflow_rect.is_reversed().x {
            true => &mut frame.left,
            false => &mut frame.right,
        }) += bars.width;
    }
    frame
}

/// The size of the content box, without the room kept free for scrollbars.
pub(crate) fn content_size(layout: &taffy::Layout) -> Size {
    let bars = layout.scrollbar_size;
    Size::new(
        (layout.content_box_width() - bars.width).max(0.0),
        (layout.content_box_height() - bars.height).max(0.0),
    )
}

/// The size of a video nothing sizes, in logical pixels.
const VIDEO_SIZE: Size = Size::new(320.0, 180.0);

/// Natural size of a replaced element, keeping its proportions when one side is given.
fn with_aspect(known: TSize<Option<f32>>, natural: Size) -> TSize<f32> {
    let ratio = (natural.height > 0.0).then_some(natural.width / natural.height);
    match (known.width, known.height, ratio) {
        (Some(width), Some(height), _) => TSize { width, height },
        (Some(width), None, Some(ratio)) => TSize {
            width,
            height: width / ratio,
        },
        (None, Some(height), Some(ratio)) => TSize {
            width: height * ratio,
            height,
        },
        (width, height, _) => TSize {
            width: width.unwrap_or(natural.width),
            height: height.unwrap_or(natural.height),
        },
    }
}

/// Where an image lands inside `box_size`: the part of the image used (in image
/// pixels, `None` for all of it) and the area covered, relative to the box.
pub(crate) fn fit_image(
    fit: ImageFit,
    image: Size,
    box_size: Size,
) -> (Option<mara_types::Rect>, mara_types::Rect) {
    use mara_types::Rect;
    let whole = Rect::new(0.0, 0.0, box_size.width, box_size.height);
    if image.width <= 0.0 || image.height <= 0.0 || whole.is_empty() {
        return (None, whole);
    }
    let (sx, sy) = (box_size.width / image.width, box_size.height / image.height);
    match fit {
        ImageFit::Fill => (None, whole),
        ImageFit::Cover => {
            let s = sx.max(sy);
            let (w, h) = (box_size.width / s, box_size.height / s);
            let src = Rect::new((image.width - w) * 0.5, (image.height - h) * 0.5, w, h);
            (Some(src), whole)
        }
        ImageFit::Contain => {
            let s = sx.min(sy);
            let (w, h) = (image.width * s, image.height * s);
            let dest = Rect::new(
                (box_size.width - w) * 0.5,
                (box_size.height - h) * 0.5,
                w,
                h,
            );
            (None, dest)
        }
    }
}

pub(crate) struct ChildIds<'a>(std::slice::Iter<'a, NodeId>);

impl Iterator for ChildIds<'_> {
    type Item = taffy::NodeId;

    fn next(&mut self) -> Option<taffy::NodeId> {
        self.0.next().map(|id| id.taffy())
    }
}

impl TraversePartialTree for LayoutTree<'_> {
    type ChildIter<'a>
        = ChildIds<'a>
    where
        Self: 'a;

    fn child_ids(&self, parent: taffy::NodeId) -> Self::ChildIter<'_> {
        ChildIds(self.tree.placed_children(NodeId::from_taffy(parent)).iter())
    }

    fn child_count(&self, parent: taffy::NodeId) -> usize {
        self.node(parent).layout_children.len()
    }

    fn get_child_id(&self, parent: taffy::NodeId, index: usize) -> taffy::NodeId {
        self.tree.placed_children(NodeId::from_taffy(parent))[index].taffy()
    }
}

impl LayoutPartialTree for LayoutTree<'_> {
    type CoreContainerStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;
    type CustomIdent = String;

    fn resolve_calc_value(&self, handle: taffy::style::CalcHandle, parent: f32) -> f32 {
        answer(&self.tree.sized, handle, parent)
    }

    fn get_core_container_style(&self, id: taffy::NodeId) -> Self::CoreContainerStyle<'_> {
        self.style(id)
    }

    fn set_unrounded_layout(&mut self, id: taffy::NodeId, layout: &taffy::Layout) {
        self.tree.set_layout(NodeId::from_taffy(id), *layout);
    }

    fn compute_child_layout(&mut self, id: taffy::NodeId, inputs: LayoutInput) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            return compute_hidden_layout(self, id);
        }
        compute_cached_layout(self, id, inputs, |tree, id, inputs| {
            if let Some(height) = tree.natural_height(id, &inputs) {
                return height;
            }
            #[cfg(test)]
            tests::MISSES.set(tests::MISSES.get() + 1);
            match tree.tree.parts.caption(NodeId::from_taffy(id)) {
                Some(caption) => tree.captioned(id, inputs, caption),
                None => tree.compute_own(id, inputs),
            }
        })
    }
}

impl LayoutContainingBlock for LayoutTree<'_> {
    type OofItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    fn get_oof_item_style(&self, id: taffy::NodeId) -> Self::OofItemStyle<'_> {
        self.style(id)
    }

    fn clear_hoisted_children(&mut self, id: taffy::NodeId) {
        self.node_mut(id).hoisted.clear();
    }

    fn add_hoisted_children(&mut self, id: taffy::NodeId, hoisted: &[taffy::NodeId]) {
        self.node_mut(id).hoisted.extend_from_slice(hoisted);
    }
}

impl CacheTree for LayoutTree<'_> {
    fn cache_get(&self, id: taffy::NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        let node = self.node(id);
        node.cache.get(&node.cache_input(*input))
    }

    fn cache_store(&mut self, id: taffy::NodeId, input: &LayoutInput, output: LayoutOutput) {
        let node = self.node_mut(id);
        let input = node.cache_input(*input);
        node.cache.store(&input, output);
    }

    fn cache_clear(&mut self, id: taffy::NodeId) {
        self.node_mut(id).cache.clear();
    }
}

impl LayoutFlexboxContainer for LayoutTree<'_> {
    type FlexboxContainerStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    fn get_flexbox_container_style(&self, id: taffy::NodeId) -> &taffy::Style {
        self.style(id)
    }

    fn get_flexbox_child_style(&self, id: taffy::NodeId) -> &taffy::Style {
        self.style(id)
    }
}

impl LayoutGridContainer for LayoutTree<'_> {
    type GridContainerStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a taffy::Style
    where
        Self: 'a;

    fn get_grid_container_style(&self, id: taffy::NodeId) -> &taffy::Style {
        self.style(id)
    }

    fn get_grid_child_style(&self, id: taffy::NodeId) -> &taffy::Style {
        self.style(id)
    }

    fn set_detailed_grid_info(&mut self, id: taffy::NodeId, info: taffy::DetailedGridInfo<String>) {
        if self.node(id).computed.paint.gap_lines().is_some() {
            self.tree.gaps.note_grid(NodeId::from_taffy(id), info);
        }
    }

    fn set_detailed_grid_lanes_info(
        &mut self,
        id: taffy::NodeId,
        info: taffy::DetailedGridLanesInfo<String>,
    ) {
        if self.node(id).computed.paint.gap_lines().is_some() {
            self.tree.gaps.note_lanes(NodeId::from_taffy(id), info);
        }
    }
}

impl Tree {
    /// Lays out whatever is dirty for a viewport in logical pixels, then updates
    /// scroll ranges and canvas sizes, and starts glides for what moved. Returns
    /// how often it went through: more than once only when something glides to a
    /// size of the content that may have changed.
    pub fn compute_layout(
        &mut self,
        text: &mut TextSystem,
        viewport: Size,
        scale: f32,
        now: Option<Instant>,
    ) -> u64 {
        self.sort_children();
        self.forget_gaps();
        let mut passes = 1;
        if self.aim_fits(text, viewport, scale, now) {
            passes += 1;
        }
        self.layout_once(text, viewport, scale);
        if self.follow_content(viewport, now) {
            self.layout_once(text, viewport, scale);
            passes += 1;
        }
        self.finish_layout(now);
        passes
    }

    fn layout_once(&mut self, text: &mut TextSystem, viewport: Size, scale: f32) {
        self.prepare_sized();
        self.layout_window(text, viewport, scale);
        // A bound by content is known once the element has been laid out. It can
        // change the room of another one, but does not go back and forth forever.
        for _ in 0..3 {
            if !self.measure_bounds(text, scale) {
                break;
            }
            self.layout_window(text, viewport, scale);
        }
        self.layout_dirty = false;
    }

    fn layout_window(&mut self, text: &mut TextSystem, viewport: Size, scale: f32) {
        let root = self.root.taffy();
        let available = TSize {
            width: AvailableSpace::Definite(viewport.width),
            height: AvailableSpace::Definite(viewport.height),
        };
        let mut layout = LayoutTree {
            tree: self,
            text,
            scale,
        };
        compute_root_layout(&mut layout, root, available);
        self.layout_overlays(text, viewport, scale);
    }

    /// Scroll ranges, canvas sizes and glides, after sizes are known.
    pub(crate) fn finish_layout(&mut self, now: Option<Instant>) {
        let reduced = self.reduced_motion;
        self.containers_stale = !self.containers.is_empty();
        let mut sticking = Vec::new();
        let mut gliding = Vec::new();
        for (id, node) in &mut self.nodes {
            let old_max = node.scroll_max;
            let glide = node.computed.transitions.iter().rev().find(|t| t.glides());
            if let Some(timing) = glide.map(|t| t.timing) {
                let at = Point::new(node.layout.location.x, node.layout.location.y);
                if let Some(old) = node.placed
                    && !reduced
                    && ((old.x - at.x).abs() > 0.01 || (old.y - at.y).abs() > 0.01)
                {
                    let delta = Point::new(old.x - at.x, old.y - at.y);
                    NodeAnim::glide(&mut node.anim, &node.computed, delta, timing, now);
                    self.animating.insert(id);
                    gliding.push(id);
                }
                node.placed = Some(at);
            } else {
                node.placed = None;
            }
            let overflow = node.computed.layout.overflow;
            let scrollable = |o: taffy::style::Overflow| o.is_scroll_container();
            node.scroll_max = Point::new(
                if scrollable(overflow.x) {
                    node.layout.scroll_width()
                } else {
                    0.0
                },
                if scrollable(overflow.y) {
                    node.layout.scroll_height()
                } else {
                    0.0
                },
            );
            if node.scroll != Point::ZERO {
                node.scroll = node.clamp_scroll(node.scroll);
            }
            if node.computed.paint.stick_to_end && scrollable(overflow.y) {
                sticking.push((id, old_max.y));
            }
            if let NodeKind::Canvas { canvas, .. } = node.kind {
                let l = &node.layout;
                let content = Size::new(l.content_box_width(), l.content_box_height());
                if canvas.try_with(|old| old.size != content) == Some(true) {
                    node.redraw_canvas(Some(content));
                }
            }
        }
        for (id, old_max) in sticking {
            self.stick_to_end(id, old_max);
        }
        self.hold_snapped();
        for id in gliding {
            self.forget_reach(id);
        }
    }

    /// Follows the end of growing content, unless the user has scrolled away.
    fn stick_to_end(&mut self, id: NodeId, old_max: f32) {
        let heading = self.scroll_target(id).y;
        let settled = self
            .scroller(id)
            .is_some_and(|s| std::mem::replace(&mut s.settled, true));
        if !settled || heading >= old_max - 1.0 {
            let end = self.nodes[id].scroll_max.y;
            let x = self.nodes[id].scroll.x;
            // At once: a glide would lag behind content that keeps arriving.
            self.scroll_to(id, Point::new(x, end), false);
        }
    }
}
