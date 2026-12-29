//! Checkboxes, switches and radio groups.

use crate::icons;
use crate::style::{STATE_PROPS, focus_ring, glyph, motion, shared, token};
use crate::theme::{Theme, use_theme};
use mara_reactive::{Reactive, Scope, Signal};
use mara_types::{Color, CursorIcon, Key, SharedStr};
use mara_ui::{
    Align, Ease, Element, Event, FocusExt, FocusHandle, Interactive, IntoElement, Prop, Role,
    Shadow, StyleParts, Styled, Transition, column, row, stack, text,
};
use std::cell::RefCell;
use std::rc::Rc;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(bool)>>>>;
type Chosen = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;

fn notify(changed: &Changed, value: bool) {
    if let Some(run) = changed.borrow_mut().as_mut() {
        run(value);
    }
}

/// A check or dash that fades and grows in. It stays mounted, so a box that
/// starts checked does not animate when the view appears.
fn mark(theme: Signal<Theme>, icon: &str, shown: impl Fn() -> bool + 'static) -> Element {
    let shown = Rc::new(shown);
    let also = shown.clone();
    glyph(icon, 14.0)
        .transition(motion(theme, [Prop::Opacity, Prop::Transform]))
        .opacity_rx(move || if shown() { 1.0 } else { 0.0 })
        .scale_rx(move || if also() { 1.0 } else { 0.6 })
}

/// The clickable row holding a control and its label. The control takes the
/// focus, so that the ring surrounds it alone; its keyboard clicks bubble here.
fn labelled_row() -> Element {
    row()
        // At least 24 px tall for an easy hit target while keeping glyphs compact.
        .min_height(24.0)
        .gap(8.0)
        .align(Align::Center)
        .focusable(false)
        .cursor(CursorIcon::Pointer)
        .disabled_style(|s| s.opacity(0.45).cursor(CursorIcon::Default))
}

macro_rules! delegate_to_root {
    ($type:ident) => {
        impl Styled for $type {
            fn style_parts(&mut self) -> &mut StyleParts {
                self.root.style_parts()
            }
        }

        impl Interactive for $type {
            fn element_mut(&mut self) -> &mut Element {
                self.root.element_mut()
            }
        }

        impl std::fmt::Debug for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($type)).finish_non_exhaustive()
            }
        }
    };
}

/// A checkbox bound to a signal. Built by [`checkbox`].
pub struct Checkbox {
    root: Element,
    checked: Signal<bool>,
    mixed: Option<Rc<dyn Fn() -> bool>>,
    label: Option<SharedStr>,
    changed: Changed,
}
delegate_to_root!(Checkbox);

/// A checkbox that shows and sets `checked`.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::checkbox;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let done = cx.signal(false);
/// let row = checkbox(done).label("Done").on_change(|on| println!("{on}"));
/// # });
/// ```
pub fn checkbox(checked: Signal<bool>) -> Checkbox {
    Checkbox {
        root: labelled_row(),
        checked,
        mixed: None,
        label: None,
        changed: Changed::default(),
    }
}

impl Checkbox {
    pub fn label(mut self, label: impl Into<SharedStr>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// While true the box shows a dash, as a "select all" box does when only
    /// some items are selected. Clicking it checks it.
    pub fn mixed(mut self, mixed: impl Reactive<bool>) -> Self {
        self.mixed = Some(shared(mixed));
        self
    }

    /// Runs after the user changed the value.
    pub fn on_change<R>(self, mut run: impl FnMut(bool) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

impl IntoElement for Checkbox {
    fn into_element(self) -> Element {
        let Checkbox {
            root,
            checked,
            mixed,
            label,
            changed,
        } = self;
        let theme = use_theme();
        let mixed = mixed.unwrap_or_else(|| Rc::new(|| false));
        let (m1, m2, m3, m4, m5, m6) = (
            mixed.clone(),
            mixed.clone(),
            mixed.clone(),
            mixed.clone(),
            mixed.clone(),
            mixed.clone(),
        );
        let on = move || m1() || checked.get();
        let on2 = move || m2() || checked.get();
        let on3 = move || m5() || checked.get();
        let square = stack()
            .size(16.0)
            .shrink(0.0)
            .center()
            .radius_rx(token(theme, |t| t.radius.sm + 1.0))
            .border_width(1.0)
            .role(Role::Checkbox)
            .focusable(true)
            .aria_value_rx(move || {
                SharedStr::from(match (m3(), checked.get()) {
                    (true, _) => "mixed",
                    (false, true) => "checked",
                    (false, false) => "unchecked",
                })
            })
            .bg_rx(move || {
                let on = on();
                theme.with(|t| {
                    if on {
                        t.colors.accent
                    } else {
                        t.colors.surface
                    }
                })
            })
            .border_color_rx(move || {
                let on = on2();
                theme.with(|t| {
                    if on {
                        t.colors.accent
                    } else {
                        t.colors.border_control
                    }
                })
            })
            .shadow_rx(move || {
                let on = on3();
                theme.with(|t| {
                    let color = if on {
                        Color::TRANSPARENT
                    } else {
                        t.colors.shadow
                    };
                    Shadow::new(0.0, 1.0, 1.0, color)
                })
            })
            .color_rx(token(theme, |t| t.colors.on_accent))
            .transition(motion(theme, STATE_PROPS))
            .hover(move |s| s.border_color_rx(token(theme, |t| t.colors.accent)))
            .child(mark(theme, icons::CHECK, move || !m4() && checked.get()))
            .child(mark(theme, icons::MINUS, move || m6()));
        let handle = Scope::current()
            .expect("checkbox requires an active scope")
            .focus_handle();
        let square = focus_ring(square.focus_handle(handle), theme);
        let name = label.clone().unwrap_or_default();
        root.on_click_event(move |e| {
            // A click on the label focuses the box, as if it had been hit.
            e.focus(handle);
            let next = mixed() || !checked.get_untracked();
            checked.set(next);
            notify(&changed, next);
        })
        .child(if name.is_empty() {
            square
        } else {
            square.aria_label(name)
        })
        .child(label.map(text))
    }
}

/// An on/off switch bound to a signal. Built by [`switch`].
pub struct Switch {
    root: Element,
    on: Signal<bool>,
    label: Option<SharedStr>,
    changed: Changed,
}
delegate_to_root!(Switch);

/// A switch for settings that take effect at once.
pub fn switch(on: Signal<bool>) -> Switch {
    Switch {
        root: labelled_row(),
        on,
        label: None,
        changed: Changed::default(),
    }
}

impl Switch {
    pub fn label(mut self, label: impl Into<SharedStr>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Runs after the user changed the value.
    pub fn on_change<R>(self, mut run: impl FnMut(bool) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

impl IntoElement for Switch {
    fn into_element(self) -> Element {
        let Switch {
            root,
            on,
            label,
            changed,
        } = self;
        let theme = use_theme();
        let knob = column()
            .absolute()
            .top(2.0)
            .size(14.0)
            .rounded_full()
            .left_rx(move || if on.get() { 16.0 } else { 2.0 })
            .transition(Transition::new(
                [Prop::Inset],
                theme.with_untracked(|t| t.motion.normal),
                Ease::OUT,
            ))
            .bg_rx(token(theme, |t| t.colors.knob))
            .shadow(Shadow::new(0.0, 1.0, 2.5, Color::rgba8(0, 0, 0, 70)));
        let track = column()
            .width(32.0)
            .height(18.0)
            .shrink(0.0)
            .rounded_full()
            .role(Role::Switch)
            .focusable(true)
            .transition(motion(theme, STATE_PROPS))
            .aria_value_rx(move || SharedStr::from(if on.get() { "on" } else { "off" }))
            .bg_rx(move || {
                let on = on.get();
                theme.with(|t| {
                    if on {
                        t.colors.accent
                    } else {
                        t.colors.border_control
                    }
                })
            })
            .child(knob);
        let handle = Scope::current()
            .expect("switch requires an active scope")
            .focus_handle();
        let track = focus_ring(track.focus_handle(handle), theme);
        let name = label.clone().unwrap_or_default();
        root.on_click_event(move |e| {
            e.focus(handle);
            let next = !on.get_untracked();
            on.set(next);
            notify(&changed, next);
        })
        .child(if name.is_empty() {
            track
        } else {
            track.aria_label(name)
        })
        .child(label.map(text))
    }
}

/// Which item of `count` the keys move to from `current`. Arrows wrap around.
pub(crate) fn roving(key: &Key, current: usize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let current = current.min(count - 1);
    match key {
        Key::ArrowRight | Key::ArrowDown => Some((current + 1) % count),
        Key::ArrowLeft | Key::ArrowUp => Some((current + count - 1) % count),
        Key::Home => Some(0),
        Key::End => Some(count - 1),
        _ => None,
    }
}

/// Arrow key selection shared by radio groups, tab bars and segmented
/// controls: one item is in the Tab order, and focus follows the selection.
pub(crate) fn arrow_select(
    event: &mut Event,
    selected: Signal<usize>,
    handles: &[FocusHandle],
) -> Option<usize> {
    let key = event.key()?;
    if key.modifiers.control || key.modifiers.alt || key.modifiers.super_key {
        return None;
    }
    let next = roving(&key.key, selected.get_untracked(), handles.len())?;
    event.prevent_default();
    event.stop_propagation();
    selected.set(next);
    if let Some(handle) = handles.get(next) {
        event.focus(*handle);
    }
    Some(next)
}

/// A column of mutually exclusive choices. Built by [`radio_group`].
pub struct RadioGroup {
    root: Element,
    selected: Signal<usize>,
    options: Vec<SharedStr>,
    changed: Chosen,
}
delegate_to_root!(RadioGroup);

/// Radio buttons for the given options; `selected` is the chosen index.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::radio_group;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let plan = cx.signal(0);
/// let choices = radio_group(plan, ["Free", "Team", "Business"]);
/// # });
/// ```
pub fn radio_group<S: Into<SharedStr>>(
    selected: Signal<usize>,
    options: impl IntoIterator<Item = S>,
) -> RadioGroup {
    RadioGroup {
        root: column().gap(6.0).align(Align::Start).role(Role::RadioGroup),
        selected,
        options: options.into_iter().map(Into::into).collect(),
        changed: Rc::default(),
    }
}

impl RadioGroup {
    /// Runs after the user chose another option.
    pub fn on_change<R>(self, mut run: impl FnMut(usize) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

impl IntoElement for RadioGroup {
    fn into_element(self) -> Element {
        let RadioGroup {
            root,
            selected,
            options,
            changed,
        } = self;
        let theme = use_theme();
        let count = options.len();
        let cx = Scope::current().expect("radio_group requires an active scope");
        let handles: Vec<FocusHandle> = (0..count).map(|_| cx.focus_handle()).collect();
        let report = changed.clone();
        let choose = move |index: usize| {
            if let Some(run) = report.borrow_mut().as_mut() {
                run(index);
            }
        };
        let (keys, picked) = (handles.clone(), choose.clone());
        let mut root = root.on_key_down(move |e| {
            let before = selected.get_untracked();
            if let Some(next) = arrow_select(e, selected, &keys)
                && next != before
            {
                picked(next);
            }
        });
        for (index, (option, handle)) in options.into_iter().zip(&handles).enumerate() {
            let is_on = move || selected.get() == index;
            let circle = column()
                .size(16.0)
                .shrink(0.0)
                .rounded_full()
                .role(Role::Radio)
                .aria_label(option.clone())
                .aria_value_rx(move || {
                    SharedStr::from(if is_on() { "selected" } else { "not selected" })
                })
                // Only one radio of a group is in the Tab order.
                .focusable_rx(move || {
                    let chosen = selected.get();
                    chosen == index || (chosen >= count && index == 0)
                })
                .focus_handle(*handle)
                .transition(motion(theme, STATE_PROPS))
                // A thick accent border leaves the white dot in the middle.
                .border_width_rx(move || if is_on() { 5.0 } else { 1.0 })
                .bg_rx(move || {
                    let on = is_on();
                    theme.with(|t| {
                        if on {
                            t.colors.on_accent
                        } else {
                            t.colors.surface
                        }
                    })
                })
                .border_color_rx(move || {
                    let on = is_on();
                    theme.with(|t| {
                        if on {
                            t.colors.accent
                        } else {
                            t.colors.border_control
                        }
                    })
                })
                .shadow_rx(move || {
                    let on = is_on();
                    theme.with(|t| {
                        let color = if on {
                            Color::TRANSPARENT
                        } else {
                            t.colors.shadow
                        };
                        Shadow::new(0.0, 1.0, 1.0, color)
                    })
                });
            let pick = choose.clone();
            let own = *handle;
            root = root.child(
                labelled_row()
                    .on_click_event(move |e| {
                        e.focus(own);
                        if selected.get_untracked() != index {
                            selected.set(index);
                            pick(index);
                        }
                    })
                    .child(focus_ring(circle, theme))
                    .child(text(option)),
            );
        }
        root
    }
}
