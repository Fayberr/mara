use crate::storage::{Cache, area, bounds, intersect};
use mara_scene::{FillRule, Path, PathPaint, PathVerb};
use mara_types::{Affine, IntRect};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct PathKey {
    path: Arc<Path>,
    paint: PathPaint,
    linear: [u32; 4],
    translation: [u64; 2],
    size: (i32, i32),
}

impl PartialEq for PathKey {
    fn eq(&self, other: &Self) -> bool {
        self.linear == other.linear
            && self.translation == other.translation
            && self.size == other.size
            && (Arc::ptr_eq(&self.path, &other.path) || self.path == other.path)
            && match (&self.paint, &other.paint) {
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
}

impl Eq for PathKey {}

impl Hash for PathKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // A canvas builds its paths anew for every frame, so equal paths have
        // to be found by content. A few points tell most paths apart; the rest
        // is left to the comparison.
        let verbs = self.path.verbs();
        verbs.len().hash(state);
        for at in [0, 1, verbs.len() / 2, verbs.len().saturating_sub(2)] {
            let (a, b) = match verbs.get(at) {
                Some(PathVerb::MoveTo(p) | PathVerb::LineTo(p)) => (*p, *p),
                Some(PathVerb::QuadTo(a, p)) => (*a, *p),
                Some(PathVerb::CubicTo(a, _, p)) => (*a, *p),
                Some(PathVerb::Close) | None => continue,
            };
            // Zero is added so that both zeros, which are equal, hash the same.
            [a.x, a.y, b.x, b.y]
                .map(|v| (v + 0.0).to_bits())
                .hash(state);
        }
        self.linear.hash(state);
        self.translation.hash(state);
        self.size.hash(state);
        // Stroke options are compared in full on hits. A path usually uses
        // one paint, so hashing every dash would add work with no benefit.
        std::mem::discriminant(&self.paint).hash(state);
    }
}

/// Per-row coverage bounds relative to `AlphaMask::rect.x`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MaskRun {
    pub start: i32,
    pub end: i32,
    pub full_start: i32,
    pub full_end: i32,
}

/// The first place from `at` on where `row` holds something else than `value`.
fn skip(row: &[u8], at: usize, value: u8) -> usize {
    let (blocks, _) = row[at..].as_chunks::<16>();
    let same = blocks.iter().take_while(|b| **b == [value; 16]).count();
    let at = at + same * 16;
    let rest = row[at..].iter().take_while(|&&a| a == value).count();
    at + rest
}

pub(crate) type MaskIdentity = (IntRect, *const u8, usize);

#[derive(Debug)]
pub(crate) struct AlphaMask {
    pub rect: IntRect,
    pub alpha: Arc<Vec<u8>>,
    pub runs: Option<Arc<Vec<MaskRun>>>,
    pub has_rim: bool,
    /// Address of the path drawn, 0 for other masks.
    path: usize,
}

impl AlphaMask {
    pub fn build(rect: IntRect, alpha: Vec<u8>, path: usize) -> Self {
        let w = rect.width as usize;
        let h = rect.height as usize;
        let mut runs = Vec::with_capacity(h);
        let mut has_rim = false;
        for y in 0..h {
            let row = &alpha[y * w..(y + 1) * w];
            let start = skip(row, 0, 0);
            if start == w {
                runs.push(MaskRun {
                    start: 0,
                    end: 0,
                    full_start: 0,
                    full_end: 0,
                });
                continue;
            }
            let (head, blocks) = row.as_rchunks::<16>();
            let empty = blocks.iter().rev().take_while(|b| **b == [0; 16]).count();
            let mut end = head.len() + (blocks.len() - empty) * 16;
            while row[end - 1] == 0 {
                end -= 1;
            }
            // Longest contiguous run of 255 inside [start, end).
            let (mut best_s, mut best_e) = (0usize, 0usize);
            let mut cur = start;
            while cur < end {
                match row[cur] {
                    255 => {
                        let run_s = cur;
                        cur = skip(&row[..end], cur, 255);
                        if cur - run_s > best_e - best_s {
                            best_s = run_s;
                            best_e = cur;
                        }
                    }
                    0 => cur = skip(&row[..end], cur, 0),
                    _ => {
                        has_rim = true;
                        cur += 1;
                    }
                }
            }
            runs.push(MaskRun {
                start: start as i32,
                end: end as i32,
                full_start: best_s as i32,
                full_end: best_e as i32,
            });
        }
        Self {
            rect,
            alpha: Arc::new(alpha),
            runs: Some(Arc::new(runs)),
            has_rim,
            path,
        }
    }

    pub fn without_runs(rect: IntRect, alpha: Arc<Vec<u8>>) -> Self {
        Self {
            rect,
            alpha,
            runs: None,
            has_rim: true,
            path: 0,
        }
    }

    /// Equal for masks of one path in one place. Another path that happens to
    /// look the same shares the coverage, but is still a shape of its own.
    pub fn identity(&self) -> MaskIdentity {
        (self.rect, self.alpha.as_ptr(), self.path)
    }

    #[inline]
    pub fn row(&self, x: i32, y: i32, width: i32) -> &[u8] {
        let start =
            (y - self.rect.y) as usize * self.rect.width as usize + (x - self.rect.x) as usize;
        &self.alpha[start..start + width as usize]
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u8 {
        if (self.rect.x..self.rect.right()).contains(&x)
            && (self.rect.y..self.rect.bottom()).contains(&y)
        {
            self.alpha
                [(y - self.rect.y) as usize * self.rect.width as usize + (x - self.rect.x) as usize]
        } else {
            0
        }
    }

    #[inline]
    pub fn full_span(&self, y: i32) -> (i32, i32) {
        let Some(runs) = &self.runs else {
            return (0, 0);
        };
        let Some(ry) = y
            .checked_sub(self.rect.y)
            .filter(|&r| r >= 0 && r < self.rect.height)
        else {
            return (0, 0);
        };
        let r = runs[ry as usize];
        if r.full_start >= r.full_end {
            (0, 0)
        } else {
            (self.rect.x + r.full_start, self.rect.x + r.full_end)
        }
    }

    #[inline]
    pub fn active_span(&self, y: i32) -> (i32, i32) {
        let Some(runs) = &self.runs else {
            return (self.rect.x, self.rect.right());
        };
        let Some(ry) = y
            .checked_sub(self.rect.y)
            .filter(|&r| r >= 0 && r < self.rect.height)
        else {
            return (0, 0);
        };
        let r = runs[ry as usize];
        if r.start >= r.end {
            (0, 0)
        } else {
            (self.rect.x + r.start, self.rect.x + r.end)
        }
    }
}

#[derive(Debug)]
pub(crate) struct PathCache {
    masks: Cache<PathKey, Option<Arc<AlphaMask>>>,
    outlines: Cache<PathKey, Option<Arc<Path>>>,
}

impl PathCache {
    pub fn new(limit: usize) -> Self {
        let outlines = limit / 8;
        Self {
            masks: Cache::new(limit - outlines),
            outlines: Cache::new(outlines),
        }
    }

    pub fn bytes(&self) -> usize {
        self.masks.bytes() + self.outlines.bytes()
    }

    pub fn trim(&mut self) {
        self.masks.trim();
        self.outlines.trim();
    }

    fn outline(&mut self, key: &PathKey, transform: Affine) -> Option<Arc<Path>> {
        let PathPaint::Stroke(stroke) = &key.paint else {
            return None;
        };
        let mut key = key.clone();
        key.translation = [0; 2];
        key.size = (0, 0);
        if let Some(outline) = self.outlines.get(&key) {
            return outline.clone();
        }
        let outline = crate::stroke::outline(&key.path, stroke, transform).map(Arc::new);
        let bytes = size_of_val(key.path.verbs())
            + size_of_val(stroke.dashes.as_ref())
            + outline.as_ref().map_or(0, |p| size_of_val(p.verbs()));
        self.outlines.insert(key, outline.clone(), bytes);
        outline
    }
}

pub(crate) fn path_mask(
    cache: &mut PathCache,
    path: &Arc<Path>,
    paint: &PathPaint,
    transform: Affine,
    clip: IntRect,
) -> Option<Arc<AlphaMask>> {
    const TILE: i32 = 128;
    let local = path.bounds()?;
    let local = match paint {
        PathPaint::Fill(_) => local,
        PathPaint::Stroke(s) => local.outset(s.width.max(0.0) * s.miter_limit.max(1.5) * 0.5),
    };
    let path_bounds = bounds(transform.transform_rect(local));
    let visible = intersect(path_bounds, clip);
    if visible.is_empty() {
        return None;
    }
    let tiled = area(path_bounds) > (TILE * TILE * 4) as usize;
    let rect = if tiled {
        // Tiles are laid out from the path's own corner, so that a path keeps
        // its tiles when it is scrolled.
        let start = |x: i32, from: i32| from + (x - from).div_euclid(TILE) * TILE;
        let end = |x: i32, from: i32| start(x.saturating_add(TILE - 1), from);
        IntRect::from_ltrb(
            start(visible.x, path_bounds.x),
            start(visible.y, path_bounds.y),
            end(visible.right(), path_bounds.x),
            end(visible.bottom(), path_bounds.y),
        )
    } else {
        path_bounds
    };
    let [a, b, c, d, x, y] = transform.0;
    // The mask depends on coordinates relative to its pixel grid. Identical
    // geometry at a whole-pixel translation can share the A8 storage exactly.
    let key = PathKey {
        path: Arc::clone(path),
        paint: paint.clone(),
        linear: [a, b, c, d].map(f32::to_bits),
        translation: [
            f64::from(x) - f64::from(rect.x),
            f64::from(y) - f64::from(rect.y),
        ]
        .map(f64::to_bits),
        size: (rect.width, rect.height),
    };
    let address = Arc::as_ptr(path) as usize;
    if let Some(mask) = cache.masks.get(&key) {
        return mask.as_ref().map(|mask| {
            if mask.rect == rect && mask.path == address {
                Arc::clone(mask)
            } else {
                Arc::new(AlphaMask {
                    rect,
                    alpha: Arc::clone(&mask.alpha),
                    runs: mask.runs.clone(),
                    has_rim: mask.has_rim,
                    path: address,
                })
            }
        });
    }
    let mask = match paint {
        PathPaint::Fill(rule) => crate::coverage::rasterize(path, *rule, transform, rect),
        PathPaint::Stroke(_) => cache.outline(&key, transform).and_then(|outline| {
            crate::coverage::rasterize(&outline, FillRule::NonZero, transform, rect)
        }),
    }
    .map(|alpha| Arc::new(AlphaMask::build(rect, alpha, address)));
    let bytes = mask.as_ref().map_or(0, |mask| {
        mask.alpha.capacity()
            + mask
                .runs
                .as_ref()
                .map_or(0, |r| r.capacity() * size_of::<MaskRun>())
    }) + size_of_val(path.verbs())
        + match paint {
            PathPaint::Fill(_) => 0,
            PathPaint::Stroke(stroke) => size_of_val(stroke.dashes.as_ref()),
        };
    cache.masks.insert(key, mask.clone(), bytes);
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use mara_types::Point;

    #[test]
    fn integer_translations_share_coverage_on_the_same_subpixel_grid() {
        let path = Arc::new(Path::circle(Point::new(0.0, 0.0), 5.3));
        let paint = PathPaint::Fill(FillRule::EvenOdd);
        let mut cache = PathCache::new(64 * 1024);
        let viewport = IntRect::new(0, 0, 64, 64);
        let first = path_mask(
            &mut cache,
            &path,
            &paint,
            Affine::translate(12.25, 16.5),
            viewport,
        )
        .expect("visible path");
        let second = path_mask(
            &mut cache,
            &path,
            &paint,
            Affine::translate(37.25, 21.5),
            viewport,
        )
        .expect("visible translation");
        assert_eq!(second.rect.x - first.rect.x, 25);
        assert_eq!(second.rect.y - first.rect.y, 5);
        assert!(Arc::ptr_eq(&first.alpha, &second.alpha));

        let fractional = path_mask(
            &mut cache,
            &path,
            &paint,
            Affine::translate(37.5, 21.5),
            viewport,
        )
        .expect("visible fractional translation");
        assert_ne!(second.alpha, fractional.alpha);
    }

    #[test]
    fn a_path_built_anew_or_scrolled_keeps_its_coverage() {
        let build = || {
            let mut path = Path::new();
            path.move_to(Point::new(3.0, 5.0))
                .line_to(Point::new(400.5, 20.0))
                .line_to(Point::new(180.0, 330.25))
                .close();
            Arc::new(path)
        };
        let paint = PathPaint::Fill(FillRule::NonZero);
        let mut cache = PathCache::new(1024 * 1024);
        let viewport = IntRect::new(0, 0, 900, 900);
        let mut mask = |path: &Arc<Path>, y: f32| {
            path_mask(
                &mut cache,
                path,
                &paint,
                Affine::translate(10.0, y),
                viewport,
            )
            .expect("visible path")
        };
        let (path, again) = (build(), build());
        let first = mask(&path, 20.0);
        let anew = mask(&again, 20.0);
        assert!(Arc::ptr_eq(&first.alpha, &anew.alpha));
        // They are still two shapes: one drawn inside the other as a clip is
        // cut by it, instead of counting as the clip itself.
        assert_ne!(first.identity(), anew.identity());
        assert_eq!(first.identity(), mask(&path, 20.0).identity());
        let scrolled = mask(&path, 74.0);
        assert!(Arc::ptr_eq(&first.alpha, &scrolled.alpha));
        assert_eq!(scrolled.rect.y - first.rect.y, 54);
    }
}
