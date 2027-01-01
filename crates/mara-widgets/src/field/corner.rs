//! The corner that drags a text area to another size.

use super::model::Field;
use crate::style::token;
use crate::theme::Theme;
use mara_reactive::{Signal, signal};
use mara_types::{CursorIcon, Key, Point, PointerButton, Size};
use mara_ui::{Element, Event, Interactive, Role, Styled, TouchAction, canvas};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How the corner of a [`text_area`](crate::text_area) can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaResize {
    /// Up and down, as fits a form.
    Height,
    /// Sideways, keeping the height fitted to the text.
    Width,
    /// Sideways and up or down.
    Both,
}

impl AreaResize {
    fn width(self) -> bool {
        self != Self::Height
    }

    pub(super) fn height(self) -> bool {
        self != Self::Width
    }
}

const SIDE: f32 = 16.0;
/// How far an arrow key moves, and with Shift.
const STEP: f32 = 10.0;
const PAGE: f32 = 50.0;

/// Where a drag began.
#[derive(Clone, Copy)]
struct Start {
    pointer: Point,
    size: Size,
    min_height: f32,
    moved: bool,
}

/// `root` in the size it was dragged to, with its corner.
pub(super) fn add(
    root: Element,
    way: AreaResize,
    field: &Rc<RefCell<Field>>,
    min_text_height: Option<Rc<Cell<f32>>>,
    theme: Signal<Theme>,
) -> Element {
    // Nothing until it is dragged: then it no longer grows with its text.
    let size = signal(None::<Size>);
    let now = Rc::new(Cell::new(Size::ZERO));
    let start = Rc::new(Cell::new(None::<Start>));

    let side = move |used: bool, of: fn(Size) -> f32| move || size.get().filter(|_| used).map(of);
    let field = field.clone();
    let least = move |size: Size| {
        min_text_height.as_ref().map_or(0.0, |height| {
            let viewport = field.borrow().view.height;
            (size.height - viewport).max(0.0) + height.get()
        })
    };
    let resize = move |from: Size, min_height: f32, by: Point| {
        size.set(Some(Size::new(
            (from.width + by.x).max(0.0),
            (from.height + by.y).max(min_height),
        )));
    };
    let by_key = resize;
    let pointer_least = least.clone();

    let (seen, seen_key) = (now.clone(), now.clone());
    let (down, up, cancel) = (start.clone(), start.clone(), start.clone());
    let along = |e: &Event| {
        let at = e.position();
        Point::new(if e.is_rtl() { -at.x } else { at.x }, at.y)
    };
    let (pressed, keyed) = (now.clone(), now);
    let corner = grip(theme)
        .absolute()
        .bottom(0.0)
        .end(0.0)
        .size(SIDE)
        .cursor(cursor(way, false))
        .in_rtl(move |s| s.cursor(cursor(way, true)))
        .touch_action(TouchAction::None)
        .role(Role::Separator)
        .focusable(true)
        .aria_label("Resize text area")
        .on_pointer_down(move |e| {
            if e.button() != Some(PointerButton::Primary) {
                return;
            }
            e.capture_pointer();
            // The text keeps the keyboard and its caret.
            e.stop_propagation();
            e.prevent_default();
            down.set(Some(Start {
                pointer: along(e),
                size: pressed.get(),
                min_height: pointer_least(pressed.get()),
                moved: false,
            }));
        })
        .on_pointer_move(move |e| {
            if let Some(mut began) = start.get() {
                let at = along(e);
                let by = Point::new(at.x - began.pointer.x, at.y - began.pointer.y);
                if began.moved || (way.width() && by.x != 0.0) || (way.height() && by.y != 0.0) {
                    began.moved = true;
                    start.set(Some(began));
                    resize(began.size, began.min_height, by);
                }
            }
        })
        .on_pointer_up(move |e| {
            if e.button() == Some(PointerButton::Primary) {
                up.set(None);
            }
        })
        .on_pointer_cancel(move |_| cancel.set(None))
        .on_double_click(move || size.set(None))
        .on_key_down(move |e| {
            let Some(key) = e.key().cloned() else {
                return;
            };
            let m = key.modifiers;
            if matches!(key.key, Key::Tab | Key::Escape) {
                return;
            }
            e.stop_propagation();
            if m.control || m.alt || m.super_key {
                return;
            }
            let step = if m.shift { PAGE } else { STEP };
            let by = match crate::style::reading_key(&key.key, e.is_rtl()) {
                Key::ArrowDown if way.height() => Point::new(0.0, step),
                Key::ArrowUp if way.height() => Point::new(0.0, -step),
                Key::ArrowRight if way.width() => Point::new(step, 0.0),
                Key::ArrowLeft if way.width() => Point::new(-step, 0.0),
                _ => return,
            };
            e.prevent_default();
            let size = keyed.get();
            by_key(size, least(size), by);
        })
        .on_ime(|e| e.stop_propagation())
        .on_paste(|e| e.stop_propagation());
    root.dragged_size_rx(
        side(way.width(), |s| s.width),
        side(way.height(), |s| s.height),
    )
    .on_pointer_down_capture(move |e| seen.set(e.size()))
    .on_key_down_capture(move |e| seen_key.set(e.size()))
    .child(corner)
}

fn cursor(way: AreaResize, rtl: bool) -> CursorIcon {
    match way {
        AreaResize::Height => CursorIcon::NsResize,
        AreaResize::Width => CursorIcon::EwResize,
        AreaResize::Both if rtl => CursorIcon::NeswResize,
        AreaResize::Both => CursorIcon::NwseResize,
    }
}

/// Two short lines across the corner, in the accent color while it has the keyboard.
fn grip(theme: Signal<Theme>) -> Element {
    canvas(move |p, _| {
        let style = p.text_style();
        let color = style.color;
        let rtl = style.direction.is_rtl();
        let point = |x, y| Point::new(if rtl { SIDE - x } else { x }, y);
        let far = SIDE - 3.5;
        for near in [far - 4.0, far - 8.5] {
            p.line(point(near, far), point(far, near), 1.5, color);
        }
    })
    .color_rx(token(theme, |t| t.colors.text_muted))
    .hover(move |s| s.color_rx(token(theme, |t| t.colors.text)))
    .active(move |s| s.color_rx(token(theme, |t| t.colors.accent)))
    .focus_visible(move |s| s.color_rx(token(theme, |t| t.colors.accent_text)))
    .disabled_style(|s| s.cursor(CursorIcon::Default))
}
