//! The elements of a reorder: the rows, the list around them, the marker and
//! what follows the pointer, and the events that drive them.

use super::{Mode, Press, Reorder, SLOP, TOUCH_SLOP};
use crate::style::token;
use crate::surface::floating;
use mara_reactive::Scope;
use mara_types::{Color, CursorIcon, Key, Point, PointerButton, PointerType};
use mara_ui::{
    BoundsRef, Element, Event, FocusHandle, Interactive, Styled, column, dynamic, focus, show,
    stack,
};
use std::hash::Hash;

impl<K: Clone + Eq + Hash + 'static> Reorder<K> {
    pub(super) fn row_element(
        &self,
        cx: Scope,
        key: K,
        row: Element,
        bounds: &BoundsRef,
        own: FocusHandle,
    ) -> Element {
        let refocus = self.0.refocus;
        let wanted = key.clone();
        cx.effect(move || {
            if refocus.with(|k| k.as_ref() == Some(&wanted)) {
                refocus.set(None);
                focus(own);
            }
        });
        let lifted = self.0.lifted;
        let faded = key.clone();
        let this = self.clone();
        column()
            .focus_handle(own)
            .opacity_rx(move || {
                let away = lifted.with(|l| l.as_ref().is_some_and(|l| l.key == faded));
                if away { 0.4 } else { 1.0 }
            })
            // Before the row sees it: Space would click the row.
            .on_key_down_capture(move |e: &mut Event| this.row_key(e, &key))
            .child(row.bounds_into(bounds))
    }

    fn row_key(&self, e: &mut Event, key: &K) {
        let Some(k) = e.key() else { return };
        if !(self.0.can_drag.borrow())(key) || self.0.mode.get().is_some() {
            return;
        }
        let m = k.modifiers;
        match k.key {
            Key::Space if m.control && m.shift && !m.alt => {
                if self.lift(key, Point::ZERO, Mode::Keyboard) {
                    e.focus(self.0.keys);
                    e.prevent_default();
                    e.stop_propagation();
                }
            }
            Key::ArrowUp | Key::ArrowDown if m.control && m.alt => {
                self.step_row(key, k.key == Key::ArrowDown);
                e.prevent_default();
                e.stop_propagation();
            }
            _ => {}
        }
    }

    /// The list with its marker and preview. `list` is the scrolling element
    /// with the rows, usually a `virtual_list`; give both the size you want it
    /// to have, such as `grow(1.0)` and `min_height(0.0)`.
    pub fn area(&self, list: Element) -> Element {
        let cursor = self.0.lifted;
        let (down, moved, up, long, key, cancel, leave, blur) = (
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
        );
        column()
            .bounds_into(&self.0.area)
            .focusable(true)
            .tab_stop(false)
            .focus_handle(self.0.keys)
            .cursor_rx(move || {
                if cursor.with(Option::is_some) {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Default
                }
            })
            .on_pointer_down(move |e: &mut Event| down.pressed(e))
            .on_pointer_move(move |e: &mut Event| moved.moved(e))
            .on_pointer_up(move |e: &mut Event| up.released(e))
            .on_pointer_cancel(move |_| cancel.end())
            // A release out here must not leave a press waiting for a move.
            .on_pointer_leave(move |_| {
                leave.0.press.borrow_mut().take();
            })
            .on_long_press(move |e: &mut Event| long.held(e))
            .on_key_down(move |e: &mut Event| key.area_key(e))
            .on_blur(move || {
                if blur.0.mode.get() == Some(Mode::Keyboard) {
                    blur.end();
                }
            })
            .child(list.scroll_handle(self.0.scroll))
            .child(self.marker())
            .child(self.ghost())
    }

    fn pressed(&self, e: &mut Event) {
        let mouse = e.pointer_type() == PointerType::Mouse;
        if !mouse || e.button() != Some(PointerButton::Primary) || self.0.mode.get().is_some() {
            return;
        }
        let at = e.position();
        *self.0.press.borrow_mut() = self.draggable_at(at).map(|(key, _)| Press { at, key });
    }

    fn moved(&self, e: &mut Event) {
        let at = e.position();
        match self.0.mode.get() {
            None => {
                let started = {
                    let press = self.0.press.borrow();
                    press.as_ref().and_then(|p| {
                        let far = (at.x - p.at.x).hypot(at.y - p.at.y) > SLOP;
                        far.then(|| (p.key.clone(), p.at))
                    })
                };
                if let Some((key, from)) = started {
                    self.0.press.borrow_mut().take();
                    if self.lift(&key, from, Mode::Mouse) {
                        e.capture_pointer();
                        self.0.pointer.set(at);
                        self.follow(at);
                        e.stop_propagation();
                    }
                }
            }
            Some(Mode::Keyboard) => {}
            Some(mode) => {
                let from = self.0.pointer.get_untracked();
                if let Mode::Touch { moved: false } = mode {
                    if (at.x - from.x).hypot(at.y - from.y) <= TOUCH_SLOP {
                        return;
                    }
                    self.0.mode.set(Some(Mode::Touch { moved: true }));
                }
                self.0.pointer.set(at);
                self.follow(at);
                e.stop_propagation();
            }
        }
    }

    fn released(&self, e: &mut Event) {
        self.0.press.borrow_mut().take();
        match self.0.mode.get() {
            Some(Mode::Mouse | Mode::Touch { moved: true }) => {
                self.drop_here();
                e.stop_propagation();
            }
            // Held and let go: what a held finger does elsewhere.
            Some(Mode::Touch { moved: false }) => {
                self.end();
                e.open_context_menu();
                e.stop_propagation();
            }
            Some(Mode::Keyboard) | None => {}
        }
    }

    fn held(&self, e: &mut Event) {
        let at = e.position();
        match self.draggable_at(at) {
            Some((key, _)) if self.lift(&key, at, Mode::Touch { moved: false }) => {
                // The marker waits for the finger to move.
                self.set_mark(None);
                e.capture_pointer();
                e.stop_propagation();
            }
            _ => e.open_context_menu(),
        }
    }

    fn area_key(&self, e: &mut Event) {
        let Some(k) = e.key() else { return };
        let Some(mode) = self.0.mode.get() else {
            return;
        };
        let keyboard = mode == Mode::Keyboard;
        let key = self.lifted_key();
        match k.key {
            Key::Escape => {
                self.end();
                if keyboard {
                    self.give_back(e, key);
                }
            }
            Key::ArrowUp | Key::ArrowDown if keyboard => self.step_mark(k.key == Key::ArrowDown),
            Key::Enter | Key::Space if keyboard => {
                self.drop_here();
                self.give_back(e, key);
            }
            Key::Tab if keyboard => {
                self.end();
                return;
            }
            _ => return,
        }
        e.prevent_default();
        e.stop_propagation();
    }

    /// Hands the keyboard back to the row that was carried: at once if it is
    /// mounted, else when the list next builds it.
    fn give_back(&self, e: &mut Event, key: Option<K>) {
        let Some(key) = key else { return };
        let mounted = self
            .0
            .rows
            .borrow()
            .iter()
            .find_map(|r| (r.key == key && r.bounds.get().is_some()).then_some(r.focus));
        match mounted {
            Some(handle) => e.focus(handle),
            None => {
                self.0.refocus.set(Some(key));
            }
        }
    }

    /// The line where the row would land, with a dot at its start.
    fn marker(&self) -> Element {
        let mark = self.0.mark;
        let area = self.0.area.clone();
        let theme = self.0.theme;
        show(
            move || mark.with(Option::is_some),
            move |_| {
                let area = area.clone();
                let place = move || {
                    let (x, y) = mark.with(|m| m.as_ref().map_or((0.0, 0.0), |m| (m.x, m.y)));
                    let origin = area.get().map_or((0.0, 0.0), |a| (a.x, a.y));
                    (x - origin.0, y - origin.1 - 1.0)
                };
                stack()
                    .absolute()
                    .left(0.0)
                    .top(0.0)
                    .height(2.0)
                    .radius(1.0)
                    // Below the preview, whose card is small and beside it.
                    .z_index(100)
                    .pointer_events(false)
                    .width_rx(move || mark.with(|m| m.as_ref().map_or(0.0, |m| m.width)))
                    .translate_rx(place)
                    .bg_rx(token(theme, |t| t.colors.accent))
                    .child(
                        stack()
                            .absolute()
                            .start(-3.0)
                            .top(-3.0)
                            .size(8.0)
                            .rounded_full()
                            .border(2.0, Color::TRANSPARENT)
                            .border_color_rx(token(theme, |t| t.colors.accent))
                            .bg_rx(token(theme, |t| t.colors.surface)),
                    )
            },
        )
    }

    /// The card that travels with the row.
    fn ghost(&self) -> Element {
        let lifted = self.0.lifted;
        let pointer = self.0.pointer;
        let area = self.0.area.clone();
        let theme = self.0.theme;
        let this = self.clone();
        dynamic(move |cx| {
            let Some(row) = lifted.with(Clone::clone) else {
                return stack().absolute();
            };
            let area = area.clone();
            let mode = this.0.mode.get();
            let mark = this.0.mark;
            let height = row.size.1;
            let place = move |rtl: bool| {
                let area = area.get().unwrap_or(mara_types::Rect::ZERO);
                let origin_x = if rtl { area.right() } else { area.x };
                let direction = if rtl { -1.0 } else { 1.0 };
                // Beside what is pointed at, so neither it nor the marker is
                // covered; above a finger, which hides what is under it.
                let at = match mode {
                    Some(Mode::Keyboard) => {
                        let (x, y) = mark.with(|m| {
                            m.as_ref().map_or((0.0, 0.0), |m| {
                                let x = if rtl { m.x + m.width } else { m.x };
                                (x, m.y)
                            })
                        });
                        Point::new(x + direction * 24.0, y + 6.0)
                    }
                    Some(Mode::Touch { .. }) => {
                        let at = pointer.get();
                        Point::new(at.x + direction * 12.0, at.y - height - 28.0)
                    }
                    _ => {
                        let at = pointer.get();
                        Point::new(at.x + direction * 14.0, at.y + 8.0)
                    }
                };
                (at.x - origin_x, at.y - area.y)
            };
            let place_rtl = place.clone();
            column()
                .absolute()
                .start(0.0)
                .top(0.0)
                .max_width(row.size.0)
                .z_index(101)
                .pointer_events(false)
                .radius_rx(token(theme, |t| t.radius.md))
                .border_width(1.0)
                .border_color_rx(token(theme, |t| t.colors.border))
                .bg_rx(token(theme, |t| t.colors.raised))
                .shadow_rx(token(theme, floating))
                .translate_rx(move || place(false))
                .in_rtl(|s| s.translate_rx(move || place_rtl(true)))
                .child((row.preview)(cx))
        })
    }
}
