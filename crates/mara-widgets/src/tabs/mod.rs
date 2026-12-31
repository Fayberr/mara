//! Tabs with their content, and segmented controls.

mod look;
mod state;
mod strip;

pub use state::{IndicatorState, PanelState, TabState};

use crate::part::part;
use crate::style::{hug, token};
use crate::theme::use_theme;
use crate::watch::Watch;
use mara_reactive::{Scope, Signal, untrack};
use mara_types::SharedStr;
use mara_ui::{Element, Interactive, IntoElement, StyleParts, Styled, column, dynamic, row};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use strip::Looks;

type Changed = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;
type View = Box<dyn Fn(Scope) -> Element>;
type Panel = Rc<dyn Fn(PanelState, Element) -> Element>;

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
    looks: Looks,
    panel: Option<Panel>,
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
        looks: Looks::default(),
        panel: None,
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

    /// Replaces every tab. The tabs give the element its focus, keys, clicks,
    /// name and state; show the keyboard focus yourself. With an
    /// [`indicator_view`](Self::indicator_view) it has to be a container.
    ///
    /// ```
    /// use mara_reactive::Scope;
    /// use mara_ui::{Color, Styled, column, row, text};
    /// use mara_widgets::tabs;
    /// let cx = Scope::new_root();
    /// # mara_reactive::with_owner(cx, || {
    /// let open = cx.signal(0);
    /// let pages = tabs(open)
    ///     .tab("General", |_| text("..."))
    ///     .tab_view(|tab| row().padding(8.0).child(text(tab.title())))
    ///     .indicator_view(|_| {
    ///         column().border_bottom(3.0, Color::hex(0x2b8a3e))
    ///     })
    ///     .bar_view(|bar| bar.gap(12.0));
    /// # });
    /// ```
    pub fn tab_view<E: IntoElement>(mut self, view: impl Fn(TabState) -> E + 'static) -> Self {
        self.looks.tab = Some(part(view));
        self
    }

    /// An indicator that moves to the open tab: the view's element is placed
    /// exactly over that tab (inside its border), behind the tabs, and takes
    /// no pointer. Give it a transition to make it glide. It replaces the
    /// underline of the themed tabs.
    pub fn indicator_view<E: IntoElement>(
        mut self,
        view: impl Fn(IndicatorState) -> E + 'static,
    ) -> Self {
        self.looks.indicator = Some(part(view));
        self
    }

    /// Replaces the bar. The view gets the element holding the tabs, a row
    /// without a look, and may style it or put it inside its own.
    pub fn bar_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.looks.bar = Some(Box::new(move |tabs| view(tabs).into_element()));
        self
    }

    /// Surrounds the open tab's content, anew for every change, so that
    /// `enter` on the element shows how the content comes in.
    pub fn panel_view<E: IntoElement>(
        mut self,
        view: impl Fn(PanelState, Element) -> E + 'static,
    ) -> Self {
        self.panel = Some(Rc::new(move |state, content| {
            view(state, content).into_element()
        }));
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

impl IntoElement for Tabs {
    fn into_element(self) -> Element {
        let Tabs {
            root,
            selected,
            titles,
            views,
            changed,
            looks,
            panel,
        } = self;
        let theme = use_theme();
        let whole = (looks.tab.is_some() || looks.indicator.is_some()).then(Watch::new);
        let mut bar = row();
        if looks.bar.is_none() {
            bar = bar
                .gap(4.0)
                .border_width((0.0, 0.0, 1.0, 0.0))
                .border_color_rx(token(theme, |t| t.colors.border));
        }
        let underline = looks.indicator.is_none();
        let bar = strip::fill(bar, selected, titles, &changed, &looks, whole, |state| {
            look::tab(theme, state, underline)
        });
        let bar = match &looks.bar {
            Some(view) => view(bar),
            None => bar,
        };
        let root = match whole {
            Some(watch) => root.child(watch.probe()),
            None => root,
        };
        let views = Rc::new(views);
        let before = Cell::new(None);
        root.child(bar).child(dynamic(move |cx| {
            let index = selected.get();
            let previous = before.replace(Some(index));
            // What the content reads must not rebuild it, only the selection.
            untrack(|| {
                let content = match views.get(index) {
                    Some(view) => view(cx),
                    None => column(),
                };
                match &panel {
                    Some(view) => view(PanelState { index, previous }, content),
                    None => content,
                }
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
    looks: Looks,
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
        looks: Looks::default(),
    }
}

impl Segmented {
    /// Replaces every segment, as [`Tabs::tab_view`] does.
    pub fn tab_view<E: IntoElement>(mut self, view: impl Fn(TabState) -> E + 'static) -> Self {
        self.looks.tab = Some(part(view));
        self
    }

    /// An indicator that moves to the chosen segment, as
    /// [`Tabs::indicator_view`] does. It replaces the raised segment.
    pub fn indicator_view<E: IntoElement>(
        mut self,
        view: impl Fn(IndicatorState) -> E + 'static,
    ) -> Self {
        self.looks.indicator = Some(part(view));
        self
    }

    /// Replaces the box around the segments, as [`Tabs::bar_view`] does.
    pub fn bar_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.looks.bar = Some(Box::new(move |tabs| view(tabs).into_element()));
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

impl IntoElement for Segmented {
    fn into_element(self) -> Element {
        let Segmented {
            root,
            selected,
            options,
            changed,
            looks,
        } = self;
        let theme = use_theme();
        let whole = (looks.tab.is_some() || looks.indicator.is_some()).then(Watch::new);
        let mut root = match whole {
            Some(watch) => root.child(watch.probe()),
            None => root,
        };
        if looks.bar.is_none() {
            root = root
                .gap(2.0)
                .padding(2.0)
                .shrink(0.0)
                .radius_rx(token(theme, |t| t.radius.md + 1.0))
                .bg_rx(token(theme, |t| t.colors.sunken));
        }
        let raise = looks.indicator.is_none();
        let root = strip::fill(root, selected, options, &changed, &looks, whole, |state| {
            look::segment(theme, state, raise)
        });
        hug(match &looks.bar {
            Some(view) => view(root),
            None => root,
        })
    }
}
