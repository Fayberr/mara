//! The content of a gliding box, laid out for the size the box is shown at.
//!
//! Layout knows only where a glide ends, and everything but painting goes by that. So just before
//! painting the content is laid out once more for the box as it is in this frame, as a browser does
//! while a width changes, and right after painting all is put back. Letters keep their size, a
//! centered label stays in the middle, and lines break where the box ends right now.

use super::{Gaps, LayoutTree};
use crate::text::TextSystem;
use crate::tree::{NodeId, NodeKind, PutBack, Tree};
use rustc_hash::FxHashSet;
use taffy::geometry::{Line, Size as TSize};
use taffy::style::AvailableSpace;
use taffy::{LayoutInput, LayoutPartialTree, RequestedAxis, RunMode, SizingMode};

/// What layout had found out about one element.
struct Kept {
    id: NodeId,
    layout: taffy::Layout,
    cache: taffy::Cache,
    hoisted: Vec<taffy::NodeId>,
    suppressed: bool,
}

struct AtRest {
    nodes: Vec<Kept>,
    gaps: Gaps,
}

impl Tree {
    /// Lays out what is in the gliding boxes for the sizes they have now. Reached only through the
    /// hooks in `tree/shared.rs`, so a program without such boxes is linked without it.
    pub(crate) fn lay_out_present(&mut self, text: &mut TextSystem, scale: f32) -> Option<PutBack> {
        let sizes = self.present_sizes();
        if sizes.is_empty() {
            return None;
        }
        let mut rest = AtRest {
            nodes: Vec::new(),
            gaps: self.gaps.clone(),
        };
        // From the outside in: a box that glides in another one has a size of its own.
        let mut boxes: Vec<_> = sizes
            .into_iter()
            .map(|(id, size)| (self.path_to(id).len(), id, size))
            .collect();
        boxes.sort_unstable_by_key(|&(depth, id, _)| (depth, id));
        let mut known = FxHashSet::default();
        for (_, id, size) in boxes {
            let inside = self.subtree(id);
            // Rows come and go with its layout, so such a list keeps its final one.
            let list = |&id: &NodeId| matches!(self.nodes[id].kind, NodeKind::VirtualList(_));
            if inside.iter().any(list) {
                continue;
            }
            for &id in &inside {
                if known.insert(id) {
                    let node = &self.nodes[id];
                    rest.nodes.push(Kept {
                        id,
                        layout: node.layout,
                        cache: node.cache.clone(),
                        hoisted: node.hoisted.clone(),
                        suppressed: node.suppressed,
                    });
                }
            }
            let parent = self.parent_content(id);
            let mut layout = LayoutTree {
                tree: self,
                text,
                scale,
            };
            layout.compute_child_layout(
                id.taffy(),
                LayoutInput {
                    run_mode: RunMode::PerformLayout,
                    sizing_mode: SizingMode::InherentSize,
                    axis: RequestedAxis::Both,
                    known_dimensions: size.map(Some),
                    known_dimensions_are_definite: TSize {
                        width: true,
                        height: true,
                    },
                    parent_size: parent,
                    available_space: size.map(AvailableSpace::Definite),
                    vertical_margins_are_collapsible: Line::FALSE,
                },
            );
            self.keep_own_ways(id, &inside, &rest);
        }
        Some(Box::new(move |tree| tree.put_to_rest(rest)))
    }

    /// What moves by itself in the box at `outer` is on its way from its old place to its final
    /// one, and does not follow the box as well.
    fn keep_own_ways(&mut self, outer: NodeId, inside: &[NodeId], rest: &AtRest) {
        let inside: FxHashSet<NodeId> = inside.iter().copied().collect();
        for kept in rest.nodes.iter().filter(|k| inside.contains(&k.id)) {
            let Some(node) = self.nodes.get_mut(kept.id).filter(|_| kept.id != outer) else {
                continue;
            };
            let Some(anim) = &node.anim else {
                continue;
            };
            if anim.morph.is_some() {
                node.layout = kept.layout;
            } else if anim.offset() != mara_types::Point::ZERO {
                node.layout.location = kept.layout.location;
            }
        }
    }

    fn parent_content(&self, id: NodeId) -> TSize<Option<f32>> {
        let mut next = self.nodes.get(id).and_then(|n| n.parent);
        while let Some(node) = next.and_then(|id| self.nodes.get(id)) {
            if !matches!(node.kind, NodeKind::Fragment { .. }) {
                let l = &node.layout;
                return TSize {
                    width: Some(l.content_box_width()),
                    height: Some(l.content_box_height()),
                };
            }
            next = node.parent;
        }
        TSize::NONE
    }

    /// Puts back what layout had found, which everything but painting goes by.
    fn put_to_rest(&mut self, rest: AtRest) {
        self.gaps = rest.gaps;
        for kept in rest.nodes {
            let Some(node) = self.nodes.get_mut(kept.id) else {
                continue;
            };
            node.cache = kept.cache;
            node.hoisted = kept.hoisted;
            node.suppressed = kept.suppressed;
            self.set_layout(kept.id, kept.layout);
        }
    }
}
