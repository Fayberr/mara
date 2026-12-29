//! Draws the scrim, the picture in its motion, and a spinner while waiting.

use super::{INERTIA_FRICTION, INERTIA_STOP_SPEED, MOTION_DURATION, MotionMode, ViewerInner};
use mara_scene::{ImageOp, Op, RectOp, Scene, Shape};
use mara_types::{Color, Point, Rect, Size};
use mara_ui::{Leaf, LeafCx};
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A wait shorter than this shows nothing, so a cached picture does not flash a spinner.
const SPINNER_DELAY: Duration = Duration::from_millis(200);
const SPINNER_STEP: Duration = Duration::from_millis(90);
const SPINNER_DOTS: u32 = 8;
const SCRIM_ALPHA: f32 = 0.88;

pub(super) struct ViewerLeaf {
    pub(super) inner: Rc<RefCell<ViewerInner>>,
}

impl Leaf for ViewerLeaf {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        if rect.is_empty() {
            return;
        }
        let mut inner = self.inner.borrow_mut();
        let s = cx.scale.max(0.001);
        inner.viewport = Size::new(rect.width / s, rect.height / s);
        inner.scale = s;

        if !inner.has_image() {
            out.push(Op::Rect(RectOp::new(
                Shape::rect(rect),
                Color::new(0.02, 0.03, 0.06, SCRIM_ALPHA),
            )));
            if inner.error.with_untracked(Option::is_none) && inner.motion != MotionMode::Closing {
                paint_spinner(&mut inner.waiting_since, cx, rect, out);
            }
            return;
        }

        let (scrim_alpha, draw_rect_logical) = match inner.motion {
            MotionMode::Opening => {
                let origin = inner.origin_rect.get_untracked();
                if cx.reduced_motion || origin.is_none() {
                    inner.motion = MotionMode::Open;
                    inner.motion_start = None;
                    (SCRIM_ALPHA, inner.displayed_rect_logical())
                } else {
                    let start = *inner.motion_start.get_or_insert(cx.now);
                    let t = (cx.now.saturating_duration_since(start).as_secs_f32()
                        / MOTION_DURATION.as_secs_f32())
                    .clamp(0.0, 1.0);
                    let eased = 1.0 - (1.0 - t).powi(3);
                    if t >= 1.0 {
                        inner.motion = MotionMode::Open;
                        inner.motion_start = None;
                    } else {
                        cx.animate();
                    }
                    let target = inner.displayed_rect_logical();
                    let from = origin.unwrap_or(target);
                    (SCRIM_ALPHA, lerp_rect(from, target, eased))
                }
            }
            MotionMode::Closing => {
                let origin = inner.origin_rect.get_untracked();
                if cx.reduced_motion || origin.is_none() {
                    (0.0, inner.displayed_rect_logical())
                } else {
                    let start = *inner.motion_start.get_or_insert(cx.now);
                    let t = (cx.now.saturating_duration_since(start).as_secs_f32()
                        / MOTION_DURATION.as_secs_f32())
                    .clamp(0.0, 1.0);
                    let eased = 1.0 - (1.0 - t).powi(3);
                    if t < 1.0 {
                        cx.animate();
                    }
                    let target = origin.unwrap_or_else(|| inner.displayed_rect_logical());
                    let from = inner
                        .close_from_rect
                        .unwrap_or_else(|| inner.displayed_rect_logical());
                    (SCRIM_ALPHA, lerp_rect(from, target, eased))
                }
            }
            MotionMode::Open => {
                if !inner.dragging && inner.velocity.x.hypot(inner.velocity.y) > INERTIA_STOP_SPEED
                {
                    if let Some(prev) = inner.last_inertia_time {
                        let dt = cx
                            .now
                            .saturating_duration_since(prev)
                            .as_secs_f32()
                            .min(0.05);
                        if dt > 0.0 {
                            let decay = (-INERTIA_FRICTION * dt).exp();
                            inner.pan.x += inner.velocity.x * dt;
                            inner.pan.y += inner.velocity.y * dt;
                            inner.velocity.x *= decay;
                            inner.velocity.y *= decay;
                            inner.clamp_pan();
                        }
                    }
                    if inner.velocity.x.hypot(inner.velocity.y) > INERTIA_STOP_SPEED {
                        inner.last_inertia_time = Some(cx.now);
                        cx.animate();
                    } else {
                        inner.velocity = Point::ZERO;
                        inner.last_inertia_time = None;
                    }
                }
                (SCRIM_ALPHA, inner.displayed_rect_logical())
            }
        };

        if scrim_alpha > 0.0 {
            out.push(Op::Rect(RectOp::new(
                Shape::rect(rect),
                Color::new(0.02, 0.03, 0.06, scrim_alpha),
            )));
        }
        if let Some(img) = inner.image.get_untracked()
            && img.has_valid_pixel_count()
        {
            let dest = Rect::new(
                rect.x + draw_rect_logical.x * s,
                rect.y + draw_rect_logical.y * s,
                draw_rect_logical.width * s,
                draw_rect_logical.height * s,
            );
            out.push(Op::Image(ImageOp::new(img, Shape::rect(dest))));
        }
    }
}

/// Eight dots on a ring, the brightest one moving round.
fn paint_spinner(since: &mut Option<Instant>, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
    let start = *since.get_or_insert(cx.now);
    let waited = cx.now.saturating_duration_since(start);
    if waited < SPINNER_DELAY {
        cx.wake_at(start + SPINNER_DELAY);
        return;
    }
    let head = if cx.reduced_motion {
        0
    } else {
        cx.wake_at(cx.now + SPINNER_STEP);
        (waited.as_millis() / SPINNER_STEP.as_millis()) as u32 % SPINNER_DOTS
    };
    let ring = 16.0 * cx.scale;
    let dot = 3.0 * cx.scale;
    let center = rect.center();
    for at in 0..SPINNER_DOTS {
        let (sin, cos) = (TAU * at as f32 / SPINNER_DOTS as f32).sin_cos();
        let age = (head + SPINNER_DOTS - at) % SPINNER_DOTS;
        let alpha = 0.95 - 0.1 * age as f32;
        let bounds = Rect::new(
            center.x + ring * sin - dot,
            center.y - ring * cos - dot,
            dot * 2.0,
            dot * 2.0,
        );
        out.push(Op::Rect(RectOp::new(
            Shape::rounded(bounds, dot),
            Color::new(1.0, 1.0, 1.0, alpha),
        )));
    }
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::new(
        a.x + (b.x - a.x) * t,
        a.y + (b.y - a.y) * t,
        a.width + (b.width - a.width) * t,
        a.height + (b.height - a.height) * t,
    )
}
