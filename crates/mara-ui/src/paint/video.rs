//! A video's picture inside its box, and telling its source who is watching.

use super::Walker;
use super::fragment::{Geometry, inner_radii};
use super::geom::snap_rect;
use crate::layout::fit_image;
use crate::style::PaintStyle;
use crate::tree::{NodeId, NodeKind, VideoNode};
use mara_scene::{Clip, Layer, Op, Shape, VideoOp};
use mara_types::{Corners, Insets, Rect, Size};
use std::sync::Arc;

/// A placeholder is painted as children and needs their own corner clip.
pub(super) fn clips_placeholder(kind: &NodeKind, style: &PaintStyle) -> bool {
    let rounded = style.radius != Corners::ZERO || style.oval().is_some();
    matches!(kind, NodeKind::Video(_)) && rounded
}

/// Marks a video as watched, so that a picture pushed from now on wakes, and
/// says whether its source has moved on from what was painted.
pub(super) fn watch(kind: &NodeKind, occluded: bool) -> bool {
    let NodeKind::Video(video) = kind else {
        return false;
    };
    if !occluded {
        video.watch.set_visible(true);
    }
    video.source.revision() != video.painted
}

impl Walker<'_> {
    /// Notes a video that is on screen and hides its placeholder once it has
    /// a picture.
    pub(super) fn track_video(&mut self, id: NodeId) {
        let Some(node) = self.tree.nodes.get(id) else {
            return;
        };
        let NodeKind::Video(video) = &node.kind else {
            return;
        };
        self.videos.push(id);
        let covered = video.source.latest().is_some();
        for child in node.layout_children.clone() {
            if let Some(child) = self.tree.nodes.get_mut(child) {
                child.suppressed = covered;
            }
        }
    }

    /// Stops wake-ups from every video this paint did not show.
    pub(super) fn hide_unseen_videos(&mut self) {
        if self.tree.videos.is_empty() {
            return;
        }
        let shown: rustc_hash::FxHashSet<NodeId> = self.videos.iter().copied().collect();
        let occluded = self.tree.leaf.window_occluded;
        for &id in &self.tree.videos {
            if (occluded || !shown.contains(&id))
                && let Some(node) = self.tree.nodes.get_mut(id)
                && let NodeKind::Video(video) = &node.kind
            {
                video.watch.set_visible(false);
                // Its ops hold a frame, and a decoder may want that buffer back.
                node.fragment = None;
            }
        }
    }
}

/// The box the picture is fitted into, and its corners. Without padding that
/// is the whole border box, so a border lies over the edge of the picture and
/// showing or hiding it moves nothing.
fn picture_area(geometry: Geometry, radii: Corners) -> (Rect, Corners) {
    let inner = geometry.rect.inset(geometry.border);
    let content = snap_rect(geometry.content, geometry.scale);
    let padded = [
        content.x - inner.x,
        content.y - inner.y,
        inner.right() - content.right(),
        inner.bottom() - content.bottom(),
    ]
    .iter()
    .any(|&gap| gap >= 0.5);
    if !padded {
        return (geometry.rect, radii);
    }
    let inset = Insets::new(
        content.y - geometry.rect.y,
        geometry.rect.right() - content.right(),
        geometry.rect.bottom() - content.bottom(),
        content.x - geometry.rect.x,
    );
    (content, inner_radii(radii, inset))
}

/// Adds the newest picture to a fragment. `radii` are the outer corners in
/// physical pixels; `rimmed` says an opaque border will cover the edges.
pub(super) fn build(
    video: &mut VideoNode,
    geometry: Geometry,
    radii: Corners,
    smoothing: f32,
    rimmed: bool,
    ops: &mut Vec<Op>,
) {
    // Read before the picture, so a push in between is painted next time.
    video.painted = video.source.revision();
    let (area, corners) = picture_area(geometry, radii);
    if area.is_empty() {
        return;
    }
    let Some((revision, frame)) = video.source.show_latest() else {
        return;
    };
    video.painted = revision;
    let (width, height) = frame.display_size();
    let natural = Size::new(width as f32, height as f32);
    let (src, dest) = fit_image(video.fit, natural, area.size());
    let mut src = src.unwrap_or(Rect::new(0.0, 0.0, natural.width, natural.height));
    let mut dest = dest.translate(area.origin());
    // Like the background, the picture ends at the middle of an opaque border,
    // or its color would show through the border's antialiased outer edge.
    // What is shown of the picture is cut down, its scale stays.
    let (mut limit, mut rounded) = (area, corners);
    if rimmed && area == geometry.rect {
        let b = geometry.border;
        let half = Insets::new(b.top * 0.5, b.right * 0.5, b.bottom * 0.5, b.left * 0.5);
        limit = area.inset(half);
        rounded = inner_radii(corners, half);
        let Some(cut) = dest.intersect(limit) else {
            return;
        };
        let (kx, ky) = (src.width / dest.width, src.height / dest.height);
        src = Rect::new(
            src.x + (cut.x - dest.x) * kx,
            src.y + (cut.y - dest.y) * ky,
            cut.width * kx,
            cut.height * ky,
        );
        dest = cut;
    }
    // Bars beside a contained picture keep it away from the corners, unless
    // they are thinner than the radius.
    let (gap_x, gap_y) = (dest.x - limit.x, dest.y - limit.y);
    let largest = rounded
        .top_left
        .max(rounded.top_right)
        .max(rounded.bottom_right)
        .max(rounded.bottom_left);
    let inside = gap_x > 0.0 || gap_y > 0.0;
    let clip = inside && gap_x < largest && gap_y < largest;
    let shape = if inside {
        Shape::rect(dest)
    } else {
        Shape::new(dest, rounded, smoothing)
    };
    let mut op = VideoOp::new(video.source.id(), revision, Arc::clone(&frame), shape);
    op.src = Some(src);
    op.mirror = video.mirror;
    if clip {
        let mut layer = Layer::new(limit);
        layer.clip = Some(Clip::Shape(Shape::new(limit, rounded, smoothing)));
        ops.push(Op::PushLayer(layer));
        ops.push(Op::Video(op));
        ops.push(Op::PopLayer);
    } else {
        ops.push(Op::Video(op));
    }
}
