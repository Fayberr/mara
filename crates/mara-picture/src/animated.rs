//! Animated GIF and WebP element with exact `Wakeup::At` frame scheduling.

use crate::fit::{ObjectFit, ObjectPosition, compute_placement};
use crate::sizes;
use crate::source::{IntoPictureSource, PictureSource};
use mara_media::{Animation, DecodeLimits, MediaError};
use mara_reactive::{Reactive, Scope, Signal, untrack};
use mara_scene::{Image, ImageId, ImageOp, Op, Path, PathOp, PathPaint, RectOp, Scene, Shape};
use mara_types::{Color, Point, Rect, SharedStr, Size};
use mara_ui::{
    Element, Interactive, IntoElement, Leaf, LeafCx, Overflow, Role, StyleParts, Styled, dynamic,
    leaf, show,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type ViewFactory = Rc<dyn Fn(Scope) -> Element>;

/// Single lazy worker thread for opening GIF/WebP animations off the UI thread.
/// Exits automatically after 5 s idle so idle apps keep zero extra threads.
struct AnimWorker {
    state: Mutex<AnimWorkerState>,
    notify: Condvar,
}

struct AnimWorkerState {
    queue: VecDeque<Box<dyn FnOnce() + Send + 'static>>,
    alive: bool,
}

impl AnimWorker {
    fn global() -> &'static AnimWorker {
        use std::sync::OnceLock;
        static WORKER: OnceLock<AnimWorker> = OnceLock::new();
        WORKER.get_or_init(|| AnimWorker {
            state: Mutex::new(AnimWorkerState {
                queue: VecDeque::new(),
                alive: false,
            }),
            notify: Condvar::new(),
        })
    }

    fn spawn(job: impl FnOnce() + Send + 'static) {
        let worker = Self::global();
        let mut state = worker.state.lock().unwrap_or_else(|e| e.into_inner());
        state.queue.push_back(Box::new(job));
        if state.alive {
            worker.notify.notify_one();
            return;
        }
        state.alive = true;
        let _ = thread::Builder::new()
            .name("mara-anim".into())
            .spawn(move || {
                let worker = Self::global();
                loop {
                    let job = {
                        let mut state = worker.state.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if let Some(job) = state.queue.pop_front() {
                                break job;
                            }
                            let (guard, timeout) = worker
                                .notify
                                .wait_timeout(state, Duration::from_secs(5))
                                .unwrap_or_else(|e| e.into_inner());
                            state = guard;
                            if timeout.timed_out() && state.queue.is_empty() {
                                state.alive = false;
                                return;
                            }
                        }
                    };
                    job();
                }
            });
    }
}

/// An animated GIF or WebP element built with [`animated_picture`] or
/// [`animated_picture_rx`].
///
/// Uses `Wakeup::At` timed to each frame boundary (never `Wakeup::NextFrame`).
/// Pauses automatically when hidden, scrolled out of view, or when the window is
/// occluded. Honors reduced motion by showing the first frame and starting on click.
pub struct AnimatedPicture {
    element: Element,
    source_fn: Box<dyn Fn() -> PictureSource>,
    playing_fn: Option<Box<dyn Fn() -> bool>>,
    fit: ObjectFit,
    position: ObjectPosition,
    intrinsic_size: Option<Size>,
    placeholder_color: Option<Color>,
    placeholder_view: Option<ViewFactory>,
    error_view: Option<ViewFactory>,
    limits: DecodeLimits,
}

impl std::fmt::Debug for AnimatedPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnimatedPicture")
            .field("fit", &self.fit)
            .field("position", &self.position)
            .field("intrinsic_size", &self.intrinsic_size)
            .finish_non_exhaustive()
    }
}

/// Displays an animated GIF or WebP from a file path, encoded bytes, or a
/// [`Signal`]/[`Memo`] of either.
pub fn animated_picture(source: impl IntoPictureSource) -> AnimatedPicture {
    AnimatedPicture::new(source.into_source_fn())
}

/// Displays an animated GIF or WebP whose source comes from a reactive closure.
pub fn animated_picture_rx<T>(source: impl Fn() -> T + 'static) -> AnimatedPicture
where
    T: Into<PictureSource>,
{
    AnimatedPicture::new(Box::new(move || source().into()))
}

impl AnimatedPicture {
    fn new(source_fn: Box<dyn Fn() -> PictureSource>) -> Self {
        let element = mara_ui::stack()
            .role(Role::Image)
            .overflow(Overflow::Hidden);
        Self {
            element,
            source_fn,
            playing_fn: None,
            fit: ObjectFit::Cover,
            position: ObjectPosition::CENTER,
            intrinsic_size: None,
            placeholder_color: None,
            placeholder_view: None,
            error_view: None,
            limits: DecodeLimits::default(),
        }
    }

    /// How frames fill the box. Defaults to [`ObjectFit::Cover`].
    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    /// Alignment of frames inside the box. Defaults to [`ObjectPosition::CENTER`].
    pub fn position(mut self, position: ObjectPosition) -> Self {
        self.position = position;
        self
    }

    /// Alternative text exposed to assistive technology via `aria_label`.
    pub fn alt(mut self, text: impl Into<SharedStr>) -> Self {
        self.element = self.element.role(Role::Image).aria_label(text);
        self
    }

    /// Reserves an intrinsic logical size (and aspect ratio) before loading finishes.
    pub fn intrinsic_size(mut self, width: f32, height: f32) -> Self {
        if width > 0.0 && height > 0.0 {
            self.intrinsic_size = Some(Size::new(width, height));
            self.element = self.element.aspect_ratio(width / height);
        }
        self
    }

    /// Solid color shown while the animation header is loading.
    pub fn placeholder_color(mut self, color: Color) -> Self {
        self.placeholder_color = Some(color);
        self
    }

    /// Element shown while loading.
    pub fn placeholder<E: IntoElement + 'static>(
        mut self,
        view: impl Fn(Scope) -> E + 'static,
    ) -> Self {
        self.placeholder_view = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// Element shown if loading or decoding fails.
    pub fn error<E: IntoElement + 'static>(mut self, view: impl Fn(Scope) -> E + 'static) -> Self {
        self.error_view = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// Resource limits enforced while decoding frames.
    pub fn limits(mut self, limits: DecodeLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Externally controls whether the animation plays.
    pub fn playing(mut self, playing: impl Reactive<bool>) -> Self {
        self.playing_fn = Some(Box::new(move || playing.get()));
        self
    }
}

impl Styled for AnimatedPicture {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.element.style_parts()
    }
}

impl Interactive for AnimatedPicture {
    fn element_mut(&mut self) -> &mut Element {
        &mut self.element
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnimPhase {
    Loading,
    Ready,
    Error,
}

enum LoadedAnim {
    Ready(Box<Animation>),
    Err(SharedStr),
}

#[derive(Clone)]
struct AnimDelivery {
    generation: u64,
    payload: Arc<Mutex<Option<LoadedAnim>>>,
}

struct AnimInner {
    source: PictureSource,
    fit: ObjectFit,
    position: ObjectPosition,
    intrinsic_size: Option<Size>,
    placeholder_color: Option<Color>,
    limits: DecodeLimits,
    delivery: Signal<Option<AnimDelivery>>,
    phase: Signal<AnimPhase>,
    revision: Signal<u64>,
    user_playing: Signal<Option<bool>>,
    external_playing: bool,
    generation: u64,
    cancel: Option<Arc<AtomicBool>>,
    animation: Option<Animation>,
    static_image: Option<Image>,
    /// The size this source had the last time it was loaded.
    remembered: Option<(u32, u32)>,
    elapsed: Duration,
    last_tick: Option<Instant>,
    error_message: Option<SharedStr>,
}

impl AnimInner {
    fn cancel_load(&mut self) {
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Release);
        }
    }

    fn start_load(&mut self, source: PictureSource) {
        self.cancel_load();
        self.generation = self.generation.wrapping_add(1);
        self.source = source.clone();
        self.animation = None;
        self.static_image = None;
        self.remembered = sizes::known(&self.source, &self.limits);
        self.elapsed = Duration::ZERO;
        self.last_tick = None;
        self.error_message = None;

        if let PictureSource::Image(img) = source {
            self.static_image = Some(img);
            self.phase.set(AnimPhase::Ready);
            self.revision.update(|r| *r = r.wrapping_add(1));
            return;
        }

        self.phase.set(AnimPhase::Loading);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(Arc::clone(&cancel));
        let generation = self.generation;
        let sender = self.delivery.sender();
        let limits = self.limits;
        let image_id = ImageId::unique();

        AnimWorker::spawn(move || {
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let result = match source {
                PictureSource::Path(path) => Animation::from_file(path, image_id, None, limits),
                PictureSource::Bytes(bytes) => Animation::from_bytes(bytes, image_id, None, limits),
                PictureSource::Image(_) => return,
            };
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let payload = match result {
                Ok(anim) => LoadedAnim::Ready(Box::new(anim)),
                Err(err) => LoadedAnim::Err(err_message(err)),
            };
            sender.set(Some(AnimDelivery {
                generation,
                payload: Arc::new(Mutex::new(Some(payload))),
            }));
        });
        self.revision.update(|r| *r = r.wrapping_add(1));
    }

    fn apply_delivery(&mut self, delivery: AnimDelivery) {
        if delivery.generation != self.generation {
            return;
        }
        self.cancel = None;
        let payload = delivery
            .payload
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let Some(payload) = payload else {
            return;
        };
        match payload {
            LoadedAnim::Ready(anim) => {
                sizes::remember(&self.source, anim.size());
                self.animation = Some(*anim);
                self.elapsed = Duration::ZERO;
                self.last_tick = None;
                self.phase.set(AnimPhase::Ready);
            }
            LoadedAnim::Err(msg) => {
                sizes::forget(&self.source);
                self.remembered = None;
                self.error_message = Some(msg);
                self.phase.set(AnimPhase::Error);
            }
        }
        self.revision.update(|r| *r = r.wrapping_add(1));
    }
}

fn err_message(err: MediaError) -> SharedStr {
    SharedStr::from(err.to_string())
}

struct AnimLeaf {
    inner: Rc<RefCell<AnimInner>>,
}

impl Leaf for AnimLeaf {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, width: Option<f32>) -> Size {
        let inner = self.inner.borrow();
        let nat = inner
            .intrinsic_size
            .or_else(|| {
                inner
                    .animation
                    .as_ref()
                    .map(|a| Size::new(a.size().0 as f32, a.size().1 as f32))
            })
            .or_else(|| {
                inner
                    .static_image
                    .as_ref()
                    .map(|i| Size::new(i.size.0 as f32, i.size.1 as f32))
            })
            .or_else(|| inner.remembered.map(|(w, h)| Size::new(w as f32, h as f32)));
        let Some(nat) = nat else {
            return Size::ZERO;
        };
        match width {
            Some(max_w) if max_w.is_finite() && max_w > 0.0 && nat.width > max_w => {
                let s = max_w / nat.width;
                Size::new(max_w, nat.height * s)
            }
            _ => nat,
        }
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, out: &mut Scene) {
        if rect.is_empty() {
            return;
        }
        let mut inner = self.inner.borrow_mut();

        if inner.animation.is_none() && inner.static_image.is_none() {
            if let Some(color) = inner.placeholder_color
                && color.a > 0.0
            {
                out.push(Op::Rect(RectOp::new(Shape::rect(rect), color)));
            }
            return;
        }

        if let Some(img) = inner.static_image.clone() {
            let nat = Size::new(img.size.0 as f32, img.size.1 as f32);
            if let Some((src, dest)) =
                compute_placement(inner.fit, inner.position, nat, img.size, rect, cx.scale)
            {
                let mut op = ImageOp::new(img, Shape::rect(dest));
                op.src = src;
                out.push(Op::Image(op));
            }
            return;
        }

        let user_pref = inner.user_playing.get_untracked();
        let active_pref = user_pref.unwrap_or(!cx.reduced_motion);
        let should_play = inner.external_playing && active_pref && !cx.window_occluded;
        let show_play_badge =
            cx.reduced_motion && user_pref != Some(true) && inner.external_playing;

        if should_play {
            if let Some(prev) = inner.last_tick {
                inner.elapsed = inner
                    .elapsed
                    .saturating_add(cx.now.saturating_duration_since(prev));
            }
            inner.last_tick = Some(cx.now);
        } else {
            inner.last_tick = None;
        }

        let fit = inner.fit;
        let position = inner.position;
        let elapsed = inner.elapsed;
        let Some(anim) = inner.animation.as_mut() else {
            return;
        };
        let query = match anim.frame_at(elapsed) {
            Ok(q) => q,
            Err(err) => {
                inner.error_message = Some(err_message(err));
                inner.animation = None;
                inner.last_tick = None;
                inner.phase.set(AnimPhase::Error);
                return;
            }
        };
        let anim_size = anim.size();
        let nat = Size::new(anim_size.0 as f32, anim_size.1 as f32);
        let img = query.image;
        if let Some((src, dest)) = compute_placement(fit, position, nat, img.size, rect, cx.scale) {
            let mut op = ImageOp::new(img, Shape::rect(dest));
            op.src = src;
            out.push(Op::Image(op));
        }

        if should_play && let Some(next_due) = query.next_due {
            // Schedule exact next frame boundary with Wakeup::At (never NextFrame).
            cx.wake_at(cx.now + next_due);
        } else {
            inner.last_tick = None;
        }

        if show_play_badge && query.next_due.is_some() {
            draw_play_badge(rect, cx.scale, out);
        }
    }
}

fn draw_play_badge(rect: Rect, scale: f32, out: &mut Scene) {
    let d = (36.0 * scale).min(rect.width * 0.5).min(rect.height * 0.5);
    if d < 10.0 {
        return;
    }
    let cx = rect.x + rect.width * 0.5;
    let cy = rect.y + rect.height * 0.5;
    let circle = Rect::new(cx - d * 0.5, cy - d * 0.5, d, d);
    out.push(Op::Rect(RectOp::new(
        Shape::rounded(circle, d * 0.5),
        Color::rgba8(15, 23, 42, 185),
    )));
    let r = d * 0.22;
    let mut tri = Path::new();
    tri.move_to(Point::new(cx - r * 0.55, cy - r))
        .line_to(Point::new(cx + r * 0.95, cy))
        .line_to(Point::new(cx - r * 0.55, cy + r))
        .close();
    out.push(Op::Path(PathOp::new(
        Arc::new(tri),
        PathPaint::Fill(mara_scene::FillRule::NonZero),
        Color::WHITE,
    )));
}

impl IntoElement for AnimatedPicture {
    fn into_element(self) -> Element {
        let source_fn = Rc::new(self.source_fn);
        let playing_fn = self.playing_fn.map(Rc::new);
        let fit = self.fit;
        let position = self.position;
        let intrinsic_size = self.intrinsic_size;
        let placeholder_color = self.placeholder_color;
        let placeholder_view = self.placeholder_view;
        let error_view = self.error_view;
        let limits = self.limits;

        type ClickSignals = (Signal<Option<bool>>, Signal<u64>);
        let click_signal_holder: Rc<RefCell<Option<ClickSignals>>> = Rc::new(RefCell::new(None));
        let click_holder_clone = Rc::clone(&click_signal_holder);

        let body = dynamic(move |cx: Scope| {
            let initial_source = untrack(|| source_fn());
            let initial_playing = playing_fn.as_ref().is_none_or(|f| untrack(|| f()));
            let delivery = cx.signal::<Option<AnimDelivery>>(None);
            let phase = cx.signal(AnimPhase::Loading);
            let revision = cx.signal(0u64);
            let user_playing = cx.signal::<Option<bool>>(None);

            *click_holder_clone.borrow_mut() = Some((user_playing, revision));

            let inner = Rc::new(RefCell::new(AnimInner {
                source: initial_source.clone(),
                fit,
                position,
                intrinsic_size,
                placeholder_color,
                limits,
                delivery,
                phase,
                revision,
                user_playing,
                external_playing: initial_playing,
                generation: 0,
                cancel: None,
                animation: None,
                static_image: None,
                remembered: None,
                elapsed: Duration::ZERO,
                last_tick: None,
                error_message: None,
            }));

            let cleanup_inner = Rc::clone(&inner);
            cx.on_cleanup(move || {
                cleanup_inner.borrow_mut().cancel_load();
            });

            let deliver_inner = Rc::clone(&inner);
            cx.effect(move || {
                if let Some(msg) = delivery.get() {
                    deliver_inner.borrow_mut().apply_delivery(msg);
                }
            });

            let src_fn = Rc::clone(&source_fn);
            let src_inner = Rc::clone(&inner);
            let mut first = true;
            cx.effect(move || {
                let next = src_fn();
                let mut inner = src_inner.borrow_mut();
                if first || inner.source != next {
                    first = false;
                    inner.start_load(next);
                }
            });

            if let Some(pf) = playing_fn.clone() {
                let p_inner = Rc::clone(&inner);
                cx.effect(move || {
                    let on = pf();
                    let mut inner = p_inner.borrow_mut();
                    if inner.external_playing != on {
                        inner.external_playing = on;
                        if !on {
                            inner.last_tick = None;
                        }
                        inner.revision.update(|r| *r = r.wrapping_add(1));
                    }
                });
            }

            let leaf_el = leaf(AnimLeaf { inner }, revision)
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
                let is_loading = cx.memo(move || phase.get() == AnimPhase::Loading);
                container = container.child(show(is_loading, move |sc| ph(sc)));
            }
            container = container.child(leaf_el);
            if let Some(err_v) = error_view.clone() {
                let is_err = cx.memo(move || phase.get() == AnimPhase::Error);
                container = container.child(show(is_err, move |sc| err_v(sc)));
            }
            container
        });

        self.element
            .on_click(move || {
                if let Some((user_playing, revision)) = *click_signal_holder.borrow() {
                    let next = match user_playing.get_untracked() {
                        Some(true) => false,
                        Some(false) | None => true,
                    };
                    user_playing.set(Some(next));
                    revision.update(|r| *r = r.wrapping_add(1));
                }
            })
            .child(body)
    }
}
