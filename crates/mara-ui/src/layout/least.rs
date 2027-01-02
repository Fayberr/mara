//! The least height of a box whose width is known.
//!
//! Flex layout asks a column's item for its natural height and then for the least
//! one it can shrink to. For rows and columns of ordinary content the two are the
//! same, so the second answer is the first. In a long list that saves a third of
//! laying out every row for another width.

use super::LayoutTree;
use crate::element::BoxLayout;
use crate::tree::{NodeId, NodeKind};
use taffy::style::{AvailableSpace, Display, FlexWrap};
use taffy::{CacheTree, LayoutInput, LayoutOutput, RequestedAxis, RunMode};

/// Looking at more than this can take longer than it saves.
const NODES: usize = 24;

impl LayoutTree<'_> {
    /// What was found for the natural height, if `inputs` ask for the least one and
    /// it has to be the same.
    pub(super) fn natural_height(
        &self,
        id: taffy::NodeId,
        inputs: &LayoutInput,
    ) -> Option<LayoutOutput> {
        #[cfg(test)]
        if super::tests::ASK_AGAIN.get() {
            return None;
        }
        if inputs.run_mode != RunMode::ComputeSize
            || inputs.axis != RequestedAxis::Vertical
            || inputs.available_space.height != AvailableSpace::MinContent
            || inputs.known_dimensions.width.is_none()
            || inputs.known_dimensions.height.is_some()
        {
            return None;
        }
        // Without anything inside it is as quick to ask again.
        let key = NodeId::from_taffy(id);
        if self.tree.nodes[key].layout_children.is_empty() {
            return None;
        }
        let mut natural = *inputs;
        natural.available_space.height = AvailableSpace::MaxContent;
        let found = self.cache_get(id, &natural)?;
        let mut left = NODES;
        self.has_one_height(key, true, &mut left).then_some(found)
    }

    /// Whether the height of a box follows from its width alone.
    fn has_one_height(&self, id: NodeId, outermost: bool, left: &mut usize) -> bool {
        let node = &self.tree.nodes[id];
        let style = &node.computed.layout;
        if *left == 0 || node.sized || style.aspect_ratio.is_some() {
            return false;
        }
        *left -= 1;
        if node.layout_children.is_empty() {
            return match &node.kind {
                NodeKind::Text(_) => !crate::text::cuts_to_height(&node.inherited.text),
                NodeKind::Box(_) | NodeKind::Image { .. } | NodeKind::Path(_) => true,
                NodeKind::Divider | NodeKind::Spacer | NodeKind::Leaf(_) => true,
                _ => false,
            };
        }
        // A bound turns the room for what is inside into a number.
        let bounded = !style.min_size.height.is_auto() || !style.max_size.height.is_auto();
        matches!(node.kind, NodeKind::Box(BoxLayout::Row | BoxLayout::Column))
            && style.display == Display::Flex
            && style.flex_wrap == FlexWrap::NoWrap
            && (outermost || !bounded)
            && self.tree.parts.caption(id).is_none()
            && (node.layout_children.iter()).all(|&child| self.has_one_height(child, false, left))
    }
}
