use crate::filter::{filter_halo, filters};
use crate::lens::Lens;
use crate::pixel::{Pixel, byte, over, scale, straight};
use crate::shape::Round;
use crate::storage::{Surface, View, area, bounds, intersect, outset, point};
use mara_scene::{Backdrop, CpuShaderInput, Glass};
use mara_types::{Affine, IntRect, Point};

pub(crate) struct Background<'a> {
    pub view: View<'a>,
    pub ancestor: Option<&'a Background<'a>>,
}

impl Background<'_> {
    fn pixel(&self, x: i32, y: i32) -> Pixel {
        let p = self.view.get(x, y);
        if p >> 24 == 255 {
            p
        } else {
            self.ancestor
                .map_or(p, |parent| over(p, parent.pixel(x, y)))
        }
    }

    fn capture(&self, into: &mut Surface<'_>) {
        let r = into.rect;
        if self.ancestor.is_none() && intersect(self.view.rect, r) == r {
            into.copy(r, self.view);
            return;
        }
        for y in r.y..r.bottom() {
            for (i, dst) in into.row_mut(r.x, y, r.width).iter_mut().enumerate() {
                *dst = self.pixel(r.x + i as i32, y);
            }
        }
    }
}

pub(crate) fn reach(backdrop: &Backdrop) -> i32 {
    filter_halo(&backdrop.filters)
        .saturating_add(glass_reach(backdrop.glass))
        .saturating_add(effect_reach(backdrop))
        .saturating_add(1)
}

/// How far the effect of an element reads that the processor can run.
#[cfg(feature = "effects")]
fn effect_reach(backdrop: &Backdrop) -> i32 {
    let runs = backdrop.shader.as_ref().is_some_and(|s| s.runs_on_cpu());
    backdrop.effect_halo().filter(|_| runs).unwrap_or(0)
}

#[cfg(not(feature = "effects"))]
fn effect_reach(_: &Backdrop) -> i32 {
    0
}

/// Whether it has a shader that does not say how far it reads.
pub(crate) fn reads_anywhere(backdrop: &Backdrop) -> bool {
    backdrop.shader.as_ref().is_some_and(|s| s.cpu.is_some())
}

fn glass_reach(glass: Option<Glass>) -> i32 {
    glass.map_or(0, |g| {
        ((g.refraction.abs() + g.dispersion.abs()).ceil() as i32).saturating_add(1)
    })
}

impl crate::CpuRenderer {
    pub(crate) fn backdrop(
        &mut self,
        effect: &Backdrop,
        dst: &mut Surface<'_>,
        background: &Background<'_>,
        viewport: IntRect,
    ) {
        let round = Round::backdrop(effect);
        let visible = intersect(bounds(round.rect), dst.rect);
        if visible.is_empty() {
            return;
        }
        let shader = match effect.shader.as_ref() {
            Some(s) => match s.cpu {
                Some(cpu) => Some((s, cpu)),
                None => {
                    #[cfg(feature = "effects")]
                    let element = s.element.is_some();
                    #[cfg(not(feature = "effects"))]
                    let element = false;
                    if !s.wgsl.is_empty() && !element {
                        crate::warn_skipped_shader();
                    }
                    None
                }
            },
            None => None,
        };
        let read = if shader.is_some() {
            viewport
        } else {
            intersect(viewport, outset(visible, reach(effect)))
        };
        if read.is_empty() {
            return;
        }
        let mut pixels = self.pool.take(area(read));
        background.capture(&mut Surface::packed(read, &mut pixels));
        filters(&effect.filters, read, &mut pixels, true, &mut self.pool);
        let filtered = View {
            rect: read,
            pixels: &pixels,
            stride: read.width as usize,
        };
        #[cfg(feature = "effects")]
        if let Some(run) = crate::effects::behind(effect) {
            let lens = effect
                .glass
                .map(|glass| (Lens::get(&mut self.lenses, round, glass), glass));
            let texel = |x, y| match lens {
                Some((lens, glass)) => lens.sample(round, glass, filtered, point(x, y)),
                None => filtered.clamped(x, y),
            };
            let place = match effect.place {
                Some((shape, transform)) => (Round::new(shape), transform),
                None => (round, Affine::IDENTITY),
            };
            crate::effects::draw_behind(run, place, dst, visible, &texel);
            self.pool.give(pixels);
            return;
        }
        if shader.is_none()
            && effect.glass.is_none()
            && read.intersect(visible) == Some(visible)
            && round.is_rect()
            && mara_types::Rect::from(bounds(round.rect)) == round.rect
        {
            dst.copy(visible, filtered);
            self.pool.give(pixels);
            return;
        }
        let lens = effect
            .glass
            .map(|glass| (Lens::get(&mut self.lenses, round, glass), glass));
        if let Some((lens, glass)) = lens.filter(|_| shader.is_none()) {
            for y in visible.y..visible.bottom() {
                lens.draw(
                    round,
                    glass,
                    filtered,
                    visible.x,
                    y,
                    dst.row_mut(visible.x, y, visible.width),
                );
            }
            self.pool.give(pixels);
            return;
        }
        let sample = |p: Point| {
            lens.map_or_else(
                || filtered.sample(p, true),
                |(lens, glass)| lens.sample(round, glass, filtered, p),
            )
        };
        let sample_color = |p| straight(sample(p));
        let whole = read.intersect(visible) == Some(visible);
        for y in visible.y..visible.bottom() {
            let mut inside = (0, 0);
            if shader.is_none() && whole {
                let (from, to) = round.solid_span(y);
                let from = from.clamp(visible.x, visible.right());
                inside = (from, to.clamp(from, visible.right()));
                let count = inside.1 - from;
                dst.row_mut(from, y, count)
                    .copy_from_slice(filtered.row(from, y, count));
            }
            for (i, dst) in dst
                .row_mut(visible.x, y, visible.width)
                .iter_mut()
                .enumerate()
            {
                let x = visible.x + i as i32;
                if x >= inside.0 && x < inside.1 {
                    continue;
                }
                let p = point(x, y);
                let coverage = byte(round.coverage(p, Affine::IDENTITY));
                if coverage == 0 {
                    continue;
                }
                let color = match shader {
                    Some((effect, cpu)) => cpu(&CpuShaderInput {
                        position: p,
                        bounds: round.rect,
                        uniforms: &effect.uniforms,
                        backdrop: Some(&sample_color),
                    })
                    .to_premul_bgra8(),
                    None => filtered.clamped(x, y),
                };
                *dst = scale(color, coverage);
            }
        }
        self.pool.give(pixels);
    }
}
