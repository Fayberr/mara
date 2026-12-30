//! Static image element with off-thread decoding, caching, placeholders, fade-in, and fit modes.

use crate::context::{MediaContext, use_media_context};
use crate::fit::{ObjectFit, ObjectPosition, compute_placement};
use crate::loading::{DecodeDelivery, LoadPhase, PictureInner};
use crate::sizes;
use crate::source::{IntoPictureSource, PictureSource};
use crate::target::{UNBOUNDED, probe_side};
use mara_media::DecodeLimits;
use mara_reactive::{Scope, untrack};
use mara_scene::{Filter, Image, ImageOp, Layer, Op, RectOp, Scene, Shape};
use mara_types::{Color, Rect, SharedStr, Size};
use mara_ui::{
    BoundsRef, Element, Interactive, IntoElement, Leaf, LeafCx, Overflow, Role, StyleParts, Styled,
    dynamic, leaf, show,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// Default quiet fade-in duration when a decoded image arrives from disk or bytes.
pub const DEFAULT_FADE_IN: Duration = Duration::from_millis(180);

type ViewFactory = Rc<dyn Fn(Scope) -> Element>;

/// The view shown instead of the pixels. Once they have been here it takes no
/// room, so that a box they shaped does not move when they go.
fn stand_in(view: &ViewFactory, inner: &RefCell<PictureInner>, cx: Scope) -> Element {
    let shaped = inner.try_borrow().is_ok_and(|inner| inner.shown);
    if shaped {
        mara_ui::stack().absolute().inset(0.0).child(view(cx))
    } else {
        view(cx)
    }
}

/// A picture element built with [`picture`] or [`picture_rx`].
pub struct Picture {
    element: Element,
    source_fn: Box<dyn Fn() -> PictureSource>,
    fit: ObjectFit,
    position: ObjectPosition,
    intrinsic_size: Option<Size>,
    placeholder_color: Option<Color>,
    placeholder_view: Option<ViewFactory>,
    error_view: Option<ViewFactory>,
    preview: Option<Image>,
    preview_blur: f32,
    fade_in: Duration,
    limits: DecodeLimits,
    context: Option<MediaContext>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("fit", &self.fit)
            .field("position", &self.position)
            .field("intrinsic_size", &self.intrinsic_size)
            .field("fade_in", &self.fade_in)
            .finish_non_exhaustive()
    }
}

/// Displays an image from a file path, encoded bytes, a ready [`Image`], or a
/// [`Signal`]/[`Memo`] of any of them.
///
/// Decoding happens off the UI thread at the displayed physical size using the
/// shared [`MediaContext`] cache, whose capacity is also the budget for what
/// mounted pictures keep: see [`MediaContext`].
pub fn picture(source: impl IntoPictureSource) -> Picture {
    Picture::new(source.into_source_fn())
}

/// Displays an image whose source comes from a reactive closure.
pub fn picture_rx<T>(source: impl Fn() -> T + 'static) -> Picture
where
    T: Into<PictureSource>,
{
    Picture::new(Box::new(move || source().into()))
}

impl Picture {
    fn new(source_fn: Box<dyn Fn() -> PictureSource>) -> Self {
        let element = mara_ui::stack()
            .role(Role::Image)
            .overflow(Overflow::Hidden);
        Self {
            element,
            source_fn,
            fit: ObjectFit::Cover,
            position: ObjectPosition::CENTER,
            intrinsic_size: None,
            placeholder_color: None,
            placeholder_view: None,
            error_view: None,
            preview: None,
            preview_blur: 12.0,
            fade_in: DEFAULT_FADE_IN,
            limits: DecodeLimits::default(),
            context: None,
        }
    }

    /// How the image fills its box. Defaults to [`ObjectFit::Cover`].
    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    /// Alignment of the image inside its box. Defaults to [`ObjectPosition::CENTER`].
    pub fn position(mut self, position: ObjectPosition) -> Self {
        self.position = position;
        self
    }

    /// Alternative text exposed to assistive technology via `aria_label`.
    pub fn alt(mut self, text: impl Into<SharedStr>) -> Self {
        self.element = self.element.role(Role::Image).aria_label(text);
        self
    }

    /// Reserves an intrinsic logical size (and aspect ratio) before decoding completes
    /// so layout does not jump when the image arrives.
    pub fn intrinsic_size(mut self, width: f32, height: f32) -> Self {
        if width > 0.0 && height > 0.0 {
            self.intrinsic_size = Some(Size::new(width, height));
            self.element = self.element.aspect_ratio(width / height);
        }
        self
    }

    /// Solid color shown while the image is loading.
    pub fn placeholder_color(mut self, color: Color) -> Self {
        self.placeholder_color = Some(color);
        self
    }

    /// Element shown while the image is loading.
    pub fn placeholder<E: IntoElement + 'static>(
        mut self,
        view: impl Fn(Scope) -> E + 'static,
    ) -> Self {
        self.placeholder_view = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// Tiny preview image drawn blurred immediately while the full image decodes.
    pub fn preview(mut self, image: Image) -> Self {
        self.preview = Some(image);
        self
    }

    /// Blur radius in logical pixels for [`Self::preview`]. Defaults to `12.0`.
    pub fn preview_blur(mut self, radius: f32) -> Self {
        self.preview_blur = radius.max(0.0);
        self
    }

    /// Element shown if decoding fails.
    pub fn error<E: IntoElement + 'static>(mut self, view: impl Fn(Scope) -> E + 'static) -> Self {
        self.error_view = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// Quiet fade-in duration when a newly decoded image finishes loading.
    /// Pass [`Duration::ZERO`] to disable. Instant under reduced motion.
    pub fn fade_in(mut self, duration: Duration) -> Self {
        self.fade_in = duration;
        self
    }

    /// Resource limits enforced while decoding this picture.
    pub fn limits(mut self, limits: DecodeLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Uses a specific [`MediaContext`] instead of looking one up from context.
    pub fn context(mut self, ctx: MediaContext) -> Self {
        self.context = Some(ctx);
        self
    }
}

impl Styled for Picture {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.element.style_parts()
    }
}

impl Interactive for Picture {
    fn element_mut(&mut self) -> &mut Element {
        &mut self.element
    }
}

struct PictureLeaf {
    inner: Rc<RefCell<PictureInner>>,
}

impl Leaf for PictureLeaf {
    fn measure(&mut self, cx: &mut LeafCx<'_>, width: Option<f32>) -> Size {
        let probe = probe_side(cx.scale);
        let mut inner = self.inner.borrow_mut();
        if let Some(width) = width.filter(|w| w.is_finite() && *w > probe) {
            inner.available_width = Some(width);
        }
        let size = inner
            .intrinsic_size
            .or_else(|| {
                inner
                    .original_size
                    .map(|(w, h)| Size::new(w as f32, h as f32))
            })
            .or_else(|| {
                inner
                    .image
                    .as_ref()
                    .map(|img| Size::new(img.size.0 as f32, img.size.1 as f32))
            });
        let Some(nat) = size else {
            return match inner.phase.get_untracked() {
                LoadPhase::Loading => Size::new(probe, probe),
                LoadPhase::Ready | LoadPhase::Error => Size::ZERO,
            };
        };
        match width {
            Some(max_w) if max_w.is_finite() && max_w > 0.0 && nat.width > max_w => {
                let scale = max_w / nat.width;
                Size::new(max_w, nat.height * scale)
            }
            _ => nat,
        }
    }

    fn size_pending(&self) -> bool {
        let inner = self.inner.borrow();
        matches!(inner.source, PictureSource::Path(_))
            && inner.size_unknown()
            && inner.phase.get_untracked() == LoadPhase::Loading
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        if rect.is_empty() {
            return;
        }
        let mut inner = self.inner.borrow_mut();
        let mut target = (
            rect.width.round().max(1.0) as u32,
            rect.height.round().max(1.0) as u32,
        );
        let thin = |side: f32| side <= (probe_side(cx.scale) * cx.scale).ceil();
        let probing = inner.size_unknown() && (thin(rect.width) || thin(rect.height));
        if probing {
            if thin(rect.width) {
                target.0 = inner
                    .available_width
                    .map_or(UNBOUNDED, |w| (w * cx.scale).round().max(1.0) as u32);
            }
            if thin(rect.height) {
                target.1 = UNBOUNDED;
            }
        }
        inner.ensure_loaded(target);
        // Only painting asks for pixels, so this finds all that have any.
        if !inner.listed && (inner.decoded().is_some() || inner.in_flight.is_some()) {
            inner.listed = true;
            inner.media.listed(&self.inner);
        }
        // Nothing to show in a box that is only there to be asked.
        if probing && inner.image.is_none() {
            return;
        }

        let image_opacity = if inner.image.is_some() {
            if inner.pending_fade {
                inner.pending_fade = false;
                if cx.reduced_motion || inner.fade_in.is_zero() {
                    inner.fade_start = None;
                    1.0
                } else {
                    inner.fade_start = Some(cx.now);
                    cx.animate();
                    0.0
                }
            } else if let Some(start) = inner.fade_start {
                let elapsed = cx.now.saturating_duration_since(start);
                if elapsed >= inner.fade_in {
                    inner.fade_start = None;
                    1.0
                } else {
                    let t = (elapsed.as_secs_f32() / inner.fade_in.as_secs_f32()).clamp(0.0, 1.0);
                    // Ease-out cubic for a quiet fade-in.
                    let eased = 1.0 - (1.0 - t).powi(3);
                    cx.animate();
                    eased
                }
            } else {
                1.0
            }
        } else {
            0.0
        };

        // Show placeholder color and/or tiny blurred preview until the main image is opaque.
        if image_opacity < 1.0 {
            if let Some(color) = inner.placeholder_color
                && color.a > 0.0
            {
                out.push(Op::Rect(RectOp::new(Shape::rect(rect), color)));
            }
            if let Some(preview) = inner.preview.clone()
                && preview.has_valid_pixel_count()
                && preview.size.0 > 0
                && preview.size.1 > 0
            {
                let nat = Size::new(preview.size.0 as f32, preview.size.1 as f32);
                if let Some((src, dest)) =
                    compute_placement(inner.fit, inner.position, nat, preview.size, rect, cx.scale)
                {
                    let blur_px = inner.preview_blur * cx.scale;
                    if blur_px > 0.0 {
                        let mut layer = Layer::new(rect);
                        layer.filters = Arc::from([Filter::Blur(blur_px)]);
                        out.push(Op::PushLayer(layer));
                    }
                    let mut op = ImageOp::new(preview, Shape::rect(dest));
                    op.src = src;
                    out.push(Op::Image(op));
                    if blur_px > 0.0 {
                        out.push(Op::PopLayer);
                    }
                }
            }
        }

        if let Some(img) = inner.image.clone()
            && img.has_valid_pixel_count()
            && img.size.0 > 0
            && img.size.1 > 0
            && image_opacity > 0.0
        {
            let orig = inner
                .original_size
                .map(|(w, h)| Size::new(w as f32, h as f32))
                .unwrap_or_else(|| Size::new(img.size.0 as f32, img.size.1 as f32));
            if let Some((src, dest)) =
                compute_placement(inner.fit, inner.position, orig, img.size, rect, cx.scale)
            {
                let mut op = ImageOp::new(img, Shape::rect(dest));
                op.src = src;
                op.opacity = image_opacity;
                out.push(Op::Image(op));
            }
        }
    }
}

impl IntoElement for Picture {
    fn into_element(self) -> Element {
        let source_fn = Rc::new(self.source_fn);
        let fit = self.fit;
        let position = self.position;
        let intrinsic_size = self.intrinsic_size;
        let placeholder_color = self.placeholder_color;
        let placeholder_view = self.placeholder_view;
        let error_view = self.error_view;
        let preview = self.preview;
        let preview_blur = self.preview_blur;
        let fade_in = self.fade_in;
        let limits = self.limits;
        let explicit_ctx = self.context;

        let bounds = BoundsRef::default();
        let placed = bounds.clone();

        let body = dynamic(move |cx: Scope| {
            let media = explicit_ctx.clone().unwrap_or_else(use_media_context);
            let initial_source = untrack(|| source_fn());
            let (initial_image, initial_orig, initial_phase) = match &initial_source {
                PictureSource::Image(img) => (Some(img.clone()), Some(img.size), LoadPhase::Ready),
                _ => (
                    None,
                    sizes::known(&initial_source, &limits),
                    LoadPhase::Loading,
                ),
            };
            let delivery = cx.signal::<Option<DecodeDelivery>>(None);
            let phase = cx.signal(initial_phase);
            let revision = cx.signal(0u64);
            let epoch = cx.signal(0u64);

            let inner = Rc::new(RefCell::new(PictureInner {
                media: media.clone(),
                source: initial_source,
                fit,
                position,
                intrinsic_size,
                placeholder_color,
                preview: preview.clone(),
                preview_blur,
                fade_in,
                limits,
                delivery,
                phase,
                revision,
                generation: 1,
                in_flight: None,
                in_flight_target: None,
                delivered_target: None,
                image: initial_image,
                original_size: initial_orig,
                pending_fade: false,
                fade_start: None,
                error_message: None,
                available_width: None,
                bounds: placed.clone(),
                seen: 0,
                cached_as: None,
                epoch,
                shown: false,
                listed: false,
            }));

            // Cancel any in-flight decode when this picture unmounts.
            let cleanup_inner = Rc::clone(&inner);
            cx.on_cleanup(move || {
                cleanup_inner.borrow_mut().cancel_in_flight();
            });

            // Apply delivered async decodes.
            let deliver_inner = Rc::clone(&inner);
            let budget = media.clone();
            cx.effect(move || {
                if let Some(msg) = delivery.get() {
                    let grew = deliver_inner.borrow_mut().apply_delivery(msg);
                    if grew {
                        budget.trim();
                    }
                }
            });

            // React to source changes without tearing down the Picture subtree.
            let src_fn = Rc::clone(&source_fn);
            let src_inner = Rc::clone(&inner);
            cx.effect(move || {
                let next = src_fn();
                src_inner.borrow_mut().set_source(next);
            });

            let drawn = Rc::clone(&inner);
            let leaf_el = dynamic(move |_| {
                // A new leaf, with nothing drawn yet, when asked to draw anew.
                epoch.get();
                let inner = Rc::clone(&drawn);
                leaf(PictureLeaf { inner }, revision)
                    .grow(1.0)
                    .full()
                    .min_width(0.0)
                    .min_height(0.0)
            });

            let mut container = mara_ui::stack()
                .grow(1.0)
                .full()
                .min_width(0.0)
                .min_height(0.0);
            if let Some(ph) = placeholder_view.clone() {
                let is_loading = cx.memo(move || phase.get() == LoadPhase::Loading);
                let of = Rc::clone(&inner);
                container = container.child(show(is_loading, move |sc| stand_in(&ph, &of, sc)));
            }
            container = container.child(leaf_el);
            if let Some(err_v) = error_view.clone() {
                let is_err = cx.memo(move || phase.get() == LoadPhase::Error);
                let of = Rc::clone(&inner);
                container = container.child(show(is_err, move |sc| stand_in(&err_v, &of, sc)));
            }
            container
        });

        self.element.bounds_into(&bounds).child(body)
    }
}
