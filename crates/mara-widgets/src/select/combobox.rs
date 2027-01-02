//! A text field with a list of suggestions that narrows as you type.

use super::list::{self, Parts, VISIBLE};
use super::{Changed, SelectOption, list_of, overlay_options};
use crate::field::{TextInput, edit_with, text_input};
use crate::icons;
use crate::part::{Part, part};
use crate::style::{glyph, symbol, token};
use crate::surface::probe;
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal, effect, memo, signal, untrack};
use mara_types::{CursorIcon, Key, SharedStr};
use mara_ui::{
    Element, FocusExt, FocusHandle, Interactive, IntoElement, Role, StyleParts, Styled, column,
    overlay,
};
use std::cell::Cell;
use std::rc::Rc;

/// The state of a combobox, for the views of its field and button. Reactive.
#[derive(Clone, Copy, Debug)]
pub struct ComboboxState {
    open: Signal<bool>,
    focused: Signal<bool>,
}

impl ComboboxState {
    /// Whether the list is showing.
    pub fn open(&self) -> bool {
        self.open.get()
    }

    /// Whether the text has the keyboard.
    pub fn focused(&self) -> bool {
        self.focused.get()
    }
}

/// A text field with suggestions. Built by [`combobox`].
pub struct Combobox {
    field: TextInput,
    value: Signal<String>,
    options: Vec<SharedStr>,
    changed: Changed,
    /// Whether the text was typed since the list opened, so that it filters.
    typed: Signal<bool>,
    state: ComboboxState,
    /// The app's own box in place of the themed field.
    frame: Option<Element>,
    button_view: Option<Part<ComboboxState>>,
    placeholder: SharedStr,
    parts: Parts,
    row_height: f32,
}

impl std::fmt::Debug for Combobox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Combobox")
            .field("options", &self.options.len())
            .finish_non_exhaustive()
    }
}

/// A combobox whose text is `value`. Typing filters the options; choosing one
/// puts it in the field. The user may also leave text that matches none.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::combobox;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let city = cx.signal(String::new());
/// let pick = combobox(city, ["Berlin", "Lisbon", "Tokyo"]).placeholder("City");
/// # });
/// ```
pub fn combobox<S: Into<SharedStr>>(
    value: Signal<String>,
    options: impl IntoIterator<Item = S>,
) -> Combobox {
    let typed = signal(false);
    let open = signal(false);
    let field = text_input(value).on_change(move |_| {
        typed.set(true);
        open.set(true);
    });
    Combobox {
        field,
        value,
        options: options.into_iter().map(Into::into).collect(),
        changed: Changed::default(),
        typed,
        state: ComboboxState {
            open,
            focused: signal(false),
        },
        frame: None,
        button_view: None,
        placeholder: SharedStr::default(),
        parts: Parts::default(),
        row_height: list::ROW,
    }
}

impl Combobox {
    /// Shown while the field is empty.
    pub fn placeholder(mut self, placeholder: impl Into<SharedStr>) -> Self {
        self.placeholder = placeholder.into();
        self.field = self.field.placeholder(self.placeholder.clone());
        self
    }

    /// Replaces the box of the field. The combobox gives your element the
    /// focus, the keys and the text, and puts the text and the button into it,
    /// so it has to be a container, usually a row. Set styles for it after
    /// this call.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Align, Color, Styled, row};
    /// use mara_widgets::combobox;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let city = cx.signal(String::new());
    /// let pick = combobox(city, ["Berlin", "Lisbon"]).frame_view(|field| {
    ///     row()
    ///         .align(Align::Center)
    ///         .height(32.0)
    ///         .border_bottom_rx(move || {
    ///             let width = if field.focused() { 2.0 } else { 1.0 };
    ///             (width, Color::hex(0x888888))
    ///         })
    /// });
    /// # });
    /// ```
    pub fn frame_view<E: IntoElement>(mut self, view: impl FnOnce(ComboboxState) -> E) -> Self {
        self.frame = Some(view(self.state).into_element());
        self
    }

    /// Replaces the button that opens the list. The combobox gives it its
    /// click and name and keeps the focus in the text.
    pub fn button_view<E: IntoElement>(
        mut self,
        view: impl Fn(ComboboxState) -> E + 'static,
    ) -> Self {
        self.button_view = Some(part(view));
        self
    }

    /// Replaces the row of each option, as
    /// [`Select::option_view`](crate::Select::option_view) does.
    pub fn option_view<E: IntoElement>(
        mut self,
        view: impl Fn(SelectOption) -> E + 'static,
    ) -> Self {
        self.parts.option = Some(part(view));
        self
    }

    /// The height of every option row, 30 by default. A height that is not a
    /// positive number is ignored.
    pub fn option_height(mut self, height: f32) -> Self {
        if height > 0.0 && (height * VISIBLE as f32).is_finite() {
            self.row_height = height;
        }
        self
    }

    /// The popup's width, the field's width by default.
    pub fn popup_width(mut self, width: f32) -> Self {
        if width > 0.0 && width.is_finite() {
            self.parts.width = Some(width);
        }
        self
    }

    /// Replaces the popup, as
    /// [`Select::popup_view`](crate::Select::popup_view) does.
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.parts.popup = Some(part(view));
        self
    }

    /// Replaces what the popup says when nothing matches.
    pub fn empty_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.parts.empty = Some(part(move |()| view()));
        self
    }

    /// Runs when the user picked one of the options, with its index.
    pub fn on_change<R>(self, mut run: impl FnMut(usize) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |i| {
            run(i);
        }));
        self
    }
}

impl Styled for Combobox {
    fn style_parts(&mut self) -> &mut StyleParts {
        match &mut self.frame {
            Some(frame) => frame.style_parts(),
            None => self.field.style_parts(),
        }
    }
}

impl Interactive for Combobox {
    fn element_mut(&mut self) -> &mut Element {
        match &mut self.frame {
            Some(frame) => frame,
            None => self.field.element_mut(),
        }
    }
}

fn matches(option: &str, wanted: &str) -> bool {
    let lower = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<String>();
    lower(option).contains(&lower(wanted.trim()))
}

impl IntoElement for Combobox {
    fn into_element(self) -> Element {
        let Combobox {
            field,
            value,
            options,
            changed,
            typed,
            state,
            frame,
            button_view,
            placeholder,
            parts,
            row_height,
        } = self;
        let open = state.open;
        let theme = use_theme();
        let options = Rc::new(options);
        let names = options.clone();
        let filtered = memo(move || {
            let filter = typed.get();
            value.with(|text| {
                (0..names.len())
                    .filter(|&i| !filter || matches(&names[i], text))
                    .collect::<Vec<_>>()
            })
        });
        let shown = signal(Vec::new());
        effect(move || {
            shown.set(filtered.get());
        });
        let names = options.clone();
        let chosen: Rc<dyn Fn() -> Option<usize>> =
            Rc::new(move || value.with(|text| names.iter().position(|n| n.as_str() == text)));
        let Some(mut list) = list_of(options.clone(), shown, chosen) else {
            return field.into_element();
        };
        list.row_height = row_height;

        let names = options.clone();
        let choose: Rc<dyn Fn(usize)> = Rc::new(move |index| {
            open.set(false);
            let Some(name) = names.get(index) else {
                return;
            };
            typed.set(false);
            value.set(name.as_str().to_owned());
            if let Some(run) = changed.borrow_mut().as_mut() {
                run(index);
            }
        });

        // A narrower list starts again at its best match.
        let first = list.clone();
        effect(move || {
            filtered.with(|_| ());
            untrack(|| {
                if typed.get() {
                    first.highlight_at(0);
                }
            });
        });
        // Opening shows everything, with the current choice marked.
        let opening = list.clone();
        effect(move || {
            if open.get() {
                untrack(|| {
                    if !typed.get() {
                        opening.start();
                    }
                });
            } else {
                untrack(|| typed.set(false));
            }
        });

        let themed_input = Scope::current()
            .expect("combobox requires an active scope")
            .focus_handle();
        // Where a click on the button sends the keyboard.
        let target: Rc<Cell<Option<FocusHandle>>> = Rc::new(Cell::new(Some(themed_input)));
        let button = match &button_view {
            Some(view) => view(state),
            None => column()
                .size_rx(symbol(theme, 24.0))
                .center()
                .shrink(0.0)
                .radius(4.0)
                .cursor(CursorIcon::Pointer)
                .color_rx(token(theme, |t| t.colors.text_muted))
                .hover(move |s| s.bg_rx(token(theme, |t| t.colors.hover)))
                .child(glyph(icons::CHEVRON_DOWN, 14.0)),
        };
        let pressed = target.clone();
        let button = button
            .focusable(false)
            .role(Role::Button)
            .aria_label("Show options")
            // Pressing it must not take the focus from the text.
            .on_pointer_down(|e| e.prevent_default())
            .on_click_event(move |e| {
                if let Some(input) = pressed.get() {
                    e.focus(input);
                }
                open.update(|o| *o = !*o);
            });
        let field = match frame {
            None => field
                .suffix(button)
                .focus_handle(themed_input)
                .on_blur(move || open.set(false))
                .into_element(),
            Some(frame) => {
                let (frame, input, focus) = edit_with(frame, value, placeholder, move || {
                    typed.set(true);
                    open.set(true);
                });
                target.set(focus);
                let focused = state.focused;
                frame
                    .on_focus(move || focused.set(true))
                    .on_blur(move || {
                        focused.set(false);
                        open.set(false);
                    })
                    .child(column().grow(1.0).min_width(0.0).child(input))
                    .child(button)
            }
        };

        let anchor = Rc::new(Cell::new(None));
        let measured = anchor.clone();
        let view_list = list.clone();
        let view_choose = choose.clone();
        let drop = overlay(open, overlay_options().take_focus(false), move |_| {
            let theme = use_theme();
            list::panel(theme, &view_list, view_choose.clone(), anchor.get(), &parts)
        });

        let keys = list;
        column()
            .on_key_down_capture(move |e| {
                let Some(event) = e.key() else {
                    return;
                };
                let m = event.modifiers;
                if m.control || m.alt || m.super_key {
                    return;
                }
                let showing = open.get_untracked();
                let used = match event.key {
                    Key::ArrowDown | Key::ArrowUp if !showing => {
                        open.set(true);
                        true
                    }
                    Key::ArrowDown => {
                        keys.move_by(1);
                        true
                    }
                    Key::ArrowUp => {
                        keys.move_by(-1);
                        true
                    }
                    Key::PageDown if showing => {
                        keys.move_by(VISIBLE as isize - 1);
                        true
                    }
                    Key::PageUp if showing => {
                        keys.move_by(1 - VISIBLE as isize);
                        true
                    }
                    Key::Enter if showing => match keys.current() {
                        Some(index) => {
                            choose(index);
                            true
                        }
                        None => false,
                    },
                    Key::Escape if showing => {
                        open.set(false);
                        true
                    }
                    Key::Tab => {
                        open.set(false);
                        false
                    }
                    _ => false,
                };
                if used {
                    e.prevent_default();
                    e.stop_propagation();
                }
            })
            .child(field)
            .child(probe(measured))
            .child(drop)
    }
}
