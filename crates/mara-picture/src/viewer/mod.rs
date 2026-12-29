//! Full-window image viewer overlay with zoom, pan inertia, keyboard controls,
//! and open/close motion from a thumbnail rect.

mod leaf;
mod view;

use crate::source::PictureSource;
use mara_reactive::{Scope, Signal};
use mara_scene::Image;
use mara_types::{Point, Rect, SharedStr, Size};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub use view::image_viewer;

const MIN_ZOOM_FACTOR: f32 = 0.25;
const MAX_ZOOM: f32 = 16.0;
const MOTION_DURATION: Duration = Duration::from_millis(150);
const INERTIA_FRICTION: f32 = 6.5;
const INERTIA_STOP_SPEED: f32 = 8.0;
const PAN_STEP_PX: f32 = 48.0;
/// A press that travels further than this is a drag, not a click.
const CLICK_SLOP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MotionMode {
    Opening,
    Open,
    Closing,
}

struct ViewerInner {
    /// What was asked to be shown.
    source: Signal<Option<PictureSource>>,
    /// Its pixels, once there are any.
    image: Signal<Option<Image>>,
    /// Why there are none, if decoding failed.
    error: Signal<Option<SharedStr>>,
    /// When painting first found no pixels, to hold back the spinner.
    waiting_since: Option<Instant>,
    open: Signal<bool>,
    mounted: Signal<bool>,
    origin_rect: Signal<Option<Rect>>,
    revision: Signal<u64>,
    /// Current zoom in logical pixels per image pixel. `None` tracks fit zoom.
    zoom: Option<f32>,
    /// Pan offset relative to viewport center, in logical pixels.
    pan: Point,
    dragging: bool,
    last_pointer: Point,
    last_drag_time: Option<Instant>,
    velocity: Point,
    last_inertia_time: Option<Instant>,
    motion: MotionMode,
    motion_start: Option<Instant>,
    close_from_rect: Option<Rect>,
    viewport: Size,
    scale: f32,
}

impl ViewerInner {
    fn has_image(&self) -> bool {
        self.image.with_untracked(Option::is_some)
    }

    fn set_image(&mut self, image: Image) {
        self.waiting_since = None;
        self.image.set(Some(image));
        self.bump();
    }

    fn set_error(&mut self, message: SharedStr) {
        self.waiting_since = None;
        self.error.set(Some(message));
        self.bump();
    }

    fn natural_size(&self) -> Size {
        self.image
            .with_untracked(|img| {
                img.as_ref()
                    .map(|i| Size::new(i.size.0 as f32, i.size.1 as f32))
            })
            .unwrap_or(Size::new(1.0, 1.0))
    }

    fn fit_zoom(&self) -> f32 {
        let nat = self.natural_size();
        if nat.width <= 0.0
            || nat.height <= 0.0
            || self.viewport.width <= 0.0
            || self.viewport.height <= 0.0
        {
            return 1.0;
        }
        (self.viewport.width / nat.width)
            .min(self.viewport.height / nat.height)
            .min(1.0)
    }

    fn current_zoom(&self) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit_zoom())
    }

    fn displayed_rect_logical(&self) -> Rect {
        let nat = self.natural_size();
        let z = self.current_zoom();
        let w = nat.width * z;
        let h = nat.height * z;
        let cx = self.viewport.width * 0.5 + self.pan.x;
        let cy = self.viewport.height * 0.5 + self.pan.y;
        Rect::new(cx - w * 0.5, cy - h * 0.5, w, h)
    }

    /// Whether a press at `from` released at `to` asks to leave: a click
    /// beside the picture, or anywhere while there is none.
    fn is_backdrop_click(&self, from: Point, to: Point) -> bool {
        if (to.x - from.x).hypot(to.y - from.y) > CLICK_SLOP {
            return false;
        }
        !self.has_image() || !self.displayed_rect_logical().contains(to)
    }

    fn clamp_pan(&mut self) {
        let nat = self.natural_size();
        let z = self.current_zoom();
        let max_x = ((nat.width * z - self.viewport.width) * 0.5).max(0.0);
        let max_y = ((nat.height * z - self.viewport.height) * 0.5).max(0.0);
        self.pan.x = self.pan.x.clamp(-max_x, max_x);
        self.pan.y = self.pan.y.clamp(-max_y, max_y);
    }

    fn zoom_around(&mut self, factor: f32, focal: Point) {
        if !factor.is_finite() || factor <= 0.0 || !self.has_image() {
            return;
        }
        let fit = self.fit_zoom();
        let min_z = (fit * MIN_ZOOM_FACTOR).min(0.1);
        let old_z = self.current_zoom();
        let new_z = (old_z * factor).clamp(min_z, MAX_ZOOM);
        if (new_z - old_z).abs() < 1e-5 {
            return;
        }
        let ratio = new_z / old_z;
        let rel = Point::new(
            focal.x - self.viewport.width * 0.5,
            focal.y - self.viewport.height * 0.5,
        );
        self.pan.x = rel.x - (rel.x - self.pan.x) * ratio;
        self.pan.y = rel.y - (rel.y - self.pan.y) * ratio;
        self.zoom = Some(new_z);
        self.velocity = Point::ZERO;
        self.clamp_pan();
        self.bump();
    }

    fn set_fit(&mut self) {
        self.zoom = None;
        self.pan = Point::ZERO;
        self.velocity = Point::ZERO;
        self.bump();
    }

    fn set_actual_size(&mut self, focal: Point) {
        let target_z = 1.0 / self.scale.max(1.0);
        let old_z = self.current_zoom();
        self.zoom_around(target_z / old_z.max(1e-4), focal);
    }

    fn toggle_fit_or_actual(&mut self, focal: Point) {
        let fit = self.fit_zoom();
        let actual = 1.0 / self.scale.max(1.0);
        let target = if (actual - fit).abs() < 0.05 {
            fit * 2.0
        } else {
            actual
        };
        if (self.current_zoom() - fit).abs() < 0.05 {
            let old_z = self.current_zoom();
            self.zoom_around(target / old_z.max(1e-4), focal);
        } else {
            self.set_fit();
        }
    }

    fn begin_open(&mut self) {
        self.zoom = None;
        self.pan = Point::ZERO;
        self.velocity = Point::ZERO;
        self.dragging = false;
        self.last_drag_time = None;
        self.last_inertia_time = None;
        self.motion = MotionMode::Opening;
        self.motion_start = None;
        self.close_from_rect = None;
        self.waiting_since = None;
        self.mounted.set(true);
        self.bump();
    }

    fn begin_close(&mut self) {
        if self.motion == MotionMode::Closing {
            return;
        }
        self.dragging = false;
        self.velocity = Point::ZERO;
        self.last_inertia_time = None;
        self.open.set(false);
        if self.origin_rect.get_untracked().is_some() {
            self.close_from_rect = Some(self.displayed_rect_logical());
            self.motion = MotionMode::Closing;
            self.motion_start = None;
        }
        // Overlay::dialog() runs a 150 ms exit fade matching MOTION_DURATION,
        // so closing immediately unmounts after the thumbnail motion completes
        // without mutating signals during paint or adding a second exit fade.
        self.mounted.set(false);
        self.bump();
    }

    fn bump(&self) {
        self.revision.update(|r| *r = r.wrapping_add(1));
    }
}

/// Controller handle for an [`image_viewer`] overlay.
#[derive(Clone)]
pub struct ImageViewer {
    inner: Rc<RefCell<ViewerInner>>,
}

impl std::fmt::Debug for ImageViewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("ImageViewer")
            .field("open", &inner.open.get_untracked())
            .field("zoom", &inner.current_zoom())
            .field("pan", &inner.pan)
            .finish()
    }
}

impl ImageViewer {
    /// Creates a new viewer controller owned by `cx`.
    pub fn new(cx: Scope) -> Self {
        let inner = Rc::new(RefCell::new(ViewerInner {
            source: cx.signal(None),
            image: cx.signal(None),
            error: cx.signal(None),
            waiting_since: None,
            open: cx.signal(false),
            mounted: cx.signal(false),
            origin_rect: cx.signal(None),
            revision: cx.signal(0),
            zoom: None,
            pan: Point::ZERO,
            dragging: false,
            last_pointer: Point::ZERO,
            last_drag_time: None,
            velocity: Point::ZERO,
            last_inertia_time: None,
            motion: MotionMode::Open,
            motion_start: None,
            close_from_rect: None,
            viewport: Size::new(800.0, 600.0),
            scale: 1.0,
        }));
        Self { inner }
    }

    /// Opens the viewer, optionally growing out of a thumbnail `rect`.
    ///
    /// Takes anything a [`picture`](crate::picture) takes: a path, encoded
    /// bytes or a ready image. Paths and bytes are decoded off the UI thread
    /// at full size while the viewer shows that it is waiting.
    ///
    /// ```
    /// # use mara_picture::ImageViewer;
    /// # use mara_reactive::Scope;
    /// let viewer = ImageViewer::new(Scope::new_root());
    /// viewer.open("photos/harbour.jpg", None);
    /// assert!(viewer.is_loading());
    /// ```
    pub fn open(&self, source: impl Into<PictureSource>, thumbnail: Option<Rect>) {
        let source = source.into();
        let mut inner = self.inner.borrow_mut();
        inner.image.set(match &source {
            PictureSource::Image(image) => Some(image.clone()),
            _ => None,
        });
        inner.error.set(None);
        inner.source.set(Some(source));
        inner.origin_rect.set(thumbnail);
        inner.open.set(true);
        inner.begin_open();
    }

    /// Closes the viewer, animating back to the thumbnail rect if one was supplied.
    pub fn close(&self) {
        self.inner.borrow_mut().begin_close();
    }

    /// Whether the viewer is currently open.
    pub fn is_open(&self) -> bool {
        self.inner.borrow().open.get()
    }

    /// Whether the viewer is open and still waiting for the pixels.
    pub fn is_loading(&self) -> bool {
        let inner = self.inner.borrow();
        inner.open.get() && inner.image.with(Option::is_none) && inner.error.with(Option::is_none)
    }

    /// Why the picture could not be shown, if it could not.
    pub fn error(&self) -> Option<SharedStr> {
        self.inner.borrow().error.get()
    }

    /// Current zoom factor (logical pixels per image pixel).
    pub fn zoom(&self) -> f32 {
        self.inner.borrow().current_zoom()
    }

    /// Current pan offset relative to the viewport center.
    pub fn pan(&self) -> Point {
        self.inner.borrow().pan
    }

    /// Applies a pinch/zoom multiplier centered around `focal` (logical window pixels).
    pub fn pinch(&self, factor: f32, focal: Point) {
        self.inner.borrow_mut().zoom_around(factor, focal);
    }

    /// Resets view to fit the whole image inside the viewport.
    pub fn fit(&self) {
        self.inner.borrow_mut().set_fit();
    }

    /// Zooms to 100% (one physical pixel per image pixel) around the viewport center.
    pub fn actual_size(&self) {
        let mut inner = self.inner.borrow_mut();
        let center = Point::new(inner.viewport.width * 0.5, inner.viewport.height * 0.5);
        inner.set_actual_size(center);
    }
}
