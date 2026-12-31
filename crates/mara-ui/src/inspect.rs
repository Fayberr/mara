//! Read-only inspection snapshots of mounted nodes, used by headless linters
//! and tooling without leaking layout engine types.

use crate::events::EventKind;
use crate::style::{Background, Role};
use crate::tree::{NodeId, NodeKind};
use crate::ui::Ui;
use mara_types::{Color, Insets, SharedStr, Size};

/// The structural kind of a mounted node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKindInfo {
    Root,
    Row,
    Column,
    Stack,
    Grid,
    Text,
    Image,
    Video,
    Path,
    Canvas,
    Leaf,
    Spacer,
    Divider,
    Fragment,
    Overlay,
    VirtualList,
}

/// Metrics and slice of one visual line from a node's last painted text layout.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLineInfo {
    pub text: SharedStr,
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    pub x: f32,
    pub width: f32,
}

/// Cached layout metrics for a text node's last painted layout.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLayoutInfo {
    pub size: Size,
    pub first_baseline: f32,
    pub is_truncated: bool,
    pub lines: Vec<TextLineInfo>,
}

/// Read-only view of a mounted node's computed style, layout, and text metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeInspect {
    pub kind: NodeKindInfo,
    pub role: Option<Role>,
    pub aria_label: Option<SharedStr>,
    pub test_id: Option<SharedStr>,
    pub is_absolute: bool,
    pub is_clickable: bool,
    pub is_focusable: bool,
    pub is_disabled: bool,
    pub is_visible: bool,
    pub is_exiting: bool,
    pub is_suppressed: bool,
    pub is_animating: bool,
    pub has_transform: bool,
    pub pointer_events: bool,
    pub spaced_justify: bool,
    pub flex_wrap: bool,
    pub opacity: f32,
    pub padding: Insets,
    pub border: Insets,
    pub border_colors: [Color; 4],
    pub has_background: bool,
    pub bg_color: Option<Color>,
    pub has_shadow: bool,
    pub has_margin: bool,
    pub clips_x: bool,
    pub clips_y: bool,
    pub scrolls_x: bool,
    pub scrolls_y: bool,
    pub text_color: Color,
    pub font_size: f32,
    pub font_weight: u16,
    pub ellipsis: bool,
    pub text_wrap: bool,
    pub path_fill: Option<Color>,
    pub path_stroke: Option<(f32, Color)>,
    pub text_layout: Option<TextLayoutInfo>,
}

impl Ui {
    /// Returns a read-only inspection snapshot of `id`, if it exists.
    pub fn inspect(&self, id: NodeId) -> Option<NodeInspect> {
        let node = self.tree.nodes.get(id)?;
        let paint = &node.computed.paint;
        let layout = &node.computed.layout;
        let kind = match &node.kind {
            NodeKind::Root => NodeKindInfo::Root,
            NodeKind::Box(
                crate::element::BoxLayout::Row
                | crate::element::BoxLayout::CellRow
                | crate::element::BoxLayout::HeaderRow,
            ) => NodeKindInfo::Row,
            NodeKind::Box(
                crate::element::BoxLayout::Column
                | crate::element::BoxLayout::ByWidth
                | crate::element::BoxLayout::BySize,
            ) => NodeKindInfo::Column,
            NodeKind::Box(crate::element::BoxLayout::Stack) => NodeKindInfo::Stack,
            NodeKind::Box(crate::element::BoxLayout::Grid | crate::element::BoxLayout::Table) => {
                NodeKindInfo::Grid
            }
            NodeKind::Text(_) => NodeKindInfo::Text,
            NodeKind::Image { .. } => NodeKindInfo::Image,
            NodeKind::Video(_) => NodeKindInfo::Video,
            NodeKind::Path(_) => NodeKindInfo::Path,
            NodeKind::Canvas { .. } => NodeKindInfo::Canvas,
            NodeKind::Leaf(_) => NodeKindInfo::Leaf,
            NodeKind::Spacer => NodeKindInfo::Spacer,
            NodeKind::Divider => NodeKindInfo::Divider,
            NodeKind::Fragment { .. } => NodeKindInfo::Fragment,
            NodeKind::Overlay(_) => NodeKindInfo::Overlay,
            NodeKind::VirtualList(_) => NodeKindInfo::VirtualList,
        };
        let is_clickable = node
            .handlers
            .iter()
            .any(|h| matches!(h.kind, EventKind::Click | EventKind::DoubleClick));
        let border = Insets::new(
            node.layout.border.top,
            node.layout.border.right,
            node.layout.border.bottom,
            node.layout.border.left,
        );
        let padding = Insets::new(
            node.layout.padding.top,
            node.layout.padding.right,
            node.layout.padding.bottom,
            node.layout.padding.left,
        );
        let border_colors =
            std::array::from_fn(|i| paint.border_colors[i].unwrap_or(node.inherited.text.color));
        let (has_background, bg_color) = match &paint.bg {
            Some(Background::Color(c)) => (c.a > 0.01, Some(*c)),
            Some(Background::Gradient(_) | Background::Image(_)) => (true, None),
            None => (paint.layers().is_some(), None),
        };
        let spaced_justify = matches!(
            layout.justify_content,
            taffy::style::JustifyContent::SPACE_BETWEEN
                | taffy::style::JustifyContent::SPACE_AROUND
                | taffy::style::JustifyContent::SPACE_EVENLY
        );
        let flex_wrap = matches!(
            layout.flex_wrap,
            taffy::style::FlexWrap::Wrap | taffy::style::FlexWrap::WrapReverse
        );
        let m = node.layout.margin;
        let has_margin = m.left != 0.0 || m.right != 0.0 || m.top != 0.0 || m.bottom != 0.0;
        let (path_fill, path_stroke) = match &node.kind {
            NodeKind::Path(data) => {
                let fill = data
                    .filled
                    .then(|| data.fill.unwrap_or(node.inherited.text.color));
                let stroke = data.stroke.as_ref().map(|(s, c)| (s.width, *c));
                (fill, stroke)
            }
            _ => (None, None),
        };
        let text_layout = match &node.kind {
            NodeKind::Text(text) => text.shown().map(|shown| {
                let full = shown.text();
                let lines = shown
                    .lines()
                    .iter()
                    .map(|l| {
                        let start = l.range.start.min(full.len());
                        let end = l.range.end.min(full.len());
                        let slice = full.get(start..end.max(start)).unwrap_or_default();
                        TextLineInfo {
                            text: SharedStr::from(slice.to_owned()),
                            top: l.top,
                            height: l.height,
                            baseline: l.baseline,
                            x: l.x,
                            width: l.width,
                        }
                    })
                    .collect();
                TextLayoutInfo {
                    size: shown.size(),
                    first_baseline: shown.first_baseline(),
                    is_truncated: shown.is_truncated(),
                    lines,
                }
            }),
            _ => None,
        };
        Some(NodeInspect {
            kind,
            role: node.computed.meta.role,
            aria_label: node.computed.meta.label.clone(),
            test_id: node.computed.meta.test_id.clone(),
            is_absolute: layout.position == taffy::style::Position::Absolute,
            is_clickable,
            is_focusable: self.focusable(id),
            is_disabled: node.inherited.disabled,
            is_visible: node.inherited.visible && !node.suppressed && !node.exiting,
            is_exiting: node.exiting,
            is_suppressed: node.suppressed,
            is_animating: node.anim.is_some(),
            has_transform: paint.has_transform(),
            pointer_events: node.inherited.pointer_events,
            spaced_justify,
            flex_wrap,
            opacity: paint.opacity,
            padding,
            border,
            border_colors,
            has_background,
            bg_color,
            has_shadow: !paint.shadows.0.is_empty(),
            has_margin,
            clips_x: matches!(
                layout.overflow.x,
                taffy::style::Overflow::Hidden | taffy::style::Overflow::Clip
            ),
            clips_y: matches!(
                layout.overflow.y,
                taffy::style::Overflow::Hidden | taffy::style::Overflow::Clip
            ),
            scrolls_x: layout.overflow.x == taffy::style::Overflow::Scroll,
            scrolls_y: layout.overflow.y == taffy::style::Overflow::Scroll,
            text_color: node.inherited.text.color,
            font_size: node.inherited.text.size,
            font_weight: node.inherited.text.weight,
            ellipsis: node.inherited.text.ellipsis,
            text_wrap: matches!(node.inherited.text.wrap, crate::text::TextWrap::Wrap),
            path_fill,
            path_stroke,
            text_layout,
        })
    }

    /// Layout children of `id` (flattened past fragments).
    pub fn layout_children(&self, id: NodeId) -> &[NodeId] {
        self.tree
            .nodes
            .get(id)
            .map_or(&[], |n| n.layout_children.as_slice())
    }

    /// The id of the popup an open overlay is shown in, if it left the window.
    pub fn overlay_popup(&self, root: NodeId) -> Option<u64> {
        match &self.tree.nodes.get(root)?.kind {
            NodeKind::Overlay(state) if state.popup => Some(state.key),
            _ => None,
        }
    }

    /// Root nodes of currently open overlays (bottom first, excluding exiting or suppressed).
    pub fn open_overlay_roots(&self) -> Vec<NodeId> {
        self.tree
            .overlay_roots()
            .into_iter()
            .filter(|&r| {
                self.tree
                    .nodes
                    .get(r)
                    .is_some_and(|n| !n.exiting && !n.suppressed)
            })
            .collect()
    }
}
