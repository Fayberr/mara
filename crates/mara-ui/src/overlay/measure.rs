//! Measuring overlays: each is laid out on its own, apart from the page.

use super::{Anchor, Resize};
use crate::layout::LayoutTree;
use crate::text::TextSystem;
use crate::tree::{NodeId, NodeKind, Tree};
use mara_types::Size;
use std::time::Instant;
use taffy::compute_root_layout;
use taffy::geometry::Size as TSize;
use taffy::style::AvailableSpace;

/// What a tooltip in a popup may use in a window narrower than this.
pub(super) const TOOLTIP_WIDTH: f32 = 320.0;

impl Tree {
    /// Lays out overlays whose content changed, limited only by the window,
    /// and records how large they want to be.
    pub(crate) fn layout_overlays(&mut self, text: &mut TextSystem, viewport: Size, scale: f32) {
        for root in self.overlay_roots() {
            let Some(node) = self.nodes.get_mut(root) else {
                continue;
            };
            if !node.cache.is_empty() {
                continue;
            }
            let NodeKind::Overlay(state) = &node.kind else {
                continue;
            };
            let options = state.options;
            if options.anchor == Anchor::Window {
                self.layout_alone(root, text, viewport, scale);
            } else {
                let inner = |v: f32| (v - 2.0 * options.margin).max(0.0);
                let window = Size::new(inner(viewport.width), inner(viewport.height));
                // Where it may leave the window, measure what it wants on the
                // screen.
                let screen = (!options.inside && !self.popup_areas.is_empty()).then(|| {
                    let all = self.popup_areas.iter().fold(viewport, |s, a| {
                        Size::new(s.width.max(a.width), s.height.max(a.height))
                    });
                    Size::new(inner(all.width), inner(all.height))
                });
                // Text wraps as it would in the window. A tooltip is not part
                // of it, so a narrow window does not fold it up.
                let width = match screen {
                    Some(screen) if options.passive => {
                        window.width.max(TOOLTIP_WIDTH.min(screen.width))
                    }
                    _ => window.width,
                };
                let mut max = Size::new(width, screen.map_or(window.height, |s| s.height));
                self.limit_overlay(root, max);
                let available = |max: Size| match screen {
                    Some(_) => max,
                    None => viewport,
                };
                self.layout_alone(root, text, available(max), scale);
                // Content that does not go that narrow gets a wider popup.
                if let Some(screen) = screen
                    && let Some(wider) = self.insisted_width(root)
                {
                    max.width = wider.min(screen.width);
                    self.limit_overlay(root, max);
                    self.layout_alone(root, text, max, scale);
                }
                // A tooltip's box fits its lines, also where they are wrapped
                // narrower than it may be.
                if options.passive {
                    let spare = self.spare_width(root, text, scale);
                    if spare > 1.0 {
                        max.width = (self.nodes[root].layout.size.width - spare).ceil();
                        self.limit_overlay(root, max);
                        self.layout_alone(root, text, available(max), scale);
                    }
                }
            }
            let size = self.nodes[root].layout.size;
            if let Some(state) = self.overlay_state_mut(root) {
                state.natural = Size::new(size.width, size.height);
            }
        }
    }

    fn limit_overlay(&mut self, root: NodeId, max: Size) {
        if let Some(node) = self.nodes.get_mut(root) {
            node.computed.layout.max_size = TSize {
                width: taffy::style::LengthPercentageAuto::length(max.width),
                height: taffy::style::LengthPercentageAuto::length(max.height),
            };
            node.computed.layout.min_size.width = taffy::style::LengthPercentageAuto::auto();
            node.cache.clear();
        }
    }

    /// The width no line of the wrapped text in an overlay reaches, or zero
    /// without wrapped text.
    fn spare_width(&mut self, root: NodeId, text: &mut TextSystem, scale: f32) -> f32 {
        let mut spare: Option<f32> = None;
        let mut next = vec![root];
        while let Some(id) = next.pop() {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            next.extend_from_slice(&node.layout_children);
            let layout = node.layout;
            if let NodeKind::Text(content) = &mut node.kind {
                let width = layout.content_box_width();
                let shaped = content.peek(text, &node.inherited.text, Some(width), scale);
                // Columns and what stands beside the text take up the rest.
                if shaped.line_room(0).is_none() && shaped.lines().len() > 1 {
                    let widest = shaped.lines().iter().map(|l| l.width).fold(0.0, f32::max);
                    let free = (width - widest).max(0.0);
                    spare = Some(spare.map_or(free, |s| s.min(free)));
                }
            }
        }
        spare.unwrap_or(0.0)
    }

    /// The width an overlay's content needs, when that is more than it got.
    fn insisted_width(&self, root: NodeId) -> Option<f32> {
        let node = self.nodes.get(root)?;
        let child = self.nodes.get(node.layout_children.first().copied()?)?;
        let overflow = child.layout.scrollable_overflow_rect;
        let inside = overflow.right() - overflow.left();
        let wanted = child.layout.size.width.max(inside);
        (wanted > node.layout.size.width + 0.5).then_some(wanted)
    }

    fn layout_alone(&mut self, root: NodeId, text: &mut TextSystem, viewport: Size, scale: f32) {
        let available = TSize {
            width: AvailableSpace::Definite(viewport.width),
            height: AvailableSpace::Definite(viewport.height),
        };
        let mut layout = LayoutTree {
            tree: self,
            text,
            scale,
        };
        compute_root_layout(&mut layout, root.taffy(), available);
        // It goes where it is placed, not to the side of the window lines start from.
        if let Some(node) = self.nodes.get_mut(root) {
            node.layout.location.x = 0.0;
        }
    }

    /// Lays overlays out again within the room on the side they are placed.
    pub fn resize_overlays(
        &mut self,
        limits: Vec<Resize>,
        text: &mut TextSystem,
        viewport: Size,
        scale: f32,
        now: Option<Instant>,
    ) {
        for Resize {
            root,
            max,
            min_width,
            popup,
        } in limits
        {
            let Some(node) = self.nodes.get_mut(root) else {
                continue;
            };
            node.computed.layout.max_size = TSize {
                width: taffy::style::LengthPercentageAuto::length(max.width),
                height: taffy::style::LengthPercentageAuto::length(max.height),
            };
            if min_width > 0.0 {
                node.computed.layout.min_size.width =
                    taffy::style::LengthPercentageAuto::length(min_width);
            }
            node.cache.clear();
            let available = match popup {
                true => max,
                false => viewport,
            };
            self.layout_alone(root, text, available, scale);
        }
        self.finish_layout(now);
    }
}
