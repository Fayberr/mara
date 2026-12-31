//! A field for a number: typed, stepped with keys, buttons and the wheel, or
//! dragged.

mod value;
mod view;

use crate::field::{edit_on, framed};
use crate::part::{Part, part};
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal, effect, memo, signal, untrack};
use mara_types::{CursorIcon, Key, PointerButton, SharedStr};
use mara_ui::{
    AccessDetail, Element, Interactive, IntoElement, Role, StyleParts, Styled, column, row, text,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use value::{MAX_PRECISION, Rules, Typed, digits_of};

/// A wheel notch, and how far a touchpad has to move for one step.
const NOTCH: f32 = 48.0;
/// How far a drag moves for one step.
const DRAG_STEP: f32 = 4.0;

/// Where the step buttons are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Steppers {
    /// Both after the value.
    #[default]
    End,
    /// One on each side of the value.
    Sides,
    /// None.
    Hidden,
}

/// The state of a number field, for the view of its box. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct NumberState {
    focused: Signal<bool>,
    invalid: Signal<bool>,
}

impl NumberState {
    /// For controls built of number fields, which hand the state on.
    pub(crate) fn focused_signal(&self) -> Signal<bool> {
        self.focused
    }

    pub(crate) fn invalid_signal(&self) -> Signal<bool> {
        self.invalid
    }

    pub fn focused(&self) -> bool {
        self.focused.get()
    }

    /// Whether what is typed is not a number.
    pub fn invalid(&self) -> bool {
        self.invalid.get()
    }
}

/// The state of one step button, for its view.
#[derive(Clone)]
pub struct StepButton {
    increases: bool,
    enabled: Rc<dyn Fn() -> bool>,
}

impl std::fmt::Debug for StepButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StepButton")
            .field("increases", &self.increases)
            .finish_non_exhaustive()
    }
}

impl StepButton {
    /// True for the button that adds.
    pub fn increases(&self) -> bool {
        self.increases
    }

    /// False at the limit the button steps toward. Reactive.
    pub fn enabled(&self) -> bool {
        (self.enabled)()
    }
}

type Changed = Rc<RefCell<Option<Box<dyn FnMut(f64)>>>>;

/// A number field. Built by [`number_field`].
///
/// The value changes only when an entry is finished: by Enter, by leaving the
/// field or by a step. Text that is no number gives the old value back, a
/// number outside the limits becomes the limit, and Escape takes back what was
/// typed. Comma and point are both read as the decimal mark.
///
/// Up and Down step (ten steps with Shift or Page Up and Down), and so does the
/// wheel while the field has the focus.
pub struct NumberField {
    root: Element,
    value: Signal<f64>,
    min: f64,
    max: f64,
    step: f64,
    precision: Option<u32>,
    mark: char,
    unit: SharedStr,
    prefix: Option<Element>,
    scrub: bool,
    steppers: Steppers,
    button_view: Option<Part<StepButton>>,
    unit_view: Option<Part<SharedStr>>,
    custom_frame: bool,
    state: NumberState,
    changed: Changed,
}

impl std::fmt::Debug for NumberField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NumberField")
            .field("min", &self.min)
            .field("max", &self.max)
            .field("step", &self.step)
            .finish_non_exhaustive()
    }
}

/// A field showing and editing `value`.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::number_field;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let width = cx.signal(240.0);
/// let field = number_field(width).range(0.0, 1000.0).step(10.0).unit("px");
/// # });
/// ```
pub fn number_field(value: Signal<f64>) -> NumberField {
    let theme = use_theme();
    NumberField {
        root: view::frame(theme),
        value,
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        step: 1.0,
        precision: None,
        mark: '.',
        unit: SharedStr::default(),
        prefix: None,
        scrub: false,
        steppers: Steppers::End,
        button_view: None,
        unit_view: None,
        custom_frame: false,
        state: NumberState {
            focused: signal(false),
            invalid: signal(false),
        },
        changed: Changed::default(),
    }
}

impl NumberField {
    /// The smallest and largest value.
    pub fn range(self, min: f64, max: f64) -> Self {
        self.min(min).max(max)
    }

    pub fn min(mut self, min: f64) -> Self {
        if !min.is_nan() {
            self.min = min;
        }
        self
    }

    pub fn max(mut self, max: f64) -> Self {
        if !max.is_nan() {
            self.max = max;
        }
        self
    }

    /// How much a key, button or notch adds, 1 by default.
    pub fn step(mut self, step: f64) -> Self {
        if step.is_finite() && step > 0.0 {
            self.step = step;
        }
        self
    }

    /// Digits after the decimal mark, at most 12. By default as many as the
    /// step has.
    pub fn precision(mut self, digits: u32) -> Self {
        self.precision = Some(digits.min(MAX_PRECISION));
        self
    }

    /// The decimal mark to write, `'.'` or `','`. Both are read either way.
    pub fn decimal_mark(mut self, mark: char) -> Self {
        if matches!(mark, '.' | ',') {
            self.mark = mark;
        }
        self
    }

    /// Shown after the value, and accepted when typed along.
    pub fn unit(mut self, unit: impl Into<SharedStr>) -> Self {
        self.unit = unit.into();
        self
    }

    /// Something before the value, such as a short name or an icon.
    pub fn prefix(mut self, element: impl IntoElement) -> Self {
        self.prefix = Some(element.into_element());
        self
    }

    /// Lets the value be dragged sideways by the prefix, or by the unit if
    /// there is no prefix.
    pub fn scrub(mut self) -> Self {
        self.scrub = true;
        self
    }

    /// Where the step buttons are.
    pub fn steppers(mut self, steppers: Steppers) -> Self {
        self.steppers = steppers;
        self
    }

    /// Replaces both step buttons. The field gives them their clicks, names and
    /// disabled state; they take no focus, the keys step instead.
    pub fn button_view<E: IntoElement>(mut self, view: impl Fn(StepButton) -> E + 'static) -> Self {
        self.button_view = Some(part(view));
        self
    }

    /// Replaces the element showing the unit.
    pub fn unit_view<E: IntoElement>(mut self, view: impl Fn(SharedStr) -> E + 'static) -> Self {
        self.unit_view = Some(part(view));
        self
    }

    /// Replaces the box. The field gives your element the focus, the keys and
    /// the text, and puts prefix, text, unit and buttons into it, so it has to
    /// be a container, usually a row. Set styles for it after this call.
    pub fn frame_view<E: IntoElement>(mut self, view: impl FnOnce(NumberState) -> E) -> Self {
        self.root = view(self.state).into_element();
        self.custom_frame = true;
        self
    }

    /// Runs when the user changed the value.
    pub fn on_change<R>(self, mut run: impl FnMut(f64) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

impl Styled for NumberField {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for NumberField {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

/// What the handlers of one field share.
struct Entry {
    value: Signal<f64>,
    text: Signal<String>,
    rules: Rules,
    step: f64,
    changed: Changed,
}

impl Entry {
    /// Whether the text says something else than the value.
    fn edited(&self) -> bool {
        let shown = self.rules.write(self.value.get_untracked());
        self.text.with_untracked(|text| *text != shown)
    }

    fn show(&self, value: f64) {
        let shown = self.rules.write(value);
        if self.text.with_untracked(|text| *text != shown) {
            self.text.set(shown);
        }
    }

    fn take(&self, next: f64) {
        let changed = next != self.value.get_untracked();
        if changed {
            self.value.set(next);
        }
        self.show(next);
        if changed && let Some(run) = self.changed.borrow_mut().as_mut() {
            run(next);
        }
    }

    /// Finishes an entry. Text nobody touched changes nothing, so a value finer
    /// than the precision is not rounded by visiting the field.
    fn commit(&self) {
        if !self.edited() {
            return;
        }
        match self.text.with_untracked(|text| self.rules.read(text)) {
            Typed::Number(n) => self.take(self.rules.settle(n)),
            Typed::Unfinished | Typed::Wrong => self.show(self.value.get_untracked()),
        }
    }

    /// The number a step starts from: the typed one if there is one.
    fn current(&self) -> f64 {
        let value = self.value.get_untracked();
        if self.edited()
            && let Typed::Number(n) = self.text.with_untracked(|text| self.rules.read(text))
        {
            n
        } else if value.is_finite() {
            value
        } else {
            0.0
        }
    }

    fn step_by(&self, steps: f64) {
        self.take(self.rules.settle(self.current() + steps * self.step));
    }
}

impl IntoElement for NumberField {
    fn into_element(self) -> Element {
        let NumberField {
            root,
            value,
            min,
            max,
            step,
            precision,
            mark,
            unit,
            prefix,
            scrub,
            steppers,
            button_view,
            unit_view,
            custom_frame,
            state,
            changed,
        } = self;
        let theme = use_theme();
        let cx = Scope::current().expect("number_field requires an active scope");
        let rules = Rules {
            min,
            max: max.max(min),
            precision: precision.unwrap_or_else(|| digits_of(step)),
            mark,
            unit: unit.as_str().to_owned(),
        };
        let entry = Rc::new(Entry {
            value,
            text: cx.signal(rules.write(value.get_untracked())),
            rules,
            step,
            changed,
        });
        // A value set by the app replaces the text. A set of the same value
        // must not, or it would undo typing.
        let bits = memo(move || value.get().to_bits());
        let shown = entry.clone();
        effect(move || {
            let value = f64::from_bits(bits.get());
            untrack(|| shown.show(value));
        });
        let read = entry.clone();
        let wrong = memo(move || read.text.with(|text| read.rules.read(text) == Typed::Wrong));
        let invalid = state.invalid;
        effect(move || {
            invalid.set(wrong.get());
        });

        let root = if custom_frame {
            root
        } else {
            let bad: Box<dyn Fn() -> bool> = Box::new(move || invalid.get());
            framed(root, theme, Rc::new(RefCell::new(Some(bad))))
        };
        let submitting = entry.clone();
        let (root, input, focus) = edit_on(root, entry.text, move || submitting.commit());

        let focused = state.focused;
        let (leaving, keys, wheel) = (entry.clone(), entry.clone(), entry.clone());
        let turned = Cell::new(0.0);
        let spoken = entry.clone();
        let ranged = entry.clone();
        let root = root
            .role(Role::SpinButton)
            .aria_detail_rx(move || {
                let mut detail = AccessDetail::default();
                detail.min = Some(ranged.rules.min).filter(|v| v.is_finite());
                detail.max = Some(ranged.rules.max).filter(|v| v.is_finite());
                detail.now = Some(ranged.value.get()).filter(|v| v.is_finite());
                Arc::new(detail)
            })
            .aria_value_rx(move || {
                let text = spoken.text.get();
                let unit = spoken.rules.unit.as_str();
                SharedStr::from(if unit.is_empty() || text.is_empty() {
                    text
                } else {
                    format!("{text} {unit}")
                })
            })
            .on_focus(move || focused.set(true))
            .on_blur(move || {
                focused.set(false);
                leaving.commit();
            })
            .on_key_down(move |e| {
                let Some(event) = e.key() else {
                    return;
                };
                let m = event.modifiers;
                if m.control || m.alt || m.super_key {
                    return;
                }
                let tens = if m.shift { 10.0 } else { 1.0 };
                match event.key {
                    Key::ArrowUp => keys.step_by(tens),
                    Key::ArrowDown => keys.step_by(-tens),
                    Key::PageUp => keys.step_by(10.0),
                    Key::PageDown => keys.step_by(-10.0),
                    // With nothing to take back it goes on, to close a dialog.
                    Key::Escape if keys.edited() => keys.show(keys.value.get_untracked()),
                    _ => return,
                }
                e.prevent_default();
                e.stop_propagation();
            })
            .on_wheel(move |e| {
                // Without the focus the wheel scrolls the page as anywhere.
                if !focused.get_untracked() {
                    return;
                }
                let travel: f32 = turned.get() + e.delta().y;
                let steps = (travel / NOTCH).trunc();
                turned.set(travel - steps * NOTCH);
                if steps != 0.0 {
                    wheel.step_by(f64::from(steps));
                }
                e.prevent_default();
            });

        let button = |increases: bool| {
            let limit = entry.clone();
            let state = StepButton {
                increases,
                enabled: Rc::new(move || {
                    let now = limit.value.get();
                    if increases {
                        now < limit.rules.max
                    } else {
                        now > limit.rules.min
                    }
                }),
            };
            let element = match &button_view {
                Some(view) => view(state.clone()),
                None => view::button(theme, state.clone()),
            };
            let stepping = entry.clone();
            let enabled = state.clone();
            element
                .role(Role::Button)
                .focusable(false)
                .aria_label(if increases { "Increase" } else { "Decrease" })
                .disabled_rx(move || !enabled.enabled())
                // The focus stays in the text, and no text gets selected.
                .on_pointer_down(|e| {
                    e.prevent_default();
                    e.stop_propagation();
                })
                .on_click_event(move |e| {
                    if let Some(handle) = focus {
                        e.focus(handle);
                    }
                    let tens = if e.modifiers().shift { 10.0 } else { 1.0 };
                    stepping.step_by(if increases { tens } else { -tens });
                })
        };
        let dragged = |element: Element| {
            let start = Rc::new(Cell::new(None));
            let (down, drag, up, cancel) = (start.clone(), start.clone(), start.clone(), start);
            let (from, to) = (entry.clone(), entry.clone());
            element
                .cursor(CursorIcon::EwResize)
                .on_pointer_down(move |e| {
                    if e.button() != Some(PointerButton::Primary) {
                        return;
                    }
                    e.prevent_default();
                    e.stop_propagation();
                    e.capture_pointer();
                    down.set(Some((e.position().x, from.current())));
                })
                .on_pointer_move(move |e| {
                    if let Some((x, value)) = drag.get() {
                        let delta = e.position().x - x;
                        let steps = ((if e.is_rtl() { -delta } else { delta }) / DRAG_STEP).trunc();
                        let next = value + f64::from(steps) * to.step;
                        if steps != 0.0 || to.edited() {
                            to.take(to.rules.settle(next));
                        }
                    }
                })
                .on_pointer_up(move |_| up.set(None))
                .on_pointer_cancel(move |_| cancel.set(None))
        };
        let handle_is_prefix = prefix.is_some();
        let beside = |element: Element| {
            row()
                .shrink(0.0)
                .color_rx(crate::style::token(theme, |t| t.colors.text_muted))
                .child(element)
        };
        let prefix = prefix.map(|element| {
            let element = beside(element);
            if scrub { dragged(element) } else { element }
        });
        let unit = (!unit.is_empty()).then(|| {
            let element = match &unit_view {
                Some(view) => column().shrink(0.0).child(view(unit.clone())),
                None => beside(text(unit.clone())),
            };
            if scrub && !handle_is_prefix {
                dragged(element)
            } else {
                element
            }
        });
        let (first, last) = match steppers {
            Steppers::End => (
                None,
                Some(
                    row()
                        .shrink(0.0)
                        .gap(2.0)
                        .child(button(false))
                        .child(button(true)),
                ),
            ),
            Steppers::Sides => (Some(button(false)), Some(button(true))),
            Steppers::Hidden => (None, None),
        };
        // In the themed box, what is not a button keeps the text field's inset
        // from the edge. An own box pads itself.
        let inset = if custom_frame { 0.0 } else { view::INSET };
        let lead = if first.is_none() { inset } else { 0.0 };
        let trail = if last.is_none() { inset } else { 0.0 };
        let input = column()
            .grow(1.0)
            .min_width(0.0)
            .margin_start(if prefix.is_none() { lead } else { 0.0 })
            .margin_end(if unit.is_none() { trail } else { 0.0 })
            .child(input);
        let prefix = prefix.map(|element| element.margin_start(lead));
        let unit = unit.map(|element| element.margin_end(trail));
        root.child(first)
            .child(prefix)
            .child(input)
            .child(unit)
            .child(last)
    }
}
