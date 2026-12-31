//! Checkboxes, switches and radio groups.

mod look;
mod state;

pub use state::ToggleState;

use crate::part::{Part, part};
use crate::style::shared;
use crate::theme::use_theme;
use crate::watch::Watch;
use mara_reactive::{Reactive, Scope, Signal};
use mara_types::{CursorIcon, Key, SharedStr};
use mara_ui::{
    Align, Element, Event, FocusExt, FocusHandle, Interactive, IntoElement, Role, StyleParts,
    Styled, column, row, text,
};
use state::{On, RowPart, row_part};
use std::cell::RefCell;
use std::rc::Rc;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(bool)>>>>;
type Chosen = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;

fn notify(changed: &Changed, value: bool) {
    if let Some(run) = changed.borrow_mut().as_mut() {
        run(value);
    }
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
    box_view: Option<Part<ToggleState>>,
    row_view: Option<RowPart>,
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
        box_view: None,
        row_view: None,
    }
}

/// The watcher of a control with replaced parts, and the state they read.
fn watched(replaced: bool) -> Option<Watch> {
    replaced.then(Watch::new)
}

/// Puts the box or track, named after the label, into its row: the themed one
/// or the app's. The app's row goes inside `root`, which keeps the click.
fn fill_row(
    root: Element,
    control: Element,
    state: ToggleState,
    view: Option<&RowPart>,
) -> Element {
    let control = match &state.label {
        Some(name) if !name.is_empty() => control.aria_label(name.clone()),
        _ => control,
    };
    let root = match state.watch {
        Some(watch) => watch.pointer(root).child(watch.probe()),
        None => root,
    };
    match view {
        Some(view) => root.child(view(state, control)),
        None => root.child(control).child(state.label.map(text)),
    }
}

impl Checkbox {
    /// Replaces the box. The checkbox gives it its focus, name and state; show
    /// the keyboard focus yourself, from the state or with `focus_visible`.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Color, Styled, column};
    /// use mara_widgets::checkbox;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let done = cx.signal(false);
    /// let row = checkbox(done).label("Done").box_view(|state| {
    ///     column().size(16.0).border(2.0, Color::hex(0x888888)).bg_rx(move || {
    ///         if state.checked() { Color::hex(0x2b8a3e) } else { Color::TRANSPARENT }
    ///     })
    /// });
    /// # });
    /// ```
    pub fn box_view<E: IntoElement>(mut self, view: impl Fn(ToggleState) -> E + 'static) -> Self {
        self.box_view = Some(part(view));
        self
    }

    /// Replaces the row of box and label. The view gets the box, to be put
    /// anywhere inside what it returns, and builds the label itself. The row
    /// sits inside the checkbox's own element, which keeps the click.
    pub fn row_view<E: IntoElement>(
        mut self,
        view: impl Fn(ToggleState, Element) -> E + 'static,
    ) -> Self {
        self.row_view = Some(row_part(view));
        self
    }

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
            box_view,
            row_view,
        } = self;
        let theme = use_theme();
        let asked = mixed.clone();
        let mixed = mixed.unwrap_or_else(|| Rc::new(|| false));
        let state = ToggleState {
            on: On::Value(checked),
            mixed: asked,
            label,
            watch: watched(box_view.is_some() || row_view.is_some()),
        };
        let square = match &box_view {
            Some(view) => view(state.clone()),
            None => look::check_box(theme, checked, mixed.clone()),
        };
        let handle = Scope::current()
            .expect("checkbox requires an active scope")
            .focus_handle();
        let said = mixed.clone();
        let square = square
            .role(Role::Checkbox)
            .focusable(true)
            .focus_handle(handle)
            .aria_value_rx(move || {
                SharedStr::from(match (said(), checked.get()) {
                    (true, _) => "mixed",
                    (false, true) => "checked",
                    (false, false) => "unchecked",
                })
            });
        let square = match state.watch {
            Some(watch) => watch.keyboard(square),
            None => square,
        };
        let root = root.on_click_event(move |e| {
            // A click on the label focuses the box, as if it had been hit.
            e.focus(handle);
            let next = mixed() || !checked.get_untracked();
            checked.set(next);
            notify(&changed, next);
        });
        fill_row(root, square, state, row_view.as_ref())
    }
}

/// An on/off switch bound to a signal. Built by [`switch`].
pub struct Switch {
    root: Element,
    on: Signal<bool>,
    label: Option<SharedStr>,
    changed: Changed,
    track_view: Option<Part<ToggleState>>,
    thumb_view: Option<Part<ToggleState>>,
    row_view: Option<RowPart>,
}
delegate_to_root!(Switch);

/// A switch for settings that take effect at once.
pub fn switch(on: Signal<bool>) -> Switch {
    Switch {
        root: labelled_row(),
        on,
        label: None,
        changed: Changed::default(),
        track_view: None,
        thumb_view: None,
        row_view: None,
    }
}

impl Switch {
    /// Replaces the track. The switch puts the thumb into it, so it has to be
    /// a container, and gives it its focus, name and state.
    pub fn track_view<E: IntoElement>(mut self, view: impl Fn(ToggleState) -> E + 'static) -> Self {
        self.track_view = Some(part(view));
        self
    }

    /// Replaces the thumb, which places itself in the track from its state.
    pub fn thumb_view<E: IntoElement>(mut self, view: impl Fn(ToggleState) -> E + 'static) -> Self {
        self.thumb_view = Some(part(view));
        self
    }

    /// Replaces the row of track and label, as
    /// [`Checkbox::row_view`] does.
    pub fn row_view<E: IntoElement>(
        mut self,
        view: impl Fn(ToggleState, Element) -> E + 'static,
    ) -> Self {
        self.row_view = Some(row_part(view));
        self
    }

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
            track_view,
            thumb_view,
            row_view,
        } = self;
        let theme = use_theme();
        let replaced = track_view.is_some() || thumb_view.is_some() || row_view.is_some();
        let state = ToggleState {
            on: On::Value(on),
            mixed: None,
            label,
            watch: watched(replaced),
        };
        let thumb = match &thumb_view {
            Some(view) => view(state.clone()),
            None => look::thumb(theme, on),
        };
        let track = match &track_view {
            Some(view) => view(state.clone()),
            None => look::track(theme, on),
        };
        let handle = Scope::current()
            .expect("switch requires an active scope")
            .focus_handle();
        let track = track
            .role(Role::Switch)
            .focusable(true)
            .focus_handle(handle)
            .aria_value_rx(move || SharedStr::from(if on.get() { "on" } else { "off" }))
            .child(thumb);
        let track = match state.watch {
            Some(watch) => watch.keyboard(track),
            None => track,
        };
        let root = root.on_click_event(move |e| {
            e.focus(handle);
            let next = !on.get_untracked();
            on.set(next);
            notify(&changed, next);
        });
        fill_row(root, track, state, row_view.as_ref())
    }
}

/// Which item of `count` the keys move to from `current`. Arrows wrap around.
fn roving(key: &Key, current: usize, count: usize) -> Option<usize> {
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
    let next = roving(
        crate::style::reading_key(&key.key, event.is_rtl()),
        selected.get_untracked(),
        handles.len(),
    )?;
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
    box_view: Option<Part<ToggleState>>,
    row_view: Option<RowPart>,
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
        box_view: None,
        row_view: None,
    }
}

impl RadioGroup {
    /// Replaces the circle of every option. The group gives it its focus, name
    /// and state.
    pub fn box_view<E: IntoElement>(mut self, view: impl Fn(ToggleState) -> E + 'static) -> Self {
        self.box_view = Some(part(view));
        self
    }

    /// Replaces the row of circle and label of every option, as
    /// [`Checkbox::row_view`] does.
    pub fn row_view<E: IntoElement>(
        mut self,
        view: impl Fn(ToggleState, Element) -> E + 'static,
    ) -> Self {
        self.row_view = Some(row_part(view));
        self
    }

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
            box_view,
            row_view,
        } = self;
        let theme = use_theme();
        let replaced = box_view.is_some() || row_view.is_some();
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
            let state = ToggleState {
                on: On::Option(selected, index),
                mixed: None,
                label: Some(option),
                watch: watched(replaced),
            };
            let circle = match &box_view {
                Some(view) => view(state.clone()),
                None => look::circle(theme, selected, index),
            };
            let circle = circle
                .role(Role::Radio)
                .aria_value_rx(move || {
                    SharedStr::from(if is_on() { "selected" } else { "not selected" })
                })
                // Only one radio of a group is in the Tab order.
                .focusable_rx(move || {
                    let chosen = selected.get();
                    chosen == index || (chosen >= count && index == 0)
                })
                .focus_handle(*handle);
            let circle = match state.watch {
                Some(watch) => watch.keyboard(circle),
                None => circle,
            };
            let pick = choose.clone();
            let own = *handle;
            let line = labelled_row().on_click_event(move |e| {
                e.focus(own);
                if selected.get_untracked() != index {
                    selected.set(index);
                    pick(index);
                }
            });
            root = root.child(fill_row(line, circle, state, row_view.as_ref()));
        }
        root
    }
}
