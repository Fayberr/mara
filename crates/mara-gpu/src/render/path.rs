//! Coverage masks rasterized on the CPU by mara-cpu, so that both tiers draw
//! the same edges, and cached in the mask atlas.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use mara_cpu::coverage::{rasterize_border_pattern, rasterize_paint};
use mara_scene::{BorderStyle, Path, PathPaint, Shape};
use mara_types::{Affine, Insets, IntRect};

use super::geom::{EMPTY, area, bounds, intersect};

const TILE: i32 = 128;
/// Border patterns larger than this are rasterized in tiles, as mara-cpu.
const PATTERN_WHOLE: u64 = 128 * 1024;

#[derive(Clone, Debug)]
enum Source {
    Path(Arc<Path>, PathPaint),
    Pattern(Shape, Insets, BorderStyle),
}

/// Identifies one rasterized mask. Holding the path keeps its address unique.
#[derive(Clone, Debug)]
pub(crate) struct MaskKey {
    source: Source,
    transform: [u32; 6],
    pub(crate) rect: IntRect,
}

/// The floats of a pattern, by their bits.
fn pattern_bits(shape: &Shape, widths: &Insets, style: BorderStyle) -> [u32; 14] {
    let r = shape.rect;
    let c = shape.radii;
    [
        r.x,
        r.y,
        r.width,
        r.height,
        c.top_left,
        c.top_right,
        c.bottom_right,
        c.bottom_left,
        shape.smoothing,
        widths.top,
        widths.right,
        widths.bottom,
        widths.left,
        f32::from_bits(style as u32),
    ]
    .map(f32::to_bits)
}

impl PartialEq for MaskKey {
    fn eq(&self, other: &Self) -> bool {
        self.transform == other.transform
            && self.rect == other.rect
            && match (&self.source, &other.source) {
                (Source::Path(a, p), Source::Path(b, q)) => Arc::ptr_eq(a, b) && same_paint(p, q),
                (Source::Pattern(a, w, s), Source::Pattern(b, x, t)) => {
                    pattern_bits(a, w, *s) == pattern_bits(b, x, *t)
                }
                _ => false,
            }
    }
}

fn same_paint(a: &PathPaint, b: &PathPaint) -> bool {
    match (a, b) {
        (PathPaint::Fill(a), PathPaint::Fill(b)) => a == b,
        (PathPaint::Stroke(a), PathPaint::Stroke(b)) => {
            a.width.to_bits() == b.width.to_bits()
                && a.miter_limit.to_bits() == b.miter_limit.to_bits()
                && a.dash_offset.to_bits() == b.dash_offset.to_bits()
                && a.cap == b.cap
                && a.join == b.join
                && a.dashes.len() == b.dashes.len()
                && a.dashes
                    .iter()
                    .zip(b.dashes.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
        }
        _ => false,
    }
}

impl Eq for MaskKey {}

impl Hash for MaskKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.transform.hash(state);
        (self.rect.x, self.rect.y, self.rect.width, self.rect.height).hash(state);
        match &self.source {
            Source::Path(path, paint) => {
                Arc::as_ptr(path).hash(state);
                std::mem::discriminant(paint).hash(state);
            }
            Source::Pattern(shape, widths, style) => {
                pattern_bits(shape, widths, *style).hash(state);
            }
        }
    }
}

/// The tiles around `visible`, on a grid fixed to the device.
fn tiles(visible: IntRect) -> IntRect {
    let start = |x: i32| x.div_euclid(TILE) * TILE;
    let end = |x: i32| start(x.saturating_add(TILE - 1));
    IntRect::from_ltrb(
        start(visible.x),
        start(visible.y),
        end(visible.right()),
        end(visible.bottom()),
    )
}

/// The key of a path's coverage, over its whole bounds or, when large, the
/// tiles that `clip` shows. Its rect is empty when nothing can be visible.
pub(crate) fn path_key(
    path: &Arc<Path>,
    paint: &PathPaint,
    transform: Affine,
    clip: IntRect,
) -> MaskKey {
    let rect = path.bounds().map_or(EMPTY, |local| {
        let local = match paint {
            PathPaint::Fill(_) => local,
            PathPaint::Stroke(s) => local.outset(s.width.max(0.0) * s.miter_limit.max(1.5) * 0.5),
        };
        let path_bounds = bounds(transform.transform_rect(local));
        let visible = intersect(path_bounds, clip);
        if visible.is_empty() {
            EMPTY
        } else if area(path_bounds) <= (TILE * TILE * 4) as u64 {
            path_bounds
        } else {
            tiles(visible)
        }
    });
    MaskKey {
        source: Source::Path(Arc::clone(path), paint.clone()),
        transform: transform.0.map(f32::to_bits),
        rect,
    }
}

/// The key of a dashed or dotted border's coverage. `outer` are the shape's
/// device bounds, `visible` the part of them that is drawn.
pub(crate) fn pattern_key(
    shape: Shape,
    widths: Insets,
    style: BorderStyle,
    transform: Affine,
    outer: IntRect,
    visible: IntRect,
) -> MaskKey {
    let rect = if area(outer) <= PATTERN_WHOLE {
        outer
    } else {
        intersect(outer, tiles(visible))
    };
    MaskKey {
        source: Source::Pattern(shape, widths, style),
        transform: transform.0.map(f32::to_bits),
        rect,
    }
}

/// Coverage bytes of `key`, row major over `key.rect`.
pub(crate) fn rasterize(key: &MaskKey) -> Option<Vec<u8>> {
    let transform = Affine(key.transform.map(f32::from_bits));
    match &key.source {
        Source::Path(path, paint) => rasterize_paint(path, paint, transform, key.rect),
        Source::Pattern(shape, widths, style) => {
            rasterize_border_pattern(*shape, *widths, *style, transform, key.rect)
        }
    }
}
