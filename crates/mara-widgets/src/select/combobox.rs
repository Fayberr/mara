//! A text field with a list of suggestions that narrows as you type.

use super::list::{self, Parts, VISIBLE};
use super::{Changed, list_of, overlay_options};
use crate::field::{TextInput, text_input};
use crate::icons;
use crate::style::{glyph, token};
use crate::surface::probe;
use crate::theme::use_theme;
use mara_reactive::{Scope, Signal, effect, memo, signal, untrack};
use mara_types::{CursorIcon, Key, SharedStr};
use mara_ui::{Element, FocusExt, Interactive, IntoElement, StyleParts, Styled, column, overlay};
use std::cell::Cell;
use std::rc::Rc;

/// A text field with suggestions. Built by [`combobox`].
pub struct Combobox {
    field: TextInput,
    value: Signal<String>,
    options: Vec<SharedStr>,
    changed: Changed,
    /// Whether the text was typed since the list opened, so that it filters.
    typed: Signal<bool>,
    open: Signal<bool>,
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
        open,
    }
}

impl Combobox {
    /// Shown while the field is empty.
    pub fn placeholder(mut self, placeholder: impl Into<SharedStr>) -> Self {
        self.field = self.field.placeholder(placeholder);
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
        self.field.style_parts()
    }
}

impl Interactive for Combobox {
    fn element_mut(&mut self) -> &mut Element {
        self.field.element_mut()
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
            open,
        } = self;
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
        let Some(list) = list_of(options.clone(), shown, chosen) else {
            return field.into_element();
        };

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

        let input = Scope::current()
            .expect("combobox requires an active scope")
            .focus_handle();
        let arrow = column()
            .size(24.0)
            .center()
            .shrink(0.0)
            .radius(4.0)
            .focusable(false)
            .cursor(CursorIcon::Pointer)
            .role(mara_ui::Role::Button)
            .aria_label("Show options")
            .color_rx(token(theme, |t| t.colors.text_muted))
            .hover(move |s| s.bg_rx(token(theme, |t| t.colors.hover)))
            // Pressing it must not take the focus from the text.
            .on_pointer_down(|e| e.prevent_default())
            .on_click_event(move |e| {
                e.focus(input);
                open.update(|o| *o = !*o);
            })
            .child(glyph(icons::CHEVRON_DOWN, 14.0));
        let field = field
            .suffix(arrow)
            .focus_handle(input)
            .on_blur(move || open.set(false));

        let anchor = Rc::new(Cell::new(None));
        let measured = anchor.clone();
        let view_list = list.clone();
        let view_choose = choose.clone();
        let drop = overlay(open, overlay_options().take_focus(false), move |_| {
            let theme = use_theme();
            list::panel(
                theme,
                &view_list,
                view_choose.clone(),
                anchor.get(),
                &Parts::default(),
            )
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
