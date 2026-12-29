//! Tabs with their content, and segmented controls.

use crate::style::{STATE_PROPS, focus_ring, hug, lift, motion, token};
use crate::theme::use_theme;
use crate::toggle::arrow_select;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::{Color, CursorIcon, SharedStr};
use mara_ui::{
    Element, FocusExt, FocusHandle, Interactive, IntoElement, Role, Shadow, StyleParts, Styled,
    column, dynamic, row, text, weight,
};
use std::cell::RefCell;
use std::rc::Rc;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;
type View = Box<dyn Fn(Scope) -> Element>;

fn report(changed: &Changed, index: usize) {
    if let Some(run) = changed.borrow_mut().as_mut() {
        run(index);
    }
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

/// A tab bar over the selected tab's content. Built by [`tabs`].
pub struct Tabs {
    root: Element,
    selected: Signal<usize>,
    titles: Vec<SharedStr>,
    views: Vec<View>,
    changed: Changed,
}
delegate_to_root!(Tabs);

/// Tabs where `selected` is the index of the open one. Only its content exists;
/// state that should survive switching belongs in signals outside.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::text;
/// use mara_widgets::tabs;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let open = cx.signal(0);
/// let pages = tabs(open)
///     .tab("General", |_| text("..."))
///     .tab("Privacy", |_| text("..."));
/// # });
/// ```
pub fn tabs(selected: Signal<usize>) -> Tabs {
    Tabs {
        root: column().gap(12.0),
        selected,
        titles: Vec::new(),
        views: Vec::new(),
        changed: Changed::default(),
    }
}

impl Tabs {
    pub fn tab<E: IntoElement>(
        mut self,
        title: impl Into<SharedStr>,
        view: impl Fn(Scope) -> E + 'static,
    ) -> Self {
        self.titles.push(title.into());
        self.views.push(Box::new(move |cx| view(cx).into_element()));
        self
    }

    /// Runs after the user opened another tab.
    pub fn on_change<R>(self, mut run: impl FnMut(usize) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

/// The one tab of a set that Tab reaches.
fn in_tab_order(selected: usize, index: usize, count: usize) -> bool {
    selected == index || (selected >= count && index == 0)
}

impl IntoElement for Tabs {
    fn into_element(self) -> Element {
        let Tabs {
            root,
            selected,
            titles,
            views,
            changed,
        } = self;
        let theme = use_theme();
        let count = titles.len();
        let cx = Scope::current().expect("tabs requires an active scope");
        let handles: Vec<FocusHandle> = (0..count).map(|_| cx.focus_handle()).collect();
        let (keys, report_keys) = (handles.clone(), changed.clone());
        let mut bar = row()
            .gap(4.0)
            .role(Role::TabList)
            .border_width((0.0, 0.0, 1.0, 0.0))
            .border_color_rx(token(theme, |t| t.colors.border))
            .on_key_down(move |e| {
                let before = selected.get_untracked();
                if let Some(next) = arrow_select(e, selected, &keys)
                    && next != before
                {
                    report(&report_keys, next);
                }
            });
        for (index, (title, handle)) in titles.into_iter().zip(&handles).enumerate() {
            let is_open = move || selected.get() == index;
            let changed = changed.clone();
            let tab = column()
                .center()
                .height(32.0)
                .padding_x(10.0)
                .margin_bottom(-1.0)
                .border_bottom(2.0, Color::TRANSPARENT)
                .border_color_rx(move || {
                    let open = is_open();
                    theme.with(|t| {
                        if open {
                            t.colors.accent
                        } else {
                            Color::TRANSPARENT
                        }
                    })
                })
                .color_rx(move || {
                    let open = is_open();
                    theme.with(|t| {
                        if open {
                            t.colors.text
                        } else {
                            t.colors.text_secondary
                        }
                    })
                })
                .font_weight(weight::MEDIUM)
                .radius(3.0)
                .cursor(CursorIcon::Pointer)
                .role(Role::Tab)
                .transition(motion(theme, STATE_PROPS))
                .aria_value_rx(move || SharedStr::from(if is_open() { "selected" } else { "" }))
                .focusable_rx(move || in_tab_order(selected.get(), index, count))
                .focus_handle(*handle)
                .hover(move |s| s.color_rx(token(theme, |t| t.colors.text)))
                .on_click_event({
                    let handle = *handle;
                    move |e| {
                        // It could not be focused while it was not selected.
                        e.focus(handle);
                        if selected.get_untracked() != index {
                            selected.set(index);
                            report(&changed, index);
                        }
                    }
                })
                .child(text(title).text_wrap(false));
            bar = bar.child(focus_ring(tab, theme));
        }
        let views = Rc::new(views);
        root.child(bar).child(dynamic(move |cx| {
            let index = selected.get();
            // What the content reads must not rebuild it, only the selection.
            untrack(|| match views.get(index) {
                Some(view) => view(cx),
                None => column(),
            })
        }))
    }
}

/// A row of options of which one is on, for switching views or modes. Built by
/// [`segmented`].
pub struct Segmented {
    root: Element,
    selected: Signal<usize>,
    options: Vec<SharedStr>,
    changed: Changed,
}
delegate_to_root!(Segmented);

/// A segmented control; `selected` is the chosen index.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::segmented;
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let range = cx.signal(1);
/// let switcher = segmented(range, ["Day", "Week", "Month"]);
/// # });
/// ```
pub fn segmented<S: Into<SharedStr>>(
    selected: Signal<usize>,
    options: impl IntoIterator<Item = S>,
) -> Segmented {
    Segmented {
        root: row(),
        selected,
        options: options.into_iter().map(Into::into).collect(),
        changed: Changed::default(),
    }
}

impl Segmented {
    /// Runs after the user chose another option.
    pub fn on_change<R>(self, mut run: impl FnMut(usize) -> R + 'static) -> Self {
        *self.changed.borrow_mut() = Some(Box::new(move |v| {
            run(v);
        }));
        self
    }
}

impl IntoElement for Segmented {
    fn into_element(self) -> Element {
        let Segmented {
            root,
            selected,
            options,
            changed,
        } = self;
        let theme = use_theme();
        let count = options.len();
        let cx = Scope::current().expect("tabs requires an active scope");
        let handles: Vec<FocusHandle> = (0..count).map(|_| cx.focus_handle()).collect();
        let (keys, report_keys) = (handles.clone(), changed.clone());
        let mut root = root
            .gap(2.0)
            .padding(2.0)
            .shrink(0.0)
            .role(Role::TabList)
            .radius_rx(token(theme, |t| t.radius.md + 1.0))
            .bg_rx(token(theme, |t| t.colors.sunken))
            .on_key_down(move |e| {
                let before = selected.get_untracked();
                if let Some(next) = arrow_select(e, selected, &keys)
                    && next != before
                {
                    report(&report_keys, next);
                }
            });
        for (index, (option, handle)) in options.into_iter().zip(&handles).enumerate() {
            let is_on = move || selected.get() == index;
            let changed = changed.clone();
            let raised = lift(theme);
            let segment = column()
                .center()
                .height_rx(token(theme, |t| t.control.md - 4.0))
                .padding_x(12.0)
                .radius_rx(token(theme, |t| t.radius.md - 1.0))
                .font_weight(weight::MEDIUM)
                .font_size_rx(token(theme, |t| t.text.small))
                .cursor(CursorIcon::Pointer)
                .role(Role::Tab)
                .transition(motion(theme, STATE_PROPS))
                .aria_value_rx(move || SharedStr::from(if is_on() { "selected" } else { "" }))
                .focusable_rx(move || in_tab_order(selected.get(), index, count))
                .focus_handle(*handle)
                .bg_rx(move || {
                    let on = is_on();
                    theme.with(|t| {
                        if on {
                            t.colors.control
                        } else {
                            Color::TRANSPARENT
                        }
                    })
                })
                .color_rx(move || {
                    let on = is_on();
                    theme.with(|t| {
                        if on {
                            t.colors.text
                        } else {
                            t.colors.text_secondary
                        }
                    })
                })
                .shadow_rx(move || {
                    let [near, edge] = raised();
                    if is_on() {
                        vec![near, edge]
                    } else {
                        Vec::<Shadow>::new()
                    }
                })
                .hover(move |s| s.color_rx(token(theme, |t| t.colors.text)))
                .on_click_event({
                    let handle = *handle;
                    move |e| {
                        e.focus(handle);
                        if selected.get_untracked() != index {
                            selected.set(index);
                            report(&changed, index);
                        }
                    }
                })
                .child(text(option).text_wrap(false));
            root = root.child(focus_ring(segment, theme));
        }
        hug(root)
    }
}
