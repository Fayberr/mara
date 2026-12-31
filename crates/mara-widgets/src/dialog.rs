//! Modal dialogs and confirmations. `mara-ui` keeps the focus inside, gives it
//! back afterwards and closes them on Escape.

use crate::button::button;
use crate::part::{Part, part};
use crate::style::token;
use crate::surface::surface;
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal};
use mara_types::{Color, SharedStr};
use mara_ui::{
    Element, Interactive, IntoElement, Justify, Overflow, Overlay, Prop, Role, Styled, column,
    overlay, pct, row, text, weight,
};
use std::cell::RefCell;
use std::rc::Rc;

type View = Rc<dyn Fn(Scope) -> Element>;
type Run = Rc<RefCell<Option<Box<dyn FnMut()>>>>;

/// A modal dialog. Built by [`dialog`].
pub struct Dialog {
    open: Signal<bool>,
    title: SharedStr,
    description: Option<SharedStr>,
    body: Option<View>,
    actions: Option<View>,
    width: f32,
    dismissable: bool,
    role: Role,
    popup: Option<Part<Element>>,
    scrim: Option<Color>,
}

impl std::fmt::Debug for Dialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dialog")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// A dialog over a dimmed window while `open` is true.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::{button, dialog, text_input};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let open = cx.signal(false);
/// let name = cx.signal(String::new());
/// let rename = dialog(open, "Rename project")
///     .body(move |_| text_input(name))
///     .actions(move |_| button("Done").primary().on_click(move || open.set(false)));
/// # use mara_ui::Interactive;
/// # });
/// ```
pub fn dialog(open: Signal<bool>, title: impl Into<SharedStr>) -> Dialog {
    Dialog {
        open,
        title: title.into(),
        description: None,
        body: None,
        actions: None,
        width: 420.0,
        dismissable: true,
        role: Role::Dialog,
        popup: None,
        scrim: None,
    }
}

impl Dialog {
    /// A line or two under the title saying what this is about.
    pub fn description(mut self, description: impl Into<SharedStr>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The content between the description and the buttons.
    pub fn body<E: IntoElement>(mut self, view: impl Fn(Scope) -> E + 'static) -> Self {
        self.body = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// The buttons at the bottom right. The first one takes the focus.
    pub fn actions<E: IntoElement>(mut self, view: impl Fn(Scope) -> E + 'static) -> Self {
        self.actions = Some(Rc::new(move |cx| view(cx).into_element()));
        self
    }

    /// Width in logical pixels, less in a narrower window.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Replaces the panel. The view gets the element holding title,
    /// description, body and buttons and must place it inside what it returns.
    /// The dialog gives that its role, name and width, and lets it scroll. It
    /// is outside the themed part of the window, so set its text color and
    /// font.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Color, Styled, column};
    /// use mara_widgets::dialog;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let open = cx.signal(false);
    /// let about = dialog(open, "About")
    ///     .popup_view(|content| {
    ///         column()
    ///             .padding(24.0)
    ///             .bg(Color::BLACK)
    ///             .color(Color::WHITE)
    ///             .child(content)
    ///     })
    ///     .scrim(Color::TRANSPARENT);
    /// # });
    /// ```
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.popup = Some(part(view));
        self
    }

    /// The color laid over the window behind the dialog.
    pub fn scrim(mut self, color: Color) -> Self {
        self.scrim = Some(color);
        self
    }

    /// Whether a press on the dimmed area closes it. Escape always does.
    pub fn dismissable(mut self, dismissable: bool) -> Self {
        self.dismissable = dismissable;
        self
    }
}

impl IntoElement for Dialog {
    fn into_element(self) -> Element {
        let Dialog {
            open,
            title,
            description,
            body,
            actions,
            width,
            dismissable,
            role,
            popup,
            scrim,
        } = self;
        let theme = use_theme();
        let scrim = scrim.unwrap_or_else(|| {
            theme.with_untracked(|t| {
                if t.dark {
                    Color::rgba8(0, 0, 0, 150)
                } else {
                    Color::rgba8(20, 21, 28, 92)
                }
            })
        });
        let options = Overlay::dialog()
            .scrim(scrim)
            .dismiss_on_outside_press(dismissable);
        overlay(open, options, move |cx| {
            let theme = use_theme();
            let heading = text(title.clone())
                .role(Role::Heading)
                .font_weight(weight::SEMIBOLD)
                .font_size_rx(token(theme, |t| t.text.title));
            let mut panel = match &popup {
                // The app's panel gets the content as one element.
                Some(_) => column().gap(14.0),
                None => surface(column(), theme)
                    .padding(20.0)
                    .gap(14.0)
                    .radius_rx(token(theme, |t| t.radius.xl))
                    .enter(|s| s.opacity(0.0).scale(0.97).translate(0.0, 4.0))
                    .transition(mara_ui::Transition::new(
                        [Prop::Opacity, Prop::Transform],
                        theme.with_untracked(|t| t.motion.normal),
                        mara_ui::Ease::OUT,
                    )),
            };
            let mut words = column().gap(6.0).child(heading);
            if let Some(description) = description.clone() {
                let mut line = text(description).line_height(1.45);
                // In a panel of the app's own it takes that panel's color.
                if popup.is_none() {
                    line = line.color_rx(token(theme, |t| t.colors.text_secondary));
                }
                words = words.child(line);
            }
            panel = panel.child(words);
            if let Some(body) = &body {
                panel = panel.child(body(cx));
            }
            if let Some(actions) = &actions {
                panel = panel.child(
                    row()
                        .gap(8.0)
                        .margin_top(4.0)
                        .justify(Justify::End)
                        .child(actions(cx)),
                );
            }
            let mut panel = match &popup {
                Some(view) => view(panel),
                None => panel,
            };
            if let Some(description) = description.clone() {
                panel = panel.aria_value(description);
            }
            panel
                .width(width)
                .max_width(pct(92.0))
                .max_height(pct(92.0))
                .overflow_y(Overflow::Scroll)
                .role(role)
                .aria_label(title.clone())
        })
    }
}

/// A yes or no question. Built by [`confirm`].
pub struct Confirm {
    dialog: Dialog,
    confirm: SharedStr,
    cancel: SharedStr,
    destructive: bool,
    accepted: Run,
    declined: Run,
}

impl std::fmt::Debug for Confirm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Confirm")
            .field("title", &self.dialog.title)
            .finish_non_exhaustive()
    }
}

/// A dialog with Cancel and a confirming button. Focus starts on Cancel, so
/// that Enter by reflex does no harm, and a press outside does not answer it.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::confirm;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let asking = cx.signal(false);
/// let delete = confirm(asking, "Delete project?")
///     .description("This cannot be undone.")
///     .confirm_label("Delete")
///     .destructive()
///     .on_confirm(|| println!("deleted"));
/// # });
/// ```
pub fn confirm(open: Signal<bool>, title: impl Into<SharedStr>) -> Confirm {
    let mut dialog = dialog(open, title);
    dialog.dismissable = false;
    dialog.role = Role::AlertDialog;
    dialog.width = 380.0;
    Confirm {
        dialog,
        confirm: SharedStr::from_static("OK"),
        cancel: SharedStr::from_static("Cancel"),
        destructive: false,
        accepted: Run::default(),
        declined: Run::default(),
    }
}

impl Confirm {
    pub fn description(mut self, description: impl Into<SharedStr>) -> Self {
        self.dialog = self.dialog.description(description);
        self
    }

    pub fn confirm_label(mut self, label: impl Into<SharedStr>) -> Self {
        self.confirm = label.into();
        self
    }

    pub fn cancel_label(mut self, label: impl Into<SharedStr>) -> Self {
        self.cancel = label.into();
        self
    }

    /// Replaces the panel, as [`Dialog::popup_view`] does.
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.dialog = self.dialog.popup_view(view);
        self
    }

    /// The color laid over the window behind the question.
    pub fn scrim(mut self, color: Color) -> Self {
        self.dialog = self.dialog.scrim(color);
        self
    }

    /// Colors the confirming button for something that destroys data.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Runs after the user agreed; the dialog is already closing.
    pub fn on_confirm<R>(self, mut run: impl FnMut() -> R + 'static) -> Self {
        *self.accepted.borrow_mut() = Some(Box::new(move || {
            run();
        }));
        self
    }

    /// Runs when Cancel is pressed.
    pub fn on_cancel<R>(self, mut run: impl FnMut() -> R + 'static) -> Self {
        *self.declined.borrow_mut() = Some(Box::new(move || {
            run();
        }));
        self
    }
}

fn answer(open: Signal<bool>, run: &Run) {
    open.set(false);
    if let Some(run) = run.borrow_mut().as_mut() {
        run();
    }
}

impl IntoElement for Confirm {
    fn into_element(self) -> Element {
        let Confirm {
            dialog,
            confirm,
            cancel,
            destructive,
            accepted,
            declined,
        } = self;
        let open = dialog.open;
        dialog
            .actions(move |_| {
                let (yes, no) = (accepted.clone(), declined.clone());
                let agree = button(confirm.clone()).on_click(move || answer(open, &yes));
                let agree = if destructive {
                    agree.danger()
                } else {
                    agree.primary()
                };
                row()
                    .gap(8.0)
                    .child(button(cancel.clone()).on_click(move || answer(open, &no)))
                    .child(agree)
            })
            .into_element()
    }
}
