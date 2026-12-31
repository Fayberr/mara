//! Picking one of many: a select button, and a combobox that filters as you type.

mod combobox;
pub(crate) mod list;
mod view;

pub use combobox::{Combobox, ComboboxState, combobox};

use crate::menu::TypeAhead;
use crate::part::part;
use crate::theme::use_theme;
use list::{List, Parts, VISIBLE};
use mara_reactive::{Scope, Signal, memo, signal, untrack};
use mara_types::{Key, SharedStr};
use mara_ui::{
    BoundsRef, Element, Interactive, IntoElement, Overlay, Placement, Role, ScrollExt, StyleParts,
    Styled,
};
use std::cell::RefCell;
use std::rc::Rc;

/// Reactive state of a select's button.
#[derive(Clone, Debug)]
pub struct SelectButton {
    selected: Signal<usize>,
    options: Rc<Vec<SharedStr>>,
}

impl SelectButton {
    /// Index of the selected option, if there is one. Reactive.
    pub fn index(&self) -> Option<usize> {
        Some(self.selected.get()).filter(|&i| i < self.options.len())
    }

    /// Label of the selected option. Reactive.
    pub fn label(&self) -> Option<SharedStr> {
        self.index().and_then(|i| self.options.get(i).cloned())
    }
}

/// Reactive state of a select's option row.
#[derive(Clone)]
pub struct SelectOption {
    /// Index in the original options.
    pub index: usize,
    /// The option's label, also used for accessibility and typeahead.
    pub label: SharedStr,
    list: List,
}

impl std::fmt::Debug for SelectOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectOption")
            .field("index", &self.index)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl SelectOption {
    /// Whether this option is chosen. Reactive.
    pub fn selected(&self) -> bool {
        (self.list.chosen)() == Some(self.index)
    }

    /// Whether this option has the pointer or keyboard highlight. Reactive.
    pub fn highlighted(&self) -> bool {
        let at = self.list.highlight.get();
        self.list.shown.with(|s| s.get(at) == Some(&self.index))
    }
}

type Changed = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;

pub(crate) fn overlay_options() -> Overlay {
    Overlay::popover()
        .placement(Placement::BottomStart)
        .gap(5.0)
        .match_anchor_width(true)
}

pub(crate) fn list_of(
    options: Rc<Vec<SharedStr>>,
    shown: Signal<Vec<usize>>,
    chosen: Rc<dyn Fn() -> Option<usize>>,
) -> Option<List> {
    Some(List {
        options,
        shown,
        highlight: signal(0),
        scroll: Scope::current()?.scroll_handle(),
        chosen,
        row_height: list::ROW,
    })
}

/// A button showing the chosen option, opening a list of them. Built by
/// [`select`].
pub struct Select {
    root: Element,
    selected: Signal<usize>,
    options: Rc<Vec<SharedStr>>,
    custom_button: bool,
    row_height: f32,
    parts: Parts,
    placeholder: SharedStr,
    changed: Changed,
    open: Option<Signal<bool>>,
}

impl std::fmt::Debug for Select {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Select")
            .field("options", &self.options.len())
            .finish_non_exhaustive()
    }
}

/// A select; `selected` is an index into `options`. An index past the end shows
/// the placeholder.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::select;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let zone = cx.signal(0);
/// let pick = select(zone, ["Berlin", "Lisbon", "Tokyo"]);
/// # });
/// ```
pub fn select<S: Into<SharedStr>>(
    selected: Signal<usize>,
    options: impl IntoIterator<Item = S>,
) -> Select {
    Select {
        root: trigger(view::button(use_theme())),
        selected,
        options: Rc::new(options.into_iter().map(Into::into).collect()),
        custom_button: false,
        row_height: list::ROW,
        parts: Parts::default(),
        placeholder: SharedStr::from_static("Select"),
        changed: Changed::default(),
        open: None,
    }
}

fn trigger(element: Element) -> Element {
    element.role(Role::ComboBox).focusable(true)
}

impl Select {
    /// Replaces the button with your own element. The select gives it focus,
    /// keys, clicks and accessibility; it gets no look, so style its states,
    /// above all `focus_visible`. Styles and handlers set on the select
    /// before this call belonged to the old button: set them after it.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Styled, text_rx};
    /// use mara_widgets::select;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let zone = cx.signal(0);
    /// let pick = select(zone, ["Berlin", "Lisbon"])
    ///     .button_view(|b| text_rx(move || b.label().unwrap_or_default()))
    ///     .width(200.0);
    /// # });
    /// ```
    pub fn button_view<E: IntoElement>(mut self, view: impl FnOnce(SelectButton) -> E) -> Self {
        let state = SelectButton {
            selected: self.selected,
            options: self.options.clone(),
        };
        self.root = trigger(view(state).into_element());
        self.custom_button = true;
        self
    }

    /// Replaces the row of each option. The select sets its height to
    /// [`option_height`](Self::option_height).
    pub fn option_view<E: IntoElement>(
        mut self,
        view: impl Fn(SelectOption) -> E + 'static,
    ) -> Self {
        self.parts.option = Some(part(view));
        self
    }

    /// The height of every option row in logical pixels, 30 by default. A
    /// height that is not a positive number is ignored.
    pub fn option_height(mut self, height: f32) -> Self {
        if height > 0.0 && (height * VISIBLE as f32).is_finite() {
            self.row_height = height;
        }
        self
    }

    /// The popup's width in logical pixels, the button's width by default. It
    /// is never narrower than the button.
    pub fn popup_width(mut self, width: f32) -> Self {
        if width > 0.0 && width.is_finite() {
            self.parts.width = Some(width);
        }
        self
    }

    /// Replaces the popup. The view gets the element holding the option rows
    /// and must place it somewhere inside what it returns. The select sets its
    /// width ([`popup_width`](Self::popup_width)). The popup is outside the
    /// themed part of the window, so set its text color and font.
    pub fn popup_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.parts.popup = Some(part(view));
        self
    }

    /// Replaces what the popup says when there are no options.
    pub fn empty_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.parts.empty = Some(part(move |()| view()));
        self
    }

    /// Shown while nothing is chosen.
    pub fn placeholder(mut self, placeholder: impl Into<SharedStr>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Shows the list while `open` is true, to open it from elsewhere too.
    pub fn open(mut self, open: Signal<bool>) -> Self {
        self.open = Some(open);
        self
    }

    /// Runs after the user chose another option.
    pub fn on_change<R>(self, mut run: impl FnMut(usize) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |i| {
            run(i);
        }));
        self
    }
}

impl Styled for Select {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl Interactive for Select {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl IntoElement for Select {
    fn into_element(self) -> Element {
        let Select {
            root,
            selected,
            options,
            custom_button,
            row_height,
            parts,
            placeholder,
            changed,
            open,
        } = self;
        let theme = use_theme();
        let count = options.len();
        let open = open.unwrap_or_else(|| signal(false));
        let all = signal((0..count).collect::<Vec<_>>());
        let chosen: Rc<dyn Fn() -> Option<usize>> =
            Rc::new(move || Some(selected.get()).filter(|&i| i < count));
        let Some(mut list) = list_of(options.clone(), all, chosen) else {
            return root;
        };
        list.row_height = row_height;
        let typed = Rc::new(RefCell::new(TypeAhead::default()));

        let choose: Rc<dyn Fn(usize)> = Rc::new(move |index| {
            open.set(false);
            if selected.get_untracked() != index {
                selected.set(index);
                if let Some(run) = changed.borrow_mut().as_mut() {
                    run(index);
                }
            }
        });

        let names = options.clone();
        let shown = memo(move || names.get(selected.get()).cloned());
        let root = if custom_button {
            root
        } else {
            view::button_contents(root, theme, shown, placeholder.clone())
        };

        let anchor = BoundsRef::default();
        let root = root
            .bounds_into(&anchor)
            .aria_value_rx(move || shown.get().unwrap_or_else(|| placeholder.clone()))
            .on_click(move || open.update(|o| *o = !*o))
            .on_key_down(move |e| {
                let arrow = e
                    .key()
                    .is_some_and(|k| matches!(k.key, Key::ArrowDown | Key::ArrowUp));
                if arrow && !untrack(|| open.get()) {
                    open.set(true);
                    e.prevent_default();
                    e.stop_propagation();
                }
            });
        overlay_options().attach(root, open, move |_| {
            let theme = use_theme();
            list.start();
            let keys = list.clone();
            let names = options.clone();
            let typed = typed.clone();
            let named = list.clone();
            let choose = choose.clone();
            list::panel(theme, &list, choose.clone(), anchor.get(), &parts)
                .focusable(true)
                .aria_value_rx(move || {
                    let at = named.highlight.get();
                    let index = named.shown.with(|s| s.get(at).copied());
                    index
                        .and_then(|i| named.options.get(i).cloned())
                        .unwrap_or_default()
                })
                .on_key_down(move |e| {
                    let Some(event) = e.key().cloned() else {
                        return;
                    };
                    let m = event.modifiers;
                    if (m.control && !m.alt) || m.super_key {
                        return;
                    }
                    let now = e.time();
                    let typing = typed.borrow().typing(now);
                    match event.key {
                        Key::ArrowDown => keys.move_by(1),
                        Key::ArrowUp => keys.move_by(-1),
                        Key::PageDown => keys.move_by(VISIBLE as isize - 1),
                        Key::PageUp => keys.move_by(1 - VISIBLE as isize),
                        Key::Home => keys.highlight_at(0),
                        Key::End => keys.highlight_at(usize::MAX),
                        Key::Enter => {
                            if let Some(i) = keys.current() {
                                choose(i);
                            }
                        }
                        Key::Space if !typing => {
                            if let Some(i) = keys.current() {
                                choose(i);
                            }
                        }
                        Key::Tab => {
                            open.set(false);
                        }
                        _ => {
                            let Some(text) = &event.text else {
                                return;
                            };
                            let labels: Vec<Option<&str>> =
                                names.iter().map(|n| Some(n.as_str())).collect();
                            let current = keys.current();
                            let found = typed.borrow_mut().press(text, now, current, &labels);
                            if let Some(found) = found {
                                keys.highlight_at(found);
                            }
                        }
                    }
                    e.prevent_default();
                    e.stop_propagation();
                })
        })
    }
}
