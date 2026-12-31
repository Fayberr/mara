//! Dropdown menus and context menus.

mod bar;
mod look;
mod panel;
mod pointing;
mod shortcut;

use crate::style::hug;
use mara_reactive::{Reactive, Scope, Signal, signal};
use mara_types::{Key, Point, PointerButton, SharedStr};
use mara_ui::{
    Element, Interactive, IntoElement, Overlay, OverlayExt, OverlayHandle, Placement, StyleParts,
    Styled, column, overlay,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub use bar::{MenuBar, MenuTitle, menu_bar};
pub use look::MenuRow;
use look::{Looks, replaces_parts};
pub(crate) use pointing::{TypeAhead, starts_with};

type Flag = Rc<dyn Fn() -> bool>;
type Action = Rc<RefCell<dyn FnMut()>>;
type IconView = Rc<dyn Fn() -> Element>;

/// One choice in a menu. Built by [`menu_item`].
#[derive(Clone)]
pub struct MenuItem {
    label: SharedStr,
    icon: Option<MenuIcon>,
    keys: Option<SharedStr>,
    checked: Option<Flag>,
    disabled: Option<Flag>,
    danger: bool,
    action: Option<Action>,
    submenu: Option<Rc<Vec<Entry>>>,
}

#[derive(Clone)]
enum MenuIcon {
    /// Filled path data on the 16 unit grid of [`icons`](crate::icons).
    Path(&'static str),
    /// Anything the app draws itself.
    View(IconView),
}

impl MenuItem {
    fn is_disabled(&self) -> bool {
        self.disabled.as_ref().is_some_and(|d| d())
    }

    /// An icon before the label, from [`icons`](crate::icons): a path on a
    /// 16 unit grid, filled with the menu's icon color.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(MenuIcon::Path(icon));
        self
    }

    /// Your own icon before the label: any element that fits in 16 by 16,
    /// built each time the menu opens. What takes the text color by itself,
    /// such as a filled `svg_path` or a `picture::icon` drawn with the current
    /// color, gets the menu's icon color.
    ///
    /// ```
    /// use mara_ui::{Styled, svg_path};
    /// use mara_widgets::menu_item;
    /// let item = menu_item("Copy").icon_view(|| {
    ///     svg_path("M7 7h9v9H7Z")
    ///         .view_box(0.0, 0.0, 20.0, 20.0)
    ///         .size(16.0)
    /// });
    /// ```
    pub fn icon_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.icon = Some(MenuIcon::View(Rc::new(move || view().into_element())));
        self
    }

    /// The keyboard shortcut to show. Handling it is up to the app.
    pub fn shortcut(mut self, keys: impl Into<SharedStr>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// Shows a check mark while true. The mark takes the icon's place.
    pub fn checked(mut self, checked: impl Reactive<bool>) -> Self {
        self.checked = Some(Rc::new(move || checked.get()));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = Some(Rc::new(move || disabled));
        self
    }

    pub fn disabled_rx(mut self, disabled: impl Reactive<bool>) -> Self {
        self.disabled = Some(Rc::new(move || disabled.get()));
        self
    }

    /// Marks a destructive choice.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Runs when the item is chosen, after the menu has closed.
    pub fn on_select<R>(mut self, mut run: impl FnMut() -> R + 'static) -> Self {
        self.action = Some(Rc::new(RefCell::new(move || {
            run();
        })));
        self
    }

    /// Makes the item open another menu beside this one.
    pub fn submenu(mut self, items: MenuItems) -> Self {
        self.submenu = Some(Rc::new(items.0));
        self
    }
}

impl std::fmt::Debug for MenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuItem")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// A choice for a menu.
pub fn menu_item(label: impl Into<SharedStr>) -> MenuItem {
    MenuItem {
        label: label.into(),
        icon: None,
        keys: None,
        checked: None,
        disabled: None,
        danger: false,
        action: None,
        submenu: None,
    }
}

#[derive(Clone, Debug)]
enum Entry {
    Item(MenuItem),
    Separator,
    Heading(SharedStr),
}

/// The content of a menu or submenu. Built by [`menu_items`].
#[derive(Clone, Debug, Default)]
pub struct MenuItems(Vec<Entry>);

/// An empty list of menu entries, for submenus.
pub fn menu_items() -> MenuItems {
    MenuItems::default()
}

impl MenuItems {
    pub fn item(mut self, item: MenuItem) -> Self {
        self.0.push(Entry::Item(item));
        self
    }

    /// A line between groups of items.
    pub fn separator(mut self) -> Self {
        self.0.push(Entry::Separator);
        self
    }

    /// A small title over a group of items.
    pub fn heading(mut self, title: impl Into<SharedStr>) -> Self {
        self.0.push(Entry::Heading(title.into()));
        self
    }
}

macro_rules! adds_entries {
    ($type:ident) => {
        impl $type {
            pub fn item(mut self, item: MenuItem) -> Self {
                self.items = self.items.item(item);
                self
            }

            /// A line between groups of items.
            pub fn separator(mut self) -> Self {
                self.items = self.items.separator();
                self
            }

            /// A small title over a group of items.
            pub fn heading(mut self, title: impl Into<SharedStr>) -> Self {
                self.items = self.items.heading(title);
                self
            }
        }

        impl Styled for $type {
            fn style_parts(&mut self) -> &mut StyleParts {
                self.root.style_parts()
            }
        }

        impl std::fmt::Debug for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($type))
                    .field("items", &self.items.0.len())
                    .finish_non_exhaustive()
            }
        }
    };
}

/// A menu that opens from a button. Built by [`menu`].
pub struct Menu {
    root: Element,
    items: MenuItems,
    open: Option<Signal<bool>>,
    looks: Looks,
}
adds_entries!(Menu);
replaces_parts!(Menu);

/// A menu opening below `trigger` when it is clicked, or with the down arrow.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_widgets::{button, menu, menu_item};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let file = menu(button("File"))
///     .item(menu_item("New").shortcut("Ctrl N").on_select(|| println!("new")))
///     .separator()
///     .item(menu_item("Quit"));
/// # });
/// ```
pub fn menu(trigger: impl IntoElement) -> Menu {
    Menu {
        // Clicks bubble here from the trigger, which keeps its own handlers.
        root: hug(trigger.into_element()).focusable(false),
        items: MenuItems::default(),
        open: None,
        looks: Looks::default(),
    }
}

impl Menu {
    /// Shows the menu while `open` is true, to open it from elsewhere too.
    pub fn open(mut self, open: Signal<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl IntoElement for Menu {
    fn into_element(self) -> Element {
        let Menu {
            root,
            items,
            open,
            looks,
        } = self;
        let open = open.unwrap_or_else(|| signal(false));
        let by_key = Rc::new(Cell::new(false));
        let entries = Rc::new(items.0);
        let close: Rc<dyn Fn()> = Rc::new(move || {
            open.set(false);
        });
        let (clicked, pressed, view_key) = (by_key.clone(), by_key.clone(), by_key);
        let options = Overlay::popover()
            .placement(Placement::BottomStart)
            .gap(5.0);
        root.on_click_event(move |e| {
            // Keyboard clicks have no button; they highlight the first item.
            clicked.set(e.button().is_none());
            open.update(|o| *o = !*o);
        })
        .on_key_down(move |e| {
            if e.key().is_some_and(|k| k.key == Key::ArrowDown) && !open.get_untracked() {
                pressed.set(true);
                open.set(true);
                e.prevent_default();
                e.stop_propagation();
            }
        })
        .child(overlay(open, options, move |cx| {
            panel::panel(
                cx,
                entries.clone(),
                close.clone(),
                None,
                view_key.get(),
                None,
                None,
                looks.clone(),
            )
        }))
    }
}

/// Opens `items` as a menu at a point of the window, for widgets that only know their
/// entries once asked. `by_key` highlights the first one.
/// Opens a menu at `at` in the window. Used by the field's spell checker.
pub(crate) fn open_with(
    scope: Scope,
    items: MenuItems,
    options: Overlay,
    by_key: bool,
) -> OverlayHandle {
    open_entries_with(scope, Rc::new(items.0), options, by_key, Looks::default())
}

fn open_entries_with(
    scope: Scope,
    entries: Rc<Vec<Entry>>,
    options: Overlay,
    by_key: bool,
    looks: Looks,
) -> OverlayHandle {
    let handle: Rc<Cell<Option<OverlayHandle>>> = Rc::default();
    let own = handle.clone();
    let close: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(handle) = own.get() {
            handle.close();
        }
    });
    let opened = scope.overlay(options, move |cx| {
        panel::panel(
            cx,
            entries.clone(),
            close.clone(),
            None,
            by_key,
            None,
            None,
            looks.clone(),
        )
    });
    handle.set(Some(opened));
    opened
}

/// An area with a menu on right click. Built by [`context_menu`].
pub struct ContextMenu {
    root: Element,
    items: MenuItems,
    looks: Looks,
}
adds_entries!(ContextMenu);
replaces_parts!(ContextMenu);

/// Opens a menu where `area` is right clicked, or with the menu key or
/// Shift+F10 while something inside has focus.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::text;
/// use mara_widgets::{context_menu, menu_item};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let file = context_menu(text("notes.txt")).item(menu_item("Rename"));
/// # });
/// ```
pub fn context_menu(area: impl IntoElement) -> ContextMenu {
    ContextMenu {
        root: column().child(area),
        items: MenuItems::default(),
        looks: Looks::default(),
    }
}

impl IntoElement for ContextMenu {
    fn into_element(self) -> Element {
        let ContextMenu { root, items, looks } = self;
        let entries = Rc::new(items.0);
        // Menus open in this view's scope, so they go when it does.
        let scope = Scope::current();
        let current: Rc<Cell<Option<OverlayHandle>>> = Rc::default();
        let Some(scope) = scope else {
            return root;
        };
        let source = scope.node_ref();
        let place = Rc::new(Cell::new(None));
        let show = Rc::new(move |at: Point, by_key: bool| {
            if let Some(old) = current.take() {
                old.close();
            }
            let options = Overlay::at(at).direction_from(source);
            let opened = open_entries_with(scope, entries.clone(), options, by_key, looks.clone());
            current.set(Some(opened));
        });
        let (by_key, area) = (show.clone(), place.clone());
        root.on_pointer_down(move |e| {
            if e.button() == Some(PointerButton::Secondary) {
                // Areas inside areas: the innermost wins.
                e.stop_propagation();
                show(e.position(), false);
            }
        })
        .on_key_down(move |e| {
            let wanted = e.key().is_some_and(|k| {
                k.key == Key::ContextMenu || (k.key == Key::Function(10) && k.modifiers.shift)
            });
            if let Some(area) = area.get()
                && wanted
            {
                let area: mara_types::Rect = area;
                let x = if e.is_rtl() {
                    area.right() - 8.0
                } else {
                    area.x + 8.0
                };
                by_key(Point::new(x, area.y + 8.0), true);
                e.prevent_default();
                e.stop_propagation();
            }
        })
        .child(crate::surface::probe(place).node_ref(source))
    }
}
