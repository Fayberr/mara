//! Picking one of many: a select button, and a combobox that filters as you type.

mod combobox;
mod list;

pub use combobox::{Combobox, combobox};

use crate::icons;
use crate::menu::TypeAhead;
use crate::style::{glyph, interactive, token};
use crate::surface::probe;
use crate::theme::use_theme;
use list::{List, VISIBLE};
use mara_reactive::{Scope, Signal, memo, signal, untrack};
use mara_types::{Key, SharedStr};
use mara_ui::{
    Align, Element, Interactive, IntoElement, Overlay, Placement, Role, ScrollExt, StyleParts,
    Styled, overlay, row, text_rx,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;

fn overlay_options() -> Overlay {
    Overlay::popover()
        .placement(Placement::BottomStart)
        .gap(5.0)
        .match_anchor_width(true)
}

fn list_of(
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
    })
}

/// A button showing the chosen option, opening a list of them. Built by
/// [`select`].
pub struct Select {
    root: Element,
    selected: Signal<usize>,
    options: Vec<SharedStr>,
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
    let theme = use_theme();
    let root = row()
        .gap(8.0)
        .align(Align::Center)
        .padding_x(10.0)
        .min_width(160.0)
        .border_width(1.0)
        .role(Role::ComboBox)
        .focusable(true)
        .height_rx(token(theme, |t| t.control.md))
        .radius_rx(token(theme, |t| t.radius.md))
        .bg_rx(token(theme, |t| t.colors.control))
        .border_color_rx(token(theme, |t| t.colors.border_strong))
        .color_rx(token(theme, |t| t.colors.text))
        .hover(move |s| s.bg_rx(token(theme, |t| t.colors.control_hover)));
    Select {
        root: interactive(root, theme),
        selected,
        options: options.into_iter().map(Into::into).collect(),
        placeholder: SharedStr::from_static("Select"),
        changed: Changed::default(),
        open: None,
    }
}

impl Select {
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
            placeholder,
            changed,
            open,
        } = self;
        let theme = use_theme();
        let options = Rc::new(options);
        let count = options.len();
        let open = open.unwrap_or_else(|| signal(false));
        let all = signal((0..count).collect::<Vec<_>>());
        let chosen: Rc<dyn Fn() -> Option<usize>> =
            Rc::new(move || Some(selected.get()).filter(|&i| i < count));
        let Some(list) = list_of(options.clone(), all, chosen) else {
            return root;
        };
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
        let (label, value) = (placeholder.clone(), placeholder);
        let title = text_rx(move || shown.get().unwrap_or_else(|| label.clone()));
        let empty = memo(move || selected.get() >= count);

        let anchor = Rc::new(Cell::new(None));
        let measured = anchor.clone();
        let view_list = list.clone();
        let view_choose = choose.clone();
        let view_options = options.clone();
        let drop = overlay(open, overlay_options(), move |_| {
            let theme = use_theme();
            view_list.start();
            let list = view_list.clone();
            let (keys, choose) = (list.clone(), view_choose.clone());
            let names = view_options.clone();
            let typed = typed.clone();
            let named = list.clone();
            list::panel(theme, &list, view_choose.clone(), &anchor)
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
        });

        let list_open = open;
        root.aria_value_rx(move || shown.get().unwrap_or_else(|| value.clone()))
            .on_click(move || open.update(|o| *o = !*o))
            .on_key_down(move |e| {
                let arrow = e
                    .key()
                    .is_some_and(|k| matches!(k.key, Key::ArrowDown | Key::ArrowUp));
                if arrow && !untrack(|| list_open.get()) {
                    list_open.set(true);
                    e.prevent_default();
                    e.stop_propagation();
                }
            })
            .child(
                title
                    .grow(1.0)
                    .max_lines(1)
                    .ellipsis(true)
                    .color_rx(move || {
                        let empty = empty.get();
                        theme.with(|t| {
                            if empty {
                                t.colors.text_muted
                            } else {
                                t.colors.text
                            }
                        })
                    }),
            )
            .child(glyph(icons::CHEVRON_DOWN, 14.0).color_rx(token(theme, |t| t.colors.text_muted)))
            // Over the border too, to measure the whole control.
            .child(probe(measured).inset(-1.0))
            .child(drop)
    }
}
