//! Static image element with off-thread decoding, caching, placeholders, fade-in, and fit modes.

use crate::context::{MediaContext, use_media_context};
use crate::fit::{ObjectFit, ObjectPosition, compute_placement};
use crate::sizes;
use crate::source::{IntoPictureSource, PictureSource};
use mara_media::{DecodeLimits, DecodedImage, ImageKey, LoadHandle};
use mara_reactive::{Scope, Signal, untrack};
use mara_scene::{Filter, Image, ImageOp, Layer, Op, RectOp, Scene, Shape};
use mara_types::{Color, Rect, SharedStr, Size};
use mara_ui::{
    Element, Interactive, IntoElement, Leaf, LeafCx, Overflow, Role, StyleParts, Styled, dynamic,
    leaf, show,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Default quiet fade-in duration when a decoded image arrives from disk or bytes.
pub const DEFAULT_FADE_IN: Duration = Duration::from_millis(180);

/// Only re-decode when the displayed physical size exceeds the current buffer by this ratio.
const REDECODE_GROWTH_FACTOR: f32 = 1.25;

/// A side of a decode target that the picture itself decides.
const UNBOUNDED: u32 = u32::MAX;

/// The side, in logical pixels, of the box of a picture whose size is not known
/// yet. Painting skips empty boxes, and painting is what asks for the content of
/// a picture that can be seen, so the box must not be empty: it is at least a
/// device pixel, which cannot be snapped away wherever it lies.
fn probe_side(scale: f32) -> f32 {
    if scale >= 1.0 {
        1.0
    } else {
        // A little over, against rounding in the division.
        1.01 / scale
    }
}

type ViewFactory = Rc<dyn Fn(Scope) -> Element>;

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
/// shared [`MediaContext`] cache.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadPhase {
    Loading,
    Ready,
    Error,
}

#[derive(Clone)]
struct DecodeDelivery {
    generation: u64,
    key: ImageKey,
    target: (u32, u32),
    result: Result<DecodedImage, SharedStr>,
}

struct PictureInner {
    media: MediaContext,
    source: PictureSource,
    fit: ObjectFit,
    position: ObjectPosition,
    intrinsic_size: Option<Size>,
    placeholder_color: Option<Color>,
    preview: Option<Image>,
    preview_blur: f32,
    fade_in: Duration,
    limits: DecodeLimits,
    delivery: Signal<Option<DecodeDelivery>>,
    phase: Signal<LoadPhase>,
    revision: Signal<u64>,
    generation: u64,
    in_flight: Option<LoadHandle>,
    in_flight_target: Option<(u32, u32)>,
    /// The target of the last delivered decode. It is not requested twice, so
    /// a limit or a full cache cannot keep the loader busy.
    delivered_target: Option<(u32, u32)>,
    image: Option<Image>,
    original_size: Option<(u32, u32)>,
    pending_fade: bool,
    fade_start: Option<Instant>,
    error_message: Option<SharedStr>,
    /// The widest the layout would let the picture be, in logical pixels.
    available_width: Option<f32>,
}

impl PictureInner {
    /// Whether nothing says yet how large the picture is.
    fn size_unknown(&self) -> bool {
        self.intrinsic_size.is_none() && self.original_size.is_none() && self.image.is_none()
    }

    /// Takes over a decoded size, and lays out again if it is news.
    fn learn_size(&mut self, size: (u32, u32)) {
        sizes::remember(&self.source, size);
        if self.original_size != Some(size) {
            self.original_size = Some(size);
            if self.intrinsic_size.is_none() {
                self.revision.update(|r| *r = r.wrapping_add(1));
            }
        }
    }

    fn cancel_in_flight(&mut self) {
        if let Some(handle) = self.in_flight.take() {
            handle.cancel();
        }
        self.in_flight_target = None;
    }

    fn set_source(&mut self, source: PictureSource) {
        if self.source == source {
            return;
        }
        self.cancel_in_flight();
        self.generation = self.generation.wrapping_add(1);
        self.source = source;
        self.image = None;
        self.original_size = sizes::remembered(&self.source);
        self.delivered_target = None;
        self.pending_fade = false;
        self.fade_start = None;
        self.error_message = None;

        if let PictureSource::Image(img) = &self.source {
            self.image = Some(img.clone());
            self.original_size = Some(img.size);
            self.phase.set(LoadPhase::Ready);
        } else {
            self.phase.set(LoadPhase::Loading);
        }
        self.revision.update(|r| *r = r.wrapping_add(1));
    }

    fn apply_delivery(&mut self, delivery: DecodeDelivery) {
        if delivery.generation != self.generation {
            return;
        }
        self.in_flight = None;
        self.in_flight_target = None;
        match delivery.result {
            Ok(decoded) => {
                sizes::remember(&self.source, decoded.original_size);
                let mut key = delivery.key;
                // Cached under what a box of this size asks for, so that the
                // picture finds it when it is mounted again.
                if delivery.target.0 == UNBOUNDED || delivery.target.1 == UNBOUNDED {
                    let fitted = decode_target(self.fit, delivery.target, decoded.original_size);
                    key = self.source.cache_key(Some(fitted)).unwrap_or(key);
                }
                self.media.insert_cached(key, decoded.clone());
                // The first decode guesses the size from the box alone. If the
                // crop needs more pixels, keep the placeholder and ask again
                // instead of showing a soft picture first.
                if self.image.is_none() && self.original_size.is_none() {
                    let need = decode_target(self.fit, delivery.target, decoded.original_size);
                    if !sharp_enough(decoded.image.size, decoded.original_size, need) {
                        self.original_size = Some(decoded.original_size);
                        self.revision.update(|r| *r = r.wrapping_add(1));
                        return;
                    }
                }
                self.delivered_target = Some(delivery.target);
                let first_ready = self.image.is_none();
                self.image = Some(decoded.image);
                self.original_size = Some(decoded.original_size);
                self.error_message = None;
                self.phase.set(LoadPhase::Ready);
                if first_ready && !self.fade_in.is_zero() {
                    self.pending_fade = true;
                    self.fade_start = None;
                }
            }
            Err(msg) => {
                if self.image.is_none() {
                    sizes::forget(&self.source);
                    self.original_size = None;
                    self.error_message = Some(msg);
                    self.phase.set(LoadPhase::Error);
                }
            }
        }
        self.revision.update(|r| *r = r.wrapping_add(1));
    }

    fn ensure_loaded(&mut self, bounds: (u32, u32)) {
        if matches!(self.source, PictureSource::Image(_)) {
            return;
        }
        let mut target = match self.original_size {
            Some(original) => decode_target(self.fit, bounds, original),
            None => bounds,
        };
        if let (Some(img), Some(original)) = (&self.image, self.original_size)
            && (sharp_enough(img.size, original, target) || self.delivered_target == Some(target))
        {
            return;
        }
        if let Some(pending) = self.in_flight_target {
            let covers = (target.0 as f32) <= (pending.0 as f32) * REDECODE_GROWTH_FACTOR
                && (target.1 as f32) <= (pending.1 as f32) * REDECODE_GROWTH_FACTOR;
            if covers {
                return;
            }
        }

        let Some(mut key) = self.source.cache_key(Some(target)) else {
            return;
        };
        if let Some(cached) = self.media.get_cached(&key) {
            let need = decode_target(self.fit, bounds, cached.original_size);
            let enough =
                need == target || sharp_enough(cached.image.size, cached.original_size, need);
            self.learn_size(cached.original_size);
            if enough {
                self.cancel_in_flight();
                self.image = Some(cached.image);
                self.delivered_target = Some(need);
                self.pending_fade = false;
                self.fade_start = None;
                self.error_message = None;
                self.phase.set(LoadPhase::Ready);
                return;
            }
            target = need;
            let Some(larger) = self.source.cache_key(Some(target)) else {
                return;
            };
            key = larger;
            if let Some(cached) = self.media.get_cached(&key) {
                self.cancel_in_flight();
                self.image = Some(cached.image);
                self.delivered_target = Some(target);
                self.pending_fade = false;
                self.fade_start = None;
                self.error_message = None;
                self.phase.set(LoadPhase::Ready);
                return;
            }
        }
        if self.phase.get_untracked() == LoadPhase::Error && self.image.is_none() {
            return;
        }

        self.cancel_in_flight();
        self.in_flight_target = Some(target);
        let generation = self.generation;
        let sender = self.delivery.sender();
        let limits = self.limits;
        let cb_key = key.clone();
        let callback = move |res: Result<DecodedImage, mara_media::MediaError>| {
            let mapped = res.map_err(|err| SharedStr::from(err.to_string()));
            sender.set(Some(DecodeDelivery {
                generation,
                key: cb_key,
                target,
                result: mapped,
            }));
        };
        let handle = match &self.source {
            PictureSource::Path(path) => {
                self.media
                    .load_file(path.clone(), Some(target), limits, callback)
            }
            PictureSource::Bytes(bytes) => {
                self.media
                    .load_bytes(Arc::clone(bytes), Some(target), limits, callback)
            }
            PictureSource::Image(_) => return,
        };
        self.in_flight = Some(handle);
    }
}

/// The buffer size `fit` needs in a box of `bounds` physical pixels, for a
/// picture of size `original`. The decoder fits pictures inside its target, so
/// a crop or a stretch has to ask for more than the box.
fn decode_target(fit: ObjectFit, bounds: (u32, u32), original: (u32, u32)) -> (u32, u32) {
    let (width, height) = original;
    if width == 0 || height == 0 {
        return bounds;
    }
    // The box takes the picture's proportions, so there is nothing to crop.
    if (bounds.0 == UNBOUNDED || bounds.1 == UNBOUNDED) && fit != ObjectFit::None {
        return mara_media::fit_within(width, height, bounds.0, bounds.1);
    }
    match fit {
        ObjectFit::Contain | ObjectFit::ScaleDown => {
            mara_media::fit_within(width, height, bounds.0, bounds.1)
        }
        ObjectFit::Cover | ObjectFit::Fill => {
            let k = (f64::from(bounds.0) / f64::from(width))
                .max(f64::from(bounds.1) / f64::from(height))
                .min(1.0);
            let side = |v: u32| (f64::from(v) * k - 1e-6).ceil().max(1.0) as u32;
            (side(width), side(height))
        }
        ObjectFit::None => original,
    }
}

/// Whether a buffer serves `need` without a new decode. A picture shown at its
/// own size must be exact; a resampled one may be a little short.
fn sharp_enough(have: (u32, u32), original: (u32, u32), need: (u32, u32)) -> bool {
    let native = have.0 >= original.0 && have.1 >= original.1;
    native
        || (need != original
            && (need.0 as f32) <= (have.0 as f32) * REDECODE_GROWTH_FACTOR
            && (need.1 as f32) <= (have.1 as f32) * REDECODE_GROWTH_FACTOR)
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

        let body = dynamic(move |cx: Scope| {
            let media = explicit_ctx.clone().unwrap_or_else(use_media_context);
            let initial_source = untrack(|| source_fn());
            let (initial_image, initial_orig, initial_phase) = match &initial_source {
                PictureSource::Image(img) => (Some(img.clone()), Some(img.size), LoadPhase::Ready),
                _ => (None, sizes::remembered(&initial_source), LoadPhase::Loading),
            };
            let delivery = cx.signal::<Option<DecodeDelivery>>(None);
            let phase = cx.signal(initial_phase);
            let revision = cx.signal(0u64);

            let inner = Rc::new(RefCell::new(PictureInner {
                media,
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
            }));

            // Cancel any in-flight decode when this picture unmounts.
            let cleanup_inner = Rc::clone(&inner);
            cx.on_cleanup(move || {
                cleanup_inner.borrow_mut().cancel_in_flight();
            });

            // Apply delivered async decodes.
            let deliver_inner = Rc::clone(&inner);
            cx.effect(move || {
                if let Some(msg) = delivery.get() {
                    deliver_inner.borrow_mut().apply_delivery(msg);
                }
            });

            // React to source changes without tearing down the Picture subtree.
            let src_fn = Rc::clone(&source_fn);
            let src_inner = Rc::clone(&inner);
            cx.effect(move || {
                let next = src_fn();
                src_inner.borrow_mut().set_source(next);
            });

            let leaf_el = leaf(PictureLeaf { inner }, revision)
                .grow(1.0)
                .full()
                .min_width(0.0)
                .min_height(0.0);

            let mut container = mara_ui::stack()
                .grow(1.0)
                .full()
                .min_width(0.0)
                .min_height(0.0);
            if let Some(ph) = placeholder_view.clone() {
                let is_loading = cx.memo(move || phase.get() == LoadPhase::Loading);
                container = container.child(show(is_loading, move |sc| ph(sc)));
            }
            container = container.child(leaf_el);
            if let Some(err_v) = error_view.clone() {
                let is_err = cx.memo(move || phase.get() == LoadPhase::Error);
                container = container.child(show(is_err, move |sc| err_v(sc)));
            }
            container
        });

        self.element.child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_decode_enough_pixels_and_contain_does_not() {
        let original = (400, 200);
        assert_eq!(
            decode_target(ObjectFit::Cover, (100, 100), original),
            (200, 100)
        );
        assert_eq!(
            decode_target(ObjectFit::Fill, (100, 100), original),
            (200, 100)
        );
        assert_eq!(
            decode_target(ObjectFit::Contain, (100, 100), original),
            (100, 50)
        );
        assert_eq!(
            decode_target(ObjectFit::None, (100, 100), original),
            original
        );
        assert!(sharp_enough((100, 50), original, (110, 55)));
        // At its own size only the exact pixels will do.
        assert!(!sharp_enough((360, 180), original, original));
    }
}
