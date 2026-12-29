//! The overlay element: input, the close button and decoding.

use super::leaf::ViewerLeaf;
use super::{INERTIA_STOP_SPEED, ImageViewer, MotionMode, PAN_STEP_PX, ViewerInner};
use crate::context::{MediaContext, use_media_context};
use crate::source::PictureSource;
use mara_media::{DecodeLimits, DecodedImage, ImageKey, LoadHandle};
use mara_reactive::{Scope, Signal};
use mara_types::{Color, CursorIcon, Key, Point, PointerButton, SharedStr};
use mara_ui::{
    Element, Event, Interactive, Overlay, Role, Shadow, Styled, leaf, overlay, show, stack,
    svg_path, text,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// Mounts the overlay element driven by `viewer`.
pub fn image_viewer(viewer: ImageViewer) -> Element {
    let mounted = viewer.inner.borrow().mounted;
    let inner = Rc::clone(&viewer.inner);
    let spec = Overlay::dialog()
        .scrim(Color::TRANSPARENT)
        .dismiss_on_escape(false)
        .dismiss_on_outside_press(false);

    overlay(mounted, spec, move |cx| {
        let rev = inner.borrow().revision;
        let down_inner = Rc::clone(&inner);
        let move_inner = Rc::clone(&inner);
        let up_inner = Rc::clone(&inner);
        let wheel_inner = Rc::clone(&inner);
        let dbl_inner = Rc::clone(&inner);
        let key_inner = Rc::clone(&inner);
        let cancel_inner = Rc::clone(&inner);
        let pinch_inner = Rc::clone(&inner);
        load_pictures(cx, &inner);
        let error = inner.borrow().error;
        let pressed = Rc::new(Cell::new(None::<Point>));
        let released = Rc::clone(&pressed);

        let viewer_leaf = leaf(
            ViewerLeaf {
                inner: Rc::clone(&inner),
            },
            rev,
        )
        .grow(1.0)
        .full()
        .min_width(0.0)
        .min_height(0.0);

        let close_inner = Rc::clone(&inner);
        stack()
            .full()
            .role(Role::Dialog)
            .aria_label("Image viewer")
            .focusable(true)
            .autofocus()
            .on_pointer_down(move |e: &mut Event| {
                if e.button() != Some(PointerButton::Primary) {
                    return;
                }
                let mut inner = down_inner.borrow_mut();
                if inner.motion == MotionMode::Closing {
                    return;
                }
                inner.dragging = true;
                inner.last_pointer = e.local_position();
                inner.last_drag_time = Some(Instant::now());
                inner.velocity = Point::ZERO;
                inner.last_inertia_time = None;
                pressed.set(Some(e.local_position()));
                e.capture_pointer();
                e.stop_propagation();
            })
            .on_pointer_move(move |e: &mut Event| {
                let mut inner = move_inner.borrow_mut();
                if !inner.dragging {
                    return;
                }
                let now = Instant::now();
                let pos = e.local_position();
                let dx = pos.x - inner.last_pointer.x;
                let dy = pos.y - inner.last_pointer.y;
                if let Some(prev) = inner.last_drag_time {
                    let dt = now.saturating_duration_since(prev).as_secs_f32();
                    if dt > 1e-4 {
                        let ivx = dx / dt;
                        let ivy = dy / dt;
                        // Exponential smoothing for stable release inertia.
                        inner.velocity.x = inner.velocity.x * 0.4 + ivx * 0.6;
                        inner.velocity.y = inner.velocity.y * 0.4 + ivy * 0.6;
                    }
                }
                inner.last_pointer = pos;
                inner.last_drag_time = Some(now);
                inner.pan.x += dx;
                inner.pan.y += dy;
                inner.clamp_pan();
                inner.bump();
                e.stop_propagation();
            })
            .on_pointer_up(move |e: &mut Event| {
                let mut inner = up_inner.borrow_mut();
                if !inner.dragging {
                    return;
                }
                inner.dragging = false;
                inner.last_drag_time = None;
                let at = e.local_position();
                if released
                    .take()
                    .is_some_and(|from| inner.is_backdrop_click(from, at))
                {
                    inner.begin_close();
                    e.stop_propagation();
                    return;
                }
                if inner.velocity.x.hypot(inner.velocity.y) > INERTIA_STOP_SPEED {
                    inner.last_inertia_time = None;
                    inner.bump();
                } else {
                    inner.velocity = Point::ZERO;
                }
                e.stop_propagation();
            })
            // A second finger takes the drag away to pinch.
            .on_pointer_cancel(move |_| {
                let mut inner = cancel_inner.borrow_mut();
                inner.dragging = false;
                inner.velocity = Point::ZERO;
            })
            .on_pinch(move |e: &mut Event| {
                let mut inner = pinch_inner.borrow_mut();
                // The picture follows the middle of the fingers and grows
                // around it.
                inner.pan.x += e.delta().x;
                inner.pan.y += e.delta().y;
                inner.zoom_around(e.pinch_scale(), e.local_position());
                inner.clamp_pan();
                inner.bump();
                e.stop_propagation();
            })
            .on_wheel(move |e: &mut Event| {
                let dy = e.delta().y;
                if dy.abs() < 1e-4 {
                    return;
                }
                let factor = (dy * 0.0025).exp();
                wheel_inner
                    .borrow_mut()
                    .zoom_around(factor, e.local_position());
                e.prevent_default();
                e.stop_propagation();
            })
            .on_double_click(move || {
                let mut inner = dbl_inner.borrow_mut();
                let focal = inner.last_pointer;
                inner.toggle_fit_or_actual(focal);
            })
            .on_key_down(move |e: &mut Event| {
                let Some(key_ev) = e.key() else {
                    return;
                };
                let mut inner = key_inner.borrow_mut();
                let center = Point::new(inner.viewport.width * 0.5, inner.viewport.height * 0.5);
                match &key_ev.key {
                    Key::Escape => inner.begin_close(),
                    Key::Character(s) if s.as_ref() == "+" || s.as_ref() == "=" => {
                        inner.zoom_around(1.25, center);
                    }
                    Key::Character(s) if s.as_ref() == "-" => {
                        inner.zoom_around(0.8, center);
                    }
                    Key::Character(s) if s.as_ref() == "0" => inner.set_fit(),
                    Key::Character(s) if s.as_ref() == "1" => inner.set_actual_size(center),
                    Key::ArrowLeft => {
                        inner.pan.x += PAN_STEP_PX;
                        inner.velocity = Point::ZERO;
                        inner.clamp_pan();
                        inner.bump();
                    }
                    Key::ArrowRight => {
                        inner.pan.x -= PAN_STEP_PX;
                        inner.velocity = Point::ZERO;
                        inner.clamp_pan();
                        inner.bump();
                    }
                    Key::ArrowUp => {
                        inner.pan.y += PAN_STEP_PX;
                        inner.velocity = Point::ZERO;
                        inner.clamp_pan();
                        inner.bump();
                    }
                    Key::ArrowDown => {
                        inner.pan.y -= PAN_STEP_PX;
                        inner.velocity = Point::ZERO;
                        inner.clamp_pan();
                        inner.bump();
                    }
                    _ => return,
                }
                e.prevent_default();
                e.stop_propagation();
            })
            .child(viewer_leaf)
            .child(show(
                move || error.with(Option::is_some),
                |_| failure_note(),
            ))
            .child(close_button().on_click(move || close_inner.borrow_mut().begin_close()))
    })
}

fn close_button() -> Element {
    // White inside black, so it reads on the dark scrim and on a white picture.
    let ring = [
        Shadow::new(0.0, 0.0, 0.0, Color::hex(0xffffff)).spread(2.0),
        Shadow::new(0.0, 0.0, 0.0, Color::hex(0x000000)).spread(3.5),
    ];
    stack()
        .absolute()
        .top(12.0)
        .right(12.0)
        .size(36.0)
        .center()
        .rounded_full()
        .bg(Color::rgba8(20, 22, 28, 216))
        .hover(|s| s.bg(Color::rgba8(62, 66, 76, 240)))
        .active(|s| s.bg(Color::rgba8(92, 96, 108, 240)))
        .focus_visible(move |s| s.shadow(ring))
        .focusable(true)
        .role(Role::Button)
        .aria_label("Close")
        .cursor(CursorIcon::Pointer)
        // The press belongs to the button, not to the drag behind it.
        .on_pointer_down(|e: &mut Event| e.stop_propagation())
        .on_pointer_up(|e: &mut Event| e.stop_propagation())
        .child(
            svg_path("M5 5l10 10M15 5L5 15")
                .view_box(0.0, 0.0, 20.0, 20.0)
                .size(18.0)
                .stroke(1.75, Color::hex(0xffffff)),
        )
}

fn failure_note() -> Element {
    stack()
        .absolute()
        .inset(0.0)
        .center()
        .pointer_events(false)
        .child(
            text("Could not open the picture")
                .color(Color::hex(0xffffff))
                .font_size(15.0),
        )
}

type Delivery = (u64, ImageKey, Result<DecodedImage, SharedStr>);

/// Stops the decode that is running for the viewer, if any.
fn cancel(handle: &RefCell<Option<LoadHandle>>) {
    if let Some(handle) = handle.borrow_mut().take() {
        handle.cancel();
    }
}

/// Keeps the pixels of the viewer in step with its source while it is shown.
fn load_pictures(cx: Scope, inner: &Rc<RefCell<ViewerInner>>) {
    let media = use_media_context();
    let source = inner.borrow().source;
    let delivery: Signal<Option<Delivery>> = cx.signal(None);
    let generation = Rc::new(Cell::new(0u64));
    let handle: Rc<RefCell<Option<LoadHandle>>> = Rc::default();

    let running = Rc::clone(&handle);
    cx.on_cleanup(move || cancel(&running));

    let (current, running) = (Rc::clone(&generation), Rc::clone(&handle));
    let target = Rc::clone(inner);
    let cache = media.clone();
    cx.effect(move || {
        let Some(wanted) = source.get() else { return };
        cancel(&running);
        current.set(current.get() + 1);
        let Some(key) = wanted.cache_key(None) else {
            return;
        };
        if let Some(cached) = media.get_cached(&key) {
            target.borrow_mut().set_image(cached.image);
            return;
        }
        *running.borrow_mut() = Some(start_decode(&media, wanted, key, current.get(), delivery));
    });

    let target = Rc::clone(inner);
    cx.effect(move || {
        let Some((of, key, result)) = delivery.get() else {
            return;
        };
        if of != generation.get() {
            return;
        }
        handle.borrow_mut().take();
        match result {
            Ok(decoded) => {
                cache.insert_cached(key, decoded.clone());
                target.borrow_mut().set_image(decoded.image);
            }
            Err(message) => target.borrow_mut().set_error(message),
        }
    });
}

fn start_decode(
    media: &MediaContext,
    source: PictureSource,
    key: ImageKey,
    generation: u64,
    delivery: Signal<Option<Delivery>>,
) -> LoadHandle {
    let sender = delivery.sender();
    let done = move |result: Result<DecodedImage, mara_media::MediaError>| {
        let result = result.map_err(|error| SharedStr::from(error.to_string()));
        sender.set(Some((generation, key, result)));
    };
    // Full size: the viewer can zoom to one pixel per image pixel.
    let limits = DecodeLimits::default();
    match source {
        PictureSource::Path(path) => media.load_file(path, None, limits, done),
        PictureSource::Bytes(bytes) => media.load_bytes(Arc::clone(&bytes), None, limits, done),
        // An image needs no decoding and has no cache key, so it never gets here.
        PictureSource::Image(_) => media.load_bytes(Arc::from([]), None, limits, done),
    }
}
