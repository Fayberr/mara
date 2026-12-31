//! The layer that shows the messages, its replaceable parts and their themed
//! look.

use super::{Action, Shown, ToastId, Toasts, Tone};
use crate::button::{button, icon_button};
use crate::icons;
use crate::part::{Part, part};
use crate::style::{glyph, motion, token};
use crate::surface::{countdown, surface};
use crate::theme::use_theme;
use mara_types::SharedStr;
use mara_ui::{
    Align, Element, Interactive, IntoElement, Justify, Overlay, Prop, Role, Styled, column, each,
    overlay, pct, row, text, weight,
};
use std::rc::Rc;
use std::time::Duration;

const BRIEF: Duration = Duration::from_secs(5);
/// Long enough to reach a button.
const WITH_ACTION: Duration = Duration::from_secs(8);

/// One message, for the views of its parts.
#[derive(Clone)]
pub struct ToastState {
    toasts: Toasts,
    shown: Shown,
}

impl std::fmt::Debug for ToastState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastState")
            .field("title", &self.shown.toast.title)
            .finish_non_exhaustive()
    }
}

impl ToastState {
    pub fn id(&self) -> ToastId {
        ToastId(self.shown.id)
    }

    pub fn title(&self) -> SharedStr {
        self.shown.toast.title.clone()
    }

    pub fn description(&self) -> Option<SharedStr> {
        self.shown.toast.description.clone()
    }

    pub fn success(&self) -> bool {
        self.shown.toast.tone == Tone::Success
    }

    pub fn danger(&self) -> bool {
        self.shown.toast.tone == Tone::Danger
    }

    /// The label of its button, if it has one.
    pub fn action_label(&self) -> Option<SharedStr> {
        self.shown
            .toast
            .action
            .as_ref()
            .map(|(label, _)| label.clone())
    }

    /// Whether its time is held, because the pointer is over the messages.
    /// Reactive.
    pub fn held(&self) -> bool {
        self.toasts.hovered.try_get().unwrap_or(true)
    }
}

type Buttons = dyn Fn(ToastState, Option<Element>, Element) -> Element;
type Place = dyn Fn(Element) -> Element;

#[derive(Clone, Default)]
struct Looks {
    toast: Option<Rc<Buttons>>,
    action: Option<Part<ToastState>>,
    close: Option<Part<ToastState>>,
    place: Option<Rc<Place>>,
}

/// Where messages appear, with parts to replace. Built by [`toast_layer`].
#[derive(Clone)]
pub struct Toaster {
    toasts: Toasts,
    looks: Looks,
}

impl std::fmt::Debug for Toaster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toaster").finish_non_exhaustive()
    }
}

/// Like [`toaster`](crate::toaster), for giving the messages your own look.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::prelude::*;
/// use mara_widgets::{Toasts, toast_layer};
///
/// fn messages(cx: Scope) -> Element {
///     let toasts = Toasts::new(cx);
///     toast_layer(toasts)
///         .toast_view(|toast, action, close| {
///             row()
///                 .gap(8.0)
///                 .padding(8.0)
///                 .bg(Color::BLACK)
///                 .color(Color::WHITE)
///                 .enter(|s| s.opacity(0.0))
///                 .exit(|s| s.opacity(0.0))
///                 .child(text(toast.title()))
///                 .child(action)
///                 .child(close)
///         })
///         // At the top, newest first.
///         .place_view(|messages| {
///             column()
///                 .full()
///                 .align(Align::Center)
///                 .child(messages.reverse(true))
///         })
///         .into_element()
/// }
/// # let ui = Ui::new(messages, UiConfig::default());
/// ```
pub fn toast_layer(toasts: Toasts) -> Toaster {
    Toaster {
        toasts,
        looks: Looks::default(),
    }
}

impl Toaster {
    /// Replaces each message. The view gets the action button, if the message
    /// has one, and the dismiss button, and places them. The toaster gives the
    /// element its role and name and keeps its time, so it has to be a
    /// container. How it comes and goes is its `enter`, `exit` and
    /// `transition`.
    pub fn toast_view<E: IntoElement>(
        mut self,
        view: impl Fn(ToastState, Option<Element>, Element) -> E + 'static,
    ) -> Self {
        self.looks.toast = Some(Rc::new(move |state, action, close| {
            view(state, action, close).into_element()
        }));
        self
    }

    /// Replaces the action button. The toaster gives it its click, keys and
    /// name; the click runs the action and dismisses the message.
    pub fn action_view<E: IntoElement>(mut self, view: impl Fn(ToastState) -> E + 'static) -> Self {
        self.looks.action = Some(part(view));
        self
    }

    /// Replaces the dismiss button. The toaster gives it its click, keys and
    /// name.
    pub fn close_view<E: IntoElement>(mut self, view: impl Fn(ToastState) -> E + 'static) -> Self {
        self.looks.close = Some(part(view));
        self
    }

    /// Says where on the screen the messages are: the view gets the column
    /// holding them, 360 wide with a gap of 8, and returns what fills the
    /// window. Restyle the column there, or reverse it.
    pub fn place_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.looks.place = Some(Rc::new(move |stack| view(stack).into_element()));
        self
    }
}

impl IntoElement for Toaster {
    fn into_element(self) -> Element {
        let Toaster { toasts, looks } = self;
        overlay(toasts.open, Overlay::layer(), move |_| {
            let hovered = toasts.hovered;
            hovered.set(false);
            let looks = looks.clone();
            let place = looks.place.clone();
            let stack = column()
                .width(360.0)
                .max_width(pct(100.0))
                .gap(8.0)
                .on_pointer_enter(move |_| hovered.set(true))
                .on_pointer_leave(move |_| hovered.set(false))
                .child(each(
                    move || toasts.list.get(),
                    |t| t.id,
                    move |_, shown| card(toasts, shown.get_untracked(), &looks),
                ));
            match &place {
                Some(view) => view(stack),
                None => column()
                    .width(pct(100.0))
                    .height(pct(100.0))
                    .padding(16.0)
                    .justify(Justify::End)
                    .align(Align::End)
                    .child(stack),
            }
        })
    }
}

/// A button of the app's own, with the behaviour of one.
fn own_button(element: Element, name: SharedStr, run: impl FnMut() + 'static) -> Element {
    element
        .role(Role::Button)
        .aria_label(name)
        .focusable(true)
        .on_click(run)
}

fn card(toasts: Toasts, shown: Shown, looks: &Looks) -> Element {
    let id = ToastId(shown.id);
    let toast = shown.toast.clone();
    let state = ToastState { toasts, shown };

    let action = toast
        .action
        .clone()
        .map(|(label, run): (SharedStr, Action)| {
            let run = move || {
                (run.borrow_mut())();
                toasts.dismiss(id);
            };
            match &looks.action {
                Some(view) => own_button(view(state.clone()), label, run),
                None => button(label).small().on_click(run).into_element(),
            }
        });
    let dismiss = move || toasts.dismiss(id);
    let close = match &looks.close {
        Some(view) => own_button(view(state.clone()), "Dismiss".into(), dismiss),
        None => icon_button(icons::CLOSE, "Dismiss")
            .small()
            .on_click(dismiss)
            .into_element(),
    };

    let card = match &looks.toast {
        Some(view) => view(state, action, close),
        None => themed(&state, action, close),
    };
    let mut card = card
        .pointer_events(true)
        .role(Role::Status)
        .aria_label(toast.title.clone());
    if let Some(description) = toast.description.clone() {
        card = card.aria_value(description);
    }
    if !toast.persistent {
        let time = toast.duration.unwrap_or(if toast.action.is_some() {
            WITH_ACTION
        } else {
            BRIEF
        });
        card = card.child(countdown(
            time,
            // Still painted on the way out, when the handle may be gone.
            move || toasts.hovered.try_get().unwrap_or(true),
            move || {
                toasts.dismiss(id);
            },
        ));
    }
    card
}

fn themed(state: &ToastState, action: Option<Element>, close: Element) -> Element {
    let theme = use_theme();
    let mut words = column()
        .grow(1.0)
        .min_width(0.0)
        .gap(2.0)
        .child(text(state.title()).font_weight(weight::MEDIUM));
    if let Some(description) = state.description() {
        words = words.child(
            text(description)
                .color_rx(token(theme, |t| t.colors.text_secondary))
                .font_size_rx(token(theme, |t| t.text.small)),
        );
    }
    let mut card = surface(row(), theme)
        .align(Align::Center)
        .gap(10.0)
        .padding_x(14.0)
        .padding_y(10.0)
        .enter(|s| s.opacity(0.0).translate(0.0, 12.0))
        .exit(|s| s.opacity(0.0).translate_inline(24.0))
        .transition(motion(
            theme,
            [Prop::Opacity, Prop::Transform, Prop::Position],
        ));
    if state.success() {
        card = card
            .child(glyph(icons::SUCCESS, 18.0).color_rx(token(theme, |t| t.colors.success_text)));
    } else if state.danger() {
        card = card
            .child(glyph(icons::WARNING, 18.0).color_rx(token(theme, |t| t.colors.danger_text)));
    }
    card.child(words).child(action).child(close)
}
