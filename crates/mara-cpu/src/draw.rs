use crate::brush::{ImageSampler, Paint, Rows, full_image};
use crate::path::path_mask;
use crate::pixel::{Pixel, byte, over, paint, scale};
use crate::round_cache::Edges;
use crate::shape::Geometry;
use crate::storage::{Surface, intersect, point};
use crate::{ClipContext, CpuRenderer};
use mara_scene::{CpuShaderInput, ImageOp, PathOp, RectOp, ShaderOp};
use mara_types::{Affine, IntRect, Point};

impl CpuRenderer {
    pub(crate) fn rect(&mut self, op: &RectOp, dst: &mut Surface<'_>, clip: ClipContext<'_>) {
        // Device-aligned translations retain analytic span filling.
        let (shape, affine) = match op.transform.0 {
            [1.0, 0.0, 0.0, 1.0, x, y] => {
                let mut shape = op.shape;
                shape.rect = shape.rect.translate(Point::new(x, y));
                (shape, Affine::IDENTITY)
            }
            _ => (op.shape, op.transform),
        };
        let Some(geom) = Geometry::new(shape, affine) else {
            return;
        };
        let rect = intersect(geom.bounds, clip.rect);
        if rect.is_empty() {
            return;
        }
        let Some(inverse) = op.transform.inverse() else {
            return;
        };
        let brush = Paint::new(&op.brush, inverse, &mut self.images);
        if let Some(color) = brush.solid() {
            if let Some(edges) = geom
                .device_round()
                .and_then(|shape| clip.contained_edges(shape))
            {
                solid_edges(dst, intersect(rect, edges.bounds()), edges, color);
                return;
            }
            if geom.round.is_rect()
                && geom.inverse == Affine::IDENTITY
                && mara_types::Rect::from(geom.bounds) == geom.round.rect
                && let Some(mask) = clip.single_path_mask()
            {
                let rect = intersect(rect, mask.rect);
                for y in rect.y..rect.bottom() {
                    let (al, ar) = mask.active_span(y);
                    let al = al.max(rect.x);
                    let ar = ar.min(rect.right());
                    if al >= ar {
                        continue;
                    }
                    let row = dst.row_mut(al, y, ar - al);
                    let alpha = mask.row(al, y, ar - al);
                    if color >> 24 == 255 {
                        for (dst, &a) in row.iter_mut().zip(alpha) {
                            if a == 255 {
                                *dst = color;
                            } else if a != 0 {
                                *dst = over(scale(color, a), *dst);
                            }
                        }
                    } else {
                        for (dst, &a) in row.iter_mut().zip(alpha) {
                            if a != 0 {
                                *dst = over(scale(color, a), *dst);
                            }
                        }
                    }
                }
                return;
            }
            if clip.node.is_none() && geom.round.is_rect() && geom.inverse == Affine::IDENTITY {
                solid_spans(dst, rect, geom, color);
                return;
            }
        }
        let edges = Edges::new(&mut self.rounds, geom);
        if clip.node.is_none()
            && let Some(color) = brush.solid()
        {
            if let Some(edges) = &edges {
                solid_edges(dst, rect, edges, color);
                return;
            }
            if geom.inverse == Affine::IDENTITY {
                solid_spans(dst, rect, geom, color);
                return;
            }
        }
        if clip.node.is_none() && geom.inverse == Affine::IDENTITY {
            if let Some(vp) = brush.vertical_pad_span(rect) {
                for y in rect.y..rect.bottom() {
                    let edge = edges.as_ref().and_then(|edges| edges.row(y));
                    let (l, r) = geom.round.solid_span(y);
                    let row = dst.row_mut(rect.x, y, rect.width);
                    let left = l.saturating_sub(rect.x).clamp(0, rect.width) as usize;
                    let right = r.saturating_sub(rect.x).clamp(left as i32, rect.width) as usize;
                    let (start, tail) = row.split_at_mut(left);
                    let (middle, end) = tail.split_at_mut(right - left);
                    let colors = vp.row(rect.x, y);
                    let middle_colors = std::array::from_fn::<_, 8, _>(|i| colors[(left + i) & 7]);
                    if middle_colors[0] >> 24 == 255 {
                        let (chunks, tail) = middle.as_chunks_mut::<8>();
                        chunks.fill(middle_colors);
                        tail.copy_from_slice(&middle_colors[..tail.len()]);
                    } else {
                        for (i, dst) in middle.iter_mut().enumerate() {
                            *dst = over(middle_colors[i & 7], *dst);
                        }
                    }
                    for (offset, span) in [(0, start), (right, end)] {
                        for (i, dst) in span.iter_mut().enumerate() {
                            let col = offset + i;
                            let p = point(rect.x + col as i32, y);
                            let area = edge
                                .as_ref()
                                .map_or_else(|| geom.cover(p), |row| row.at(rect.x + col as i32));
                            *dst = over(scale(colors[col & 7], byte(area)), *dst);
                        }
                    }
                }
                return;
            }
            let vertical = brush.is_vertical_gradient();
            for y in rect.y..rect.bottom() {
                let edge = edges.as_ref().and_then(|edges| edges.row(y));
                let (l, r) = geom.round.solid_span(y);
                if vertical {
                    let row = dst.row_mut(rect.x, y, rect.width);
                    let left = l.saturating_sub(rect.x).clamp(0, rect.width) as usize;
                    let right = r.saturating_sub(rect.x).clamp(left as i32, rect.width) as usize;
                    let (start, tail) = row.split_at_mut(left);
                    let (middle, end) = tail.split_at_mut(right - left);
                    let colors = brush.vertical_row(point(rect.x, y), rect.x, y);
                    let middle_colors = std::array::from_fn::<_, 8, _>(|i| colors[(left + i) & 7]);
                    if middle_colors[0] >> 24 == 255 {
                        let (chunks, tail) = middle.as_chunks_mut::<8>();
                        chunks.fill(middle_colors);
                        tail.copy_from_slice(&middle_colors[..tail.len()]);
                    } else {
                        for (i, dst) in middle.iter_mut().enumerate() {
                            *dst = over(middle_colors[i & 7], *dst);
                        }
                    }
                    for (offset, span) in [(0, start), (right, end)] {
                        for (i, dst) in span.iter_mut().enumerate() {
                            let col = offset + i;
                            let p = point(rect.x + col as i32, y);
                            let area = edge
                                .as_ref()
                                .map_or_else(|| geom.cover(p), |row| row.at(rect.x + col as i32));
                            *dst = over(scale(colors[col & 7], byte(area)), *dst);
                        }
                    }
                    continue;
                }
                for (i, dst) in dst.row_mut(rect.x, y, rect.width).iter_mut().enumerate() {
                    let x = rect.x + i as i32;
                    let p = point(x, y);
                    let cov = if x >= l && x < r {
                        255
                    } else {
                        byte(edge.as_ref().map_or_else(|| geom.cover(p), |row| row.at(x)))
                    };
                    *dst = over(scale(brush.sample(p, x, y), cov), *dst);
                }
            }
            return;
        }
        shade(dst, rect, clip, geom, edges.as_ref(), |p, x, y| {
            brush.sample(p, x, y)
        });
    }

    pub(crate) fn path(&mut self, op: &PathOp, dst: &mut Surface<'_>, clip: ClipContext<'_>) {
        let Some(inverse) = op.transform.inverse() else {
            return;
        };
        let Some(mask) = path_mask(
            &mut self.paths,
            &op.path,
            &op.paint,
            op.transform,
            clip.rect,
        ) else {
            return;
        };
        let brush = Paint::new(&op.brush, inverse, &mut self.images);
        let rect = intersect(clip.rect, mask.rect);
        let solid = brush.solid();
        let vertical = brush.is_vertical_gradient();
        for y in rect.y..rect.bottom() {
            let alpha = mask.row(rect.x, y, rect.width);
            let row = dst.row_mut(rect.x, y, rect.width);
            if vertical && clip.node.is_none() {
                let p = point(rect.x, y);
                let colors = brush.vertical_row(p, rect.x, y);
                for (i, (dst, &a)) in row.iter_mut().zip(alpha).enumerate() {
                    *dst = over(scale(colors[i & 7], a), *dst);
                }
                continue;
            }
            if let Some(color) = solid.filter(|_| clip.node.is_none()) {
                for (dst, &a) in row.iter_mut().zip(alpha) {
                    *dst = over(scale(color, a), *dst);
                }
                continue;
            }
            for (i, (dst, &coverage)) in row.iter_mut().zip(alpha).enumerate() {
                if coverage != 0 {
                    let x = rect.x + i as i32;
                    let p = point(x, y);
                    let coverage =
                        byte(f32::from(coverage) * (1.0 / 255.0) * clip.path_cover(x, y, &mask));
                    *dst = over(scale(brush.sample(p, x, y), coverage), *dst);
                }
            }
        }
    }

    pub(crate) fn shader(op: &ShaderOp, dst: &mut Surface<'_>, clip: ClipContext<'_>) {
        let Some(cpu) = op.effect.cpu else {
            if !op.effect.wgsl.is_empty() {
                crate::warn_skipped_shader();
            }
            return;
        };
        let Some(geom) = Geometry::new(op.shape, op.transform) else {
            return;
        };
        shade(
            dst,
            intersect(geom.bounds, clip.rect),
            clip,
            geom,
            None,
            |p, _, _| {
                cpu(&CpuShaderInput {
                    position: p,
                    bounds: op.transform.transform_rect(op.shape.rect),
                    uniforms: &op.effect.uniforms,
                    backdrop: None,
                })
                .to_premul_bgra8()
            },
        );
    }

    pub(crate) fn image(&mut self, op: &ImageOp, dst: &mut Surface<'_>, clip: ClipContext<'_>) {
        let Some(geom) = Geometry::new(op.dest, op.transform) else {
            return;
        };
        let visible = intersect(clip.rect, geom.bounds);
        let opacity = byte(op.opacity);
        if visible.is_empty() || opacity == 0 {
            return;
        }
        let r = op.dest.rect;
        let Some(sampler) = ImageSampler::placed(op, geom.inverse, &mut self.images) else {
            return;
        };
        let mapped = op.transform.transform_rect(r);
        if let Some((dx, dy)) = sampler.direct_offset().filter(|&(dx, dy)| {
            clip.node.is_none()
                && geom.round.is_rect()
                && visible.x as f32 >= mapped.x
                && visible.right() as f32 <= mapped.right()
                && visible.y as f32 >= mapped.y
                && visible.bottom() as f32 <= mapped.bottom()
                && visible.x.saturating_add(dx) >= 0
                && visible.y.saturating_add(dy) >= 0
                && visible.right().saturating_add(dx) <= op.image.size.0 as i32
                && visible.bottom().saturating_add(dy) <= op.image.size.1 as i32
        }) {
            for y in visible.y..visible.bottom() {
                let i = (y + dy) as usize * op.image.size.0 as usize + (visible.x + dx) as usize;
                let src = &op.image.pixels[i..i + visible.width as usize];
                let dst = dst.row_mut(visible.x, y, visible.width);
                if opacity == 255 && op.image.opaque {
                    dst.copy_from_slice(src);
                } else if opacity == 255 {
                    crate::simd::over_span(dst, src);
                } else {
                    for (dst, src) in dst.iter_mut().zip(src) {
                        *dst = over(scale(*src, opacity), *dst);
                    }
                }
            }
            return;
        }
        let edges = Edges::new(&mut self.rounds, geom);
        let mut rows = Rows::new(&sampler, visible, &mut self.rows);
        let mut sample = |p: Point, x: i32, y: i32| match &mut rows {
            Some(rows) => rows.row(y)[(x - visible.x) as usize],
            None => sampler.sample(p),
        };
        if opacity == 255 && op.image.opaque && clip.node.is_none() {
            let covered = intersect(visible, image_opaque_rect(op));
            for y in visible.y..visible.bottom() {
                let edge = edges.as_ref().and_then(|edges| edges.row(y));
                let row = dst.row_mut(visible.x, y, visible.width);
                for (i, dst) in row.iter_mut().enumerate() {
                    let x = visible.x + i as i32;
                    let p = point(x, y);
                    if (covered.y..covered.bottom()).contains(&y)
                        && (covered.x..covered.right()).contains(&x)
                    {
                        *dst = sample(p, x, y);
                    } else {
                        let coverage =
                            byte(edge.as_ref().map_or_else(|| geom.cover(p), |row| row.at(x)));
                        *dst = over(scale(sample(p, x, y), coverage), *dst);
                    }
                }
            }
        } else {
            shade(dst, visible, clip, geom, edges.as_ref(), |p, x, y| {
                scale(sample(p, x, y), opacity)
            });
        }
    }
}

/// A conservative solid rectangle in the image. Keep the proof in device
/// coordinates, independent of the current damage or worker band.
pub(crate) fn image_opaque_rect(op: &ImageOp) -> IntRect {
    let [a, b, c, d, _, _] = op.transform.0;
    if !op.image.opaque
        || byte(op.opacity) != 255
        || op.image.size.0 == 0
        || op.image.size.1 == 0
        || !op.image.has_valid_pixel_count()
        || b != 0.0
        || c != 0.0
        || a == 0.0
        || d == 0.0
        || op
            .src
            .is_some_and(|src| src.intersect(full_image(&op.image)).is_none())
    {
        return crate::storage::EMPTY;
    }
    let radii = op.dest.normalized_radii();
    // Insetting both axes by 1 - sqrt(1/2) is inside even a circular corner.
    let radius = radii
        .top_left
        .max(radii.top_right)
        .max(radii.bottom_left)
        .max(radii.bottom_right);
    let r = op
        .transform
        .transform_rect(op.dest.rect.inset(mara_types::Insets::from(radius * 0.293)));
    if r.is_empty()
        || ![r.x, r.y, r.right(), r.bottom()]
            .into_iter()
            .all(f32::is_finite)
    {
        return crate::storage::EMPTY;
    }
    IntRect::from_ltrb(
        r.x.ceil() as i32,
        r.y.ceil() as i32,
        r.right().floor() as i32,
        r.bottom().floor() as i32,
    )
}

/// Group consecutive, solid device-aligned fills into narrow bands so tall
/// neighboring spans do not sweep the window buffer from cold cache each time.
pub(crate) fn rect_batch(
    ops: &[mara_scene::Op],
    dst: &mut Surface<'_>,
    clip: ClipContext<'_>,
) -> usize {
    if clip.node.is_some() || !matches!(ops.get(3), Some(mara_scene::Op::Rect(_))) {
        return 0;
    }
    let mut batch = [(crate::storage::EMPTY, 0); 64];
    let mut extent = crate::storage::EMPTY;
    let mut count = 0;
    for (i, (out, op)) in batch.iter_mut().zip(ops).enumerate() {
        let mara_scene::Op::Rect(op) = op else { break };
        if let Some(mara_scene::Op::Border(border)) = ops.get(i + 1)
            && crate::border::shares_box(op, border)
        {
            break;
        }
        let mara_scene::Brush::Solid(color) = op.brush else {
            break;
        };
        if op.shape.radii != mara_types::Corners::ZERO || op.transform != Affine::IDENTITY {
            break;
        }
        let rect = crate::storage::bounds(op.shape.rect);
        if mara_types::Rect::from(rect) != op.shape.rect {
            break;
        }
        let visible = intersect(rect, clip.rect);
        *out = (visible, color.to_premul_bgra8());
        extent = crate::storage::union(extent, visible);
        count += 1;
    }
    if count < 4 {
        return 0;
    }
    for y in (extent.y..extent.bottom()).step_by(32) {
        let bottom = y.saturating_add(32);
        for &(rect, color) in &batch[..count] {
            let top = y.max(rect.y);
            let bottom = bottom.min(rect.bottom());
            if rect.is_empty() || top >= bottom {
                continue;
            }
            if color >> 24 == 255 {
                dst.clear(IntRect::new(rect.x, top, rect.width, bottom - top), color);
            } else {
                for yy in top..bottom {
                    paint(dst.row_mut(rect.x, yy, rect.width), color);
                }
            }
        }
    }
    count
}

fn solid_edges(dst: &mut Surface<'_>, rect: IntRect, edges: &Edges, color: Pixel) {
    for y in rect.y..rect.bottom() {
        let Some(edge) = edges.row(y) else { continue };
        let (act_l, act_r) = edge.active_span();
        if act_l >= act_r || act_r <= rect.x || act_l >= rect.right() {
            continue;
        }
        let (left, right, area) = edge.center();
        let left = left.saturating_sub(rect.x).clamp(0, rect.width) as usize;
        let right = right.saturating_sub(rect.x).clamp(left as i32, rect.width) as usize;
        let row = dst.row_mut(rect.x, y, rect.width);
        let (start, tail) = row.split_at_mut(left);
        let (middle, end) = tail.split_at_mut(right - left);
        let center = scale(color, byte(area));
        if center != 0 {
            paint(middle, center);
        }
        for (start_x, span) in [(rect.x, start), (rect.x + right as i32, end)] {
            let end_x = start_x + span.len() as i32;
            let al = act_l.max(start_x);
            let ar = act_r.min(end_x);
            if al >= ar {
                continue;
            }
            let slice = &mut span[(al - start_x) as usize..(ar - start_x) as usize];
            for (i, dst) in slice.iter_mut().enumerate() {
                let cov = byte(edge.at(al + i as i32));
                if cov != 0 {
                    *dst = over(scale(color, cov), *dst);
                }
            }
        }
    }
}

fn solid_spans(dst: &mut Surface<'_>, rect: IntRect, geom: Geometry, color: Pixel) {
    if geom.round.is_rect() && mara_types::Rect::from(geom.bounds) == geom.round.rect {
        if color >> 24 == 255 {
            dst.clear(rect, color);
        } else {
            for y in rect.y..rect.bottom() {
                paint(dst.row_mut(rect.x, y, rect.width), color);
            }
        }
        return;
    }
    for y in rect.y..rect.bottom() {
        let (l, r) = geom.round.solid_span(y);
        let left = l.saturating_sub(rect.x).clamp(0, rect.width) as usize;
        let right = r.saturating_sub(rect.x).clamp(left as i32, rect.width) as usize;
        let row = dst.row_mut(rect.x, y, rect.width);
        let (start, tail) = row.split_at_mut(left);
        let (middle, end) = tail.split_at_mut(right - left);
        paint(middle, color);
        for (start_x, span) in [(rect.x, start), (rect.x + right as i32, end)] {
            for (i, dst) in span.iter_mut().enumerate() {
                let cov = byte(geom.cover(point(start_x + i as i32, y)));
                *dst = over(scale(color, cov), *dst);
            }
        }
    }
}

fn shade(
    dst: &mut Surface<'_>,
    rect: IntRect,
    clip: ClipContext<'_>,
    geom: Geometry,
    edges: Option<&Edges>,
    mut color: impl FnMut(Point, i32, i32) -> Pixel,
) {
    let round = geom.device_round();
    for y in rect.y..rect.bottom() {
        let (act_l, act_r) = clip.active_span(y);
        let al = act_l.max(rect.x);
        let ar = act_r.min(rect.right());
        if al >= ar {
            continue;
        }
        let edge = edges.and_then(|edges| edges.row(y));
        // Inside both the shape and the clips nothing needs a coverage test.
        let (start, end) = round.map_or((0, 0), |round| {
            let (a, b) = edge
                .as_ref()
                .map_or_else(|| round.solid_span(y), |row| row.solid_span());
            let (c, d) = clip.full_span(y);
            (a.max(c), b.min(d))
        });
        let row = dst.row_mut(al, y, ar - al);
        for (i, dst) in row.iter_mut().enumerate() {
            let x = al + i as i32;
            let p = point(x, y);
            if x >= start && x < end {
                *dst = over(color(p, x, y), *dst);
                continue;
            }
            let area = edge.as_ref().map_or_else(|| geom.cover(p), |row| row.at(x));
            let cover = byte(clip.intersect_cover(x, y, area, round));
            if cover != 0 {
                *dst = over(scale(color(p, x, y), cover), *dst);
            }
        }
    }
}
