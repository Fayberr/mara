use crate::brush::{ImageSampler, Paint};
use crate::draw::RUN;
use crate::pixel::{Pixel, byte, channels, lerp, over, pack, paint, scale};
use crate::round_cache::Edges;
use crate::shape::{Geometry, placed};
use crate::shape_coverage::border_sectors;
use crate::storage::{Surface, intersect, point};
use crate::{ClipContext, CpuRenderer};
use mara_scene::{BorderOp, BorderStyle, Brush, ImageOp, RectOp, Shape};
use mara_types::{Affine, Corners, Insets};

/// Adjacent paint for a box can share the outer coverage. The fill may be
/// emitted halfway under an opaque rim for backends that draw separate ops.
pub(crate) fn shares_box(fill: &RectOp, border: &BorderOp) -> bool {
    shares_shape(fill.shape, fill.transform, border)
}

pub(crate) fn shares_shape(fill: Shape, transform: Affine, border: &BorderOp) -> bool {
    if transform != border.transform || border.widths == Insets::ZERO {
        return false;
    }
    if fill == border.shape {
        return true;
    }
    let b = border.widths;
    if border.style != BorderStyle::Solid
        || [b.top, b.right, b.bottom, b.left]
            .into_iter()
            .any(|w| w < 1.0)
        || !border
            .brushes
            .iter()
            .all(|brush| matches!(brush, Brush::Solid(c) if c.a >= 1.0))
    {
        return false;
    }
    let half = Insets::new(b.top * 0.5, b.right * 0.5, b.bottom * 0.5, b.left * 0.5);
    let r = border.shape.normalized_radii();
    let radius = |value: f32, x: f32, y: f32| (value - x.max(y)).max(0.0);
    let middle = Shape::new(
        border.shape.rect.inset(half),
        Corners::new(
            radius(r.top_left, half.left, half.top),
            radius(r.top_right, half.right, half.top),
            radius(r.bottom_right, half.right, half.bottom),
            radius(r.bottom_left, half.left, half.bottom),
        ),
        border.shape.smoothing,
    );
    fill == middle
}

pub(crate) enum BoxFill<'a> {
    Brush(&'a Brush),
    Image(&'a ImageOp),
}

enum BoxPaint<'a> {
    Brush(Paint<'a>),
    Image(ImageSampler<'a>, u8),
}

impl BoxPaint<'_> {
    fn solid(&self) -> Option<Pixel> {
        match self {
            Self::Brush(brush) => brush.solid(),
            Self::Image(..) => None,
        }
    }

    fn sample(&self, p: mara_types::Point, x: i32, y: i32) -> Pixel {
        match self {
            Self::Brush(brush) => brush.sample(p, x, y),
            Self::Image(image, opacity) => scale(image.sample(p), *opacity),
        }
    }

    /// Fills `out` with the samples from `x` on row `y`.
    fn fill_row(&self, x: i32, y: i32, out: &mut [Pixel]) {
        match self {
            Self::Brush(brush) => brush.fill_row(x, y, out),
            Self::Image(..) => {
                for (x, out) in (x..).zip(out) {
                    *out = self.sample(point(x, y), x, y);
                }
            }
        }
    }
}

impl CpuRenderer {
    pub(crate) fn border(
        &mut self,
        op: &BorderOp,
        fill: Option<BoxFill<'_>>,
        dst: &mut Surface<'_>,
        clip: ClipContext<'_>,
    ) {
        let patterned = op.style != BorderStyle::Solid;
        // The pattern of a growing box would be cut anew for every size.
        let (shape, transform, grown) = placed(op.shape, op.transform)
            .filter(|_| !patterned)
            .map_or((op.shape, op.transform, 1.0), |(shape, scale)| {
                (shape, Affine::IDENTITY, scale)
            });
        let (Some(outer), Some(from_device)) =
            (Geometry::new(shape, transform), op.transform.inverse())
        else {
            return;
        };
        let rect = intersect(clip.rect, outer.bounds);
        let width = [
            op.widths.top,
            op.widths.right,
            op.widths.bottom,
            op.widths.left,
        ]
        .map(|v| v.max(0.0) * grown);
        if rect.is_empty() || width == [0.0; 4] {
            return;
        }
        let inner = outer.round.inner(width);
        let middle = outer.round.inner(width.map(|v| v * 0.5));
        let pattern = patterned
            .then(|| {
                crate::border_pattern::cached_mask(
                    &mut self.border_patterns,
                    op.style,
                    middle,
                    width,
                    transform,
                    outer.bounds,
                    rect,
                )
            })
            .flatten();
        let one_brush = op.brushes[1..].iter().all(|b| b == &op.brushes[0]);
        let solid_fill = match &fill {
            Some(BoxFill::Brush(Brush::Solid(color))) => Some(Some(color.to_premul_bgra8())),
            Some(_) => None,
            None => Some(None),
        };
        let solid_colors = op.brushes.each_ref().map(|brush| match brush {
            Brush::Solid(color) => Some(color.to_premul_bgra8()),
            _ => None,
        });
        if !patterned
            && clip.node.is_none()
            && let Some(fill) = solid_fill
            && let [Some(a), Some(b), Some(c), Some(d)] = solid_colors
            && crate::patch::draw(
                &mut self.patches,
                outer,
                rect,
                crate::patch::Rim {
                    widths: width,
                    colors: [a, b, c, d],
                    fill,
                },
                dst,
            )
        {
            return;
        }
        let brushes = op
            .brushes
            .each_ref()
            .map(|brush| Paint::new(brush, from_device, &mut self.images));
        let inverse = outer.inverse;
        let fill = match fill {
            Some(BoxFill::Brush(brush)) => Some(BoxPaint::Brush(Paint::new(
                brush,
                from_device,
                &mut self.images,
            ))),
            Some(BoxFill::Image(op)) => ImageSampler::placed(op, from_device, &mut self.images)
                .map(|sampler| BoxPaint::Image(sampler, byte(op.opacity))),
            None => None,
        };
        let outside_shape = outer.device_round();
        let inside_shape = Geometry::from_round(inner, transform).and_then(Geometry::device_round);

        let outer_edges = Edges::new(&mut self.rounds, outer);
        let inner_edges = Geometry::from_round(inner, transform)
            .and_then(|geom| Edges::new(&mut self.rounds, geom));

        let single_mask = clip.single_path_mask();
        for y in rect.y..rect.bottom() {
            let (act_l, act_r) = clip.active_span(y);
            if act_l >= act_r || act_r <= rect.x || act_l >= rect.right() {
                continue;
            }
            let (full_l, full_r) = clip.full_span(y);
            let outer_edge = outer_edges.as_ref().and_then(|edges| edges.row(y));
            let (left, right) = if inverse == Affine::IDENTITY && !patterned {
                inner.solid_span(y)
            } else {
                (0, 0)
            };
            let left = left.saturating_sub(rect.x).clamp(0, rect.width) as usize;
            let right = right.saturating_sub(rect.x).clamp(left as i32, rect.width) as usize;
            let row = dst.row_mut(rect.x, y, rect.width);
            let (start, tail) = row.split_at_mut(left);
            let (inside, end) = tail.split_at_mut(right - left);
            if let Some(fill) = &fill {
                if let Some(color) = fill.solid() {
                    if clip.node.is_none() {
                        paint(inside, color);
                    } else {
                        let in_x = rect.x + left as i32;
                        let in_end = rect.x + right as i32;
                        let al = act_l.max(in_x);
                        let ar = act_r.min(in_end);
                        if al < ar {
                            let s = (al - in_x) as usize;
                            let e = (ar - in_x) as usize;
                            if let Some(mask) = single_mask {
                                let alpha = mask.row(al, y, ar - al);
                                if color >> 24 == 255 {
                                    for (dst, &a) in inside[s..e].iter_mut().zip(alpha) {
                                        if a == 255 {
                                            *dst = color;
                                        } else if a != 0 {
                                            *dst = over(scale(color, a), *dst);
                                        }
                                    }
                                } else {
                                    for (dst, &a) in inside[s..e].iter_mut().zip(alpha) {
                                        if a != 0 {
                                            *dst = over(scale(color, a), *dst);
                                        }
                                    }
                                }
                            } else {
                                let fl = full_l.clamp(al, ar);
                                let fr = full_r.clamp(fl, ar);
                                let fs = (fl - in_x) as usize;
                                let fe = (fr - in_x) as usize;
                                let (mid_part, r_edge) = inside[s..e].split_at_mut(fe - s);
                                let (l_edge, full_run) = mid_part.split_at_mut(fs - s);
                                for (base_x, span) in [(al, l_edge), (fr, r_edge)] {
                                    for (i, dst) in span.iter_mut().enumerate() {
                                        let cov = byte(clip.cover(base_x + i as i32, y));
                                        if cov != 0 {
                                            *dst = over(scale(color, cov), *dst);
                                        }
                                    }
                                }
                                if !full_run.is_empty() {
                                    paint(full_run, color);
                                }
                            }
                        }
                    }
                } else {
                    let in_x = rect.x + left as i32;
                    let in_end = rect.x + right as i32;
                    let al = act_l.max(in_x);
                    let ar = act_r.min(in_end);
                    let mut colors = [0; RUN];
                    for x in (al..ar).step_by(RUN) {
                        let count = (ar - x).min(RUN as i32);
                        let colors = &mut colors[..count as usize];
                        fill.fill_row(x, y, colors);
                        let at = (x - in_x) as usize;
                        let row = &mut inside[at..at + count as usize];
                        if full_l <= x && x + count <= full_r {
                            crate::simd::over_span(row, colors);
                            continue;
                        }
                        for (x, (dst, &color)) in (x..).zip(row.iter_mut().zip(&*colors)) {
                            let cov = if x >= full_l && x < full_r {
                                255
                            } else {
                                byte(clip.cover(x, y))
                            };
                            if cov != 0 {
                                *dst = over(scale(color, cov), *dst);
                            }
                        }
                    }
                }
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
                    let x = al + i as i32;
                    let pattern_area = pattern.as_ref().map(|mask| mask.get(x, y));
                    if pattern_area == Some(0) && fill.is_none() {
                        continue;
                    }
                    let p = point(x, y);
                    let local = inverse.transform_point(p);
                    let outside_area = outer_edge
                        .as_ref()
                        .map_or_else(|| outer.round.coverage(local, inverse), |edge| edge.at(x));
                    let outside = clip.intersect_cover(x, y, outside_area, outside_shape);
                    if outside == 0.0 {
                        continue;
                    }
                    let ring = if let Some(alpha) = pattern_area {
                        (f32::from(alpha) / 255.0).min(outside_area) * (outside / outside_area)
                    } else {
                        let inner = clip.intersect_cover(
                            x,
                            y,
                            inner_edges.as_ref().map_or_else(
                                || inner.coverage(local, inverse),
                                |edges| edges.at(x, y),
                            ),
                            inside_shape,
                        );
                        (outside - inner).max(0.0)
                    };
                    if ring == 0.0 && fill.is_none() {
                        continue;
                    }
                    let rim = if ring == 0.0 {
                        0
                    } else if one_brush {
                        brushes[0].sample(p, x, y)
                    } else {
                        let weights = border_sectors(outer.round, inner, local, inverse, width);
                        mix_rim(weights, |i| brushes[i].sample(p, x, y))
                    };
                    let bg = fill.as_ref().map(|fill| fill.sample(p, x, y));
                    *dst = over(compose(bg, rim, outside, ring), *dst);
                }
            }
        }
    }
}

pub(crate) fn mix_rim(weights: [f32; 4], color: impl Fn(usize) -> Pixel) -> Pixel {
    let total: f32 = weights.iter().sum();
    if total == 0.0 {
        return 0;
    }
    let mut premul = [0.0; 4];
    for (i, weight) in weights.into_iter().enumerate().filter(|(_, w)| *w > 0.0) {
        for (dst, src) in premul.iter_mut().zip(channels(color(i))) {
            *dst += src * (weight / total);
        }
    }
    pack(premul)
}

pub(crate) fn compose(bg: Option<Pixel>, rim: Pixel, outside: f32, ring: f32) -> Pixel {
    if let Some(bg) = bg {
        // The rim and interior are disjoint areas. Average before blending.
        let color = lerp(channels(bg), channels(over(rim, bg)), ring / outside);
        pack(color.map(|channel| channel * outside))
    } else {
        scale(rim, byte(ring))
    }
}
