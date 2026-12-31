//! Children with a part of their own: a caption that stands in the border of a box, and what a
//! box is cut to.

use super::{LayoutTree, edges, sized_key};
use crate::tree::{NodeId, Tree};
use crate::units::Align;
use mara_types::Size;
use rustc_hash::FxHashMap;
use taffy::geometry::{Line, Point, Size as TSize};
use taffy::style::{AvailableSpace, Display, LengthPercentage, LengthPercentageAuto};
use taffy::{LayoutInput, LayoutOutput, LayoutPartialTree, RequestedAxis, RunMode, SizingMode};

/// What an element is to its parent, if not a common child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    Caption(Align),
    Mask,
}

/// By parent. Few boxes have any.
#[derive(Default)]
pub(crate) struct Parts {
    captions: FxHashMap<NodeId, (NodeId, Align)>,
    masks: FxHashMap<NodeId, NodeId>,
}

impl Parts {
    pub fn note(&mut self, parent: NodeId, child: NodeId, part: Part) {
        match part {
            Part::Caption(align) => drop(self.captions.insert(parent, (child, align))),
            Part::Mask => drop(self.masks.insert(parent, child)),
        }
    }

    pub fn forget(&mut self, parent: NodeId) {
        self.captions.remove(&parent);
        self.masks.remove(&parent);
    }

    #[inline]
    pub fn caption(&self, of: NodeId) -> Option<(NodeId, Align)> {
        if self.captions.is_empty() {
            return None;
        }
        self.captions.get(&of).copied()
    }

    /// The element that a box is cut to.
    #[inline]
    pub fn mask(&self, of: NodeId) -> Option<NodeId> {
        if self.masks.is_empty() {
            return None;
        }
        self.masks.get(&of).copied()
    }
}

/// Where the border of a box with a caption is, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Notch {
    /// How far the border lies below the top of the box.
    pub lower: f32,
    /// The gap in it, from the left side of the box.
    pub from: f32,
    pub to: f32,
}

impl Tree {
    pub(crate) fn notch(&self, id: NodeId) -> Option<Notch> {
        let (caption, _) = self.parts.caption(id)?;
        let (own, caption) = (&self.nodes.get(id)?.layout, self.nodes.get(caption)?);
        let l = &caption.layout;
        let gone = caption.computed.layout.display == Display::None || l.size.width <= 0.0;
        (!gone).then(|| Notch {
            lower: ((l.size.height - own.border.top) * 0.5).max(0.0),
            from: l.location.x,
            to: l.location.x + l.size.width,
        })
    }

    /// Lets layout see another upper border and lower bound of the width than the style has.
    fn widen(&mut self, id: NodeId, top: f32, width: Option<f32>) {
        let change = |style: &mut taffy::Style| {
            style.border.top = LengthPercentage::length(top);
            if let Some(width) = width.filter(|_| style.min_size.width.is_auto()) {
                style.min_size.width = LengthPercentageAuto::length(width);
            }
        };
        let node = &mut self.nodes[id];
        change(&mut node.computed.layout);
        if node.sized
            && let Some(sized) = self.sized.get_mut(&sized_key(id))
        {
            change(&mut sized.style);
        }
    }
}

impl LayoutTree<'_> {
    /// Lays out a box whose border has a caption in it. What is in the box begins below the
    /// caption, as if the border were that wide.
    pub(super) fn captioned(
        &mut self,
        id: taffy::NodeId,
        inputs: LayoutInput,
        (caption, align): (NodeId, Align),
    ) -> LayoutOutput {
        let key = NodeId::from_taffy(id);
        let own = self.tree.nodes[key].computed.layout.clone();
        let hidden = |style: &taffy::Style| style.display == Display::None;
        if hidden(&own) || hidden(&self.tree.nodes[caption].computed.layout) {
            return self.compute_own(id, inputs);
        }
        let (_, border, padding) = edges(&own, inputs.parent_size.width);
        let sides = [border.left + padding.left, border.right + padding.right];
        let around = sides[0] + sides[1];
        let known = inputs.known_dimensions.width;
        let room = known.or(match inputs.available_space.width {
            AvailableSpace::Definite(width) => Some(width),
            _ => None,
        });
        let mut size = self.caption_size(caption, room.map(|room| (room - around).max(0.0)));
        let sized = self
            .tree
            .sized
            .get(&sized_key(key))
            .map(|s| s.style.clone());
        let widest = (known.is_none() && own.size.width.is_auto()).then_some(size.width + around);
        let widest = widest.map(|width| room.map_or(width, |room| width.min(room)));
        self.tree.widen(key, size.height.max(border.top), widest);
        let mut output = self.compute_own(id, inputs);
        // In less room than expected the caption can take more lines.
        let inner = (output.size.width - around).max(0.0);
        if inputs.run_mode == RunMode::PerformLayout && size.width > inner + 0.01 {
            size = self.caption_size(caption, Some(inner));
            self.tree.widen(key, size.height.max(border.top), None);
            output = self.compute_own(id, inputs);
        }
        self.tree.nodes[key].computed.layout = own;
        if let (Some(style), Some(sized)) = (sized, self.tree.sized.get_mut(&sized_key(key))) {
            sized.style = style;
        }
        if inputs.run_mode != RunMode::PerformLayout {
            return output;
        }
        let free = (output.size.width - around - size.width).max(0.0);
        let rtl = self.tree.nodes[key].is_rtl();
        let x = match align {
            Align::Center => free * 0.5,
            Align::End if !rtl => free,
            Align::End => 0.0,
            _ if rtl => free,
            _ => 0.0,
        };
        let result = self.lay_caption(caption, size);
        let (_, caption_border, caption_padding) =
            edges(&self.tree.nodes[caption].computed.layout, None);
        let mut layout = taffy::Layout::with_order(0);
        layout.location = Point {
            x: sides[0] + x,
            y: ((border.top - size.height) * 0.5).max(0.0),
        };
        layout.size = result.size;
        layout.scrollable_overflow_rect = result.scrollable_overflow_rect;
        layout.border = caption_border;
        layout.padding = caption_padding;
        self.tree.set_layout(caption, layout);
        output
    }

    /// Its natural size, or the one it takes in less room.
    fn caption_size(&mut self, id: NodeId, room: Option<f32>) -> Size {
        let mut measure = |width: AvailableSpace, known: Option<f32>| {
            let inputs = LayoutInput {
                run_mode: RunMode::ComputeSize,
                known_dimensions: TSize {
                    width: known,
                    height: None,
                },
                ..inputs(width)
            };
            let size = self.compute_child_layout(id.taffy(), inputs).size;
            Size::new(size.width, size.height)
        };
        let natural = measure(AvailableSpace::MaxContent, None);
        match room.filter(|&room| room < natural.width) {
            Some(room) => measure(AvailableSpace::Definite(room), Some(room)),
            None => natural,
        }
    }

    fn lay_caption(&mut self, id: NodeId, size: Size) -> LayoutOutput {
        let known = TSize {
            width: Some(size.width),
            height: Some(size.height),
        };
        let inputs = LayoutInput {
            known_dimensions: known,
            parent_size: known,
            ..inputs(AvailableSpace::Definite(size.width))
        };
        self.compute_child_layout(id.taffy(), inputs)
    }
}

fn inputs(width: AvailableSpace) -> LayoutInput {
    LayoutInput {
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
            width,
            height: AvailableSpace::MaxContent,
        },
        vertical_margins_are_collapsible: Line::FALSE,
    }
}
