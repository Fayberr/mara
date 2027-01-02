//! A row of menus, usually across the top of a window.

use super::look::{Looks, replaces_parts};
use super::{Entry, MenuItems, menu_item, panel, shortcut};
use crate::part::{Part, part};
use crate::style::token;
use crate::theme::{Theme, use_theme};
use mara_reactive::{Scope, Signal, untrack};
use mara_scene::Scene;
use mara_types::{Color, Key, Rect, SharedStr, Size};
use mara_ui::{
    AccessDetail, Align, Element, Event, FocusExt, FocusHandle, Interactive, IntoElement, Leaf,
    LeafCx, Overflow, Overlay, Placement, Role, StyleParts, Styled, column, leaf, row, text,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// The state of one title of a [`menu_bar`], for its view. Reactive.
#[derive(Clone, Debug)]
pub struct MenuTitle {
    title: SharedStr,
    open: Signal<bool>,
    focused: Signal<bool>,
    hovered: Signal<bool>,
}

impl MenuTitle {
    pub fn title(&self) -> SharedStr {
        self.title.clone()
    }

    /// Whether its menu is showing.
    pub fn open(&self) -> bool {
        self.open.get()
    }

    /// Whether it has the focus.
    pub fn focused(&self) -> bool {
        self.focused.get()
    }

    /// Whether the pointer is over it.
    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }
}

/// A row of menus. Built by [`menu_bar`].
pub struct MenuBar {
    root: Element,
    menus: Vec<(SharedStr, MenuItems)>,
    content: Option<Element>,
    title_view: Option<Part<MenuTitle>>,
    collapsed_view: Option<Part<MenuTitle>>,
    bar_view: Option<Rc<dyn Fn(Element) -> Element>>,
    looks: Looks,
}
replaces_parts!(MenuBar);

impl std::fmt::Debug for MenuBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuBar")
            .field("menus", &self.menus.len())
            .finish_non_exhaustive()
    }
}

/// A row of menus. A click opens one; with one open, the pointer and the Left
/// and Right arrows go to its neighbours. Alt on its own or F10 puts the
/// keyboard on the first title, and a second time or Escape gives it back;
/// Down, Enter or Space open a menu. Shortcuts given to items with
/// [`MenuItem::shortcut`] work wherever the focus is inside
/// [`content`](MenuBar::content). A bar too narrow for its titles shows one
/// button that holds them all.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::text;
/// use mara_widgets::{menu_bar, menu_item, menu_items};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let app = menu_bar()
///     .menu(
///         "File",
///         menu_items().item(menu_item("Save").shortcut("Ctrl+S").on_select(|| ())),
///     )
///     .content(text("The document"));
/// # });
/// ```
pub fn menu_bar() -> MenuBar {
    MenuBar {
        root: column().min_width(0.0),
        menus: Vec::new(),
        content: None,
        title_view: None,
        collapsed_view: None,
        bar_view: None,
        looks: Looks::default(),
    }
}

impl MenuBar {
    /// Adds a menu after the ones there are.
    pub fn menu(mut self, title: impl Into<SharedStr>, items: MenuItems) -> Self {
        self.menus.push((title.into(), items));
        self
    }

    /// What lies below the bar, usually the rest of the window. Alt, F10 and
    /// the shortcuts work while the focus is in it, and with no focus at all
    /// when the bar is the view's outermost element.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_element());
        self
    }

    /// Replaces what a title looks like. The bar gives it its clicks and keys.
    pub fn title_view<E: IntoElement>(mut self, view: impl Fn(MenuTitle) -> E + 'static) -> Self {
        self.title_view = Some(part(view));
        self
    }

    /// Replaces the one button of a bar without room for its titles.
    pub fn collapsed_view<E: IntoElement>(
        mut self,
        view: impl Fn(MenuTitle) -> E + 'static,
    ) -> Self {
        self.collapsed_view = Some(part(view));
        self
    }

    /// Replaces the bar itself. The view gets the element with the titles.
    pub fn bar_view<E: IntoElement>(mut self, view: impl Fn(Element) -> E + 'static) -> Self {
        self.bar_view = Some(Rc::new(move |titles| view(titles).into_element()));
        self
    }
}

impl Styled for MenuBar {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

/// What the titles share. The last one is the button of a collapsed bar.
struct Bar {
    /// Whether each title's menu shows.
    open: Vec<Signal<bool>>,
    handles: Vec<FocusHandle>,
    /// How many menus there are, without the collapsed button.
    count: usize,
    collapsed: Signal<bool>,
    /// Whether each title has the keyboard.
    focused: Vec<Signal<bool>>,
    /// The title Tab stops at.
    stop: Signal<usize>,
    /// Whether the open menu starts on its first item.
    by_key: Cell<bool>,
    /// Where the keyboard was when Alt or F10 brought it here.
    before: FocusHandle,
    /// Whether it did, so that Escape and a second Alt give it back.
    entered: Cell<bool>,
    /// The entries of every menu, for their shortcuts.
    menus: Vec<Rc<Vec<Entry>>>,
}

impl Bar {
    fn showing(&self) -> Option<usize> {
        untrack(|| self.open.iter().position(|open| open.get()))
    }

    fn close(&self) {
        for open in &self.open {
            open.set(false);
        }
    }

    fn show(&self, index: usize, by_key: bool) {
        self.by_key.set(by_key);
        for (i, open) in self.open.iter().enumerate() {
            open.set(i == index);
        }
    }

    /// The menu beside `from`, wrapping.
    fn beside(&self, from: usize, forward: bool) -> usize {
        let step = if forward { 1 } else { self.count - 1 };
        (from + step) % self.count.max(1)
    }

    /// Whether the keyboard is in the bar or one of its menus.
    fn inside(&self) -> bool {
        self.showing().is_some() || untrack(|| self.focused.iter().any(|f| f.get()))
    }

    /// Alt or F10: onto the first title, or back to where the keyboard was.
    fn toggle(&self, e: &mut Event) {
        if self.inside() {
            self.leave(e);
        } else if self.count > 0 {
            let first = if untrack(|| self.collapsed.get()) {
                self.count
            } else {
                0
            };
            e.remember_focus(self.before);
            self.entered.set(true);
            e.focus(self.handles[first]);
        }
    }

    /// Closes what is open and gives the keyboard back.
    fn leave(&self, e: &mut Event) {
        let open = self.showing().is_some();
        self.close();
        if self.entered.take() {
            match self.before.get() {
                Some(_) => e.focus(self.before),
                None => e.blur(),
            }
        } else if !open {
            // It came by Tab or a click, so there is no place to go back to.
            e.blur();
        }
    }

    /// An item was chosen: the keyboard goes back before the item's action
    /// runs, so that it acts where the user was and may move the focus on.
    fn done(&self) {
        if self.entered.take() && self.before.get().is_some() {
            mara_ui::focus(self.before);
        }
        self.close();
    }

    /// The keyboard went on by other means: forget where it came from.
    fn forget(&self) {
        self.entered.set(false);
    }

    /// F10, wherever it arrives. Returns whether the event was it.
    fn command_key(&self, e: &mut Event) -> bool {
        let Some(event) = e.key() else {
            return false;
        };
        let m = event.modifiers;
        if event.key != Key::Function(10) || m.shift || m.control || m.alt || m.super_key {
            return false;
        }
        self.toggle(e);
        e.prevent_default();
        e.stop_propagation();
        true
    }

    /// F10 and the shortcuts, for a key that nothing has used.
    fn key(&self, e: &mut Event) {
        if self.command_key(e) || e.default_prevented() {
            return;
        }
        let Some(event) = e.key().cloned() else {
            return;
        };
        if self
            .menus
            .iter()
            .any(|entries| shortcut::run(entries, &event))
        {
            self.close();
            e.prevent_default();
            e.stop_propagation();
        }
    }

    fn released(&self, e: &mut Event) {
        if e.alt_alone() {
            self.toggle(e);
            e.prevent_default();
            e.stop_propagation();
        }
    }
}

fn title_look(theme: Signal<Theme>, state: MenuTitle, content: Element) -> Element {
    let (lit, ringed) = (state.clone(), state);
    row()
        .height_rx(token(theme, |t| t.row(28.0)))
        .padding_x(10.0)
        .align(Align::Center)
        .radius_rx(token(theme, |t| t.radius.sm))
        .bg_rx(move || {
            let (open, hovered) = (lit.open(), lit.hovered());
            theme.with(|t| {
                if open {
                    t.colors.active
                } else if hovered {
                    t.colors.hover
                } else {
                    Color::TRANSPARENT
                }
            })
        })
        .border_width(1.0)
        .border_color_rx(move || {
            let focused = ringed.focused() && !ringed.open();
            theme.with(|t| {
                mara_ui::BorderColors(
                    [if focused {
                        t.colors.focus_ring
                    } else {
                        Color::TRANSPARENT
                    }; 4],
                )
            })
        })
        .child(content)
}

fn bar_look(theme: Signal<Theme>, titles: Element) -> Element {
    row()
        .padding((4.0, 4.0))
        .bg_rx(token(theme, |t| t.colors.surface))
        .border_bottom_rx(move || (1.0, theme.with(|t| t.colors.border)))
        .child(titles.grow(1.0))
}

/// Reports the width of its parent.
struct Width(Signal<f32>);

impl Leaf for Width {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, _out: &mut Scene) {
        let width = rect.width / cx.scale;
        if self.0.try_with(|&seen| (seen - width).abs() > 0.5) == Some(true) {
            self.0.set(width);
        }
    }
}

fn width_of(into: Signal<f32>) -> Element {
    leaf(Width(into), || ())
        .absolute()
        .inset(0.0)
        .pointer_events(false)
}

/// One title with its menu.
fn title(
    bar: &Rc<Bar>,
    theme: Signal<Theme>,
    index: usize,
    name: SharedStr,
    entries: Rc<Vec<Entry>>,
    view: &Option<Part<MenuTitle>>,
    looks: Looks,
) -> Element {
    let cx = Scope::current().expect("menu_bar requires an active scope");
    let open = bar.open[index];
    let state = MenuTitle {
        title: name.clone(),
        open,
        focused: bar.focused[index],
        hovered: cx.signal(false),
    };
    let (focused, hovered) = (state.focused, state.hovered);
    let content = match view {
        Some(view) => view(state.clone()),
        None => {
            let content = text(name.clone()).text_wrap(false);
            title_look(theme, state, content)
        }
    };
    let collapsed_button = index == bar.count;
    let handle = bar.handles[index];
    let stop = bar.stop;
    let (clicked, keys, over) = (bar.clone(), bar.clone(), bar.clone());
    let options = Overlay::popover()
        .placement(Placement::BottomStart)
        .gap(4.0);
    let inside = bar.clone();
    let closing = bar.clone();
    let close: Rc<dyn Fn()> = Rc::new(move || closing.done());
    let (going, unused, released) = (bar.clone(), bar.clone(), bar.clone());
    let go: Box<dyn Fn(bool)> = Box::new(move |forward| {
        let next = going.beside(index, forward);
        going.stop.set(next);
        going.show(next, true);
    });
    let hooks = Rc::new(panel::BarKeys {
        go: (!collapsed_button).then_some(go),
        unused: Box::new(move |e| unused.key(e)),
        released: Box::new(move |e| released.released(e)),
    });
    let panel = move |cx: Scope| {
        panel::panel(
            cx,
            entries.clone(),
            close.clone(),
            None,
            inside.by_key.get(),
            None,
            Some(hooks.clone()),
            looks.clone(),
        )
    };
    // Attached, so that a title may be an element that holds no children.
    options
        .attach(content, open, panel)
        .role(Role::MenuItem)
        .aria_label(name)
        .aria_detail_rx(move || {
            let mut detail = AccessDetail::default();
            detail.expanded = Some(open.get());
            Arc::new(detail)
        })
        .focus_handle(handle)
        .focusable(true)
        .tab_stop_rx(move || collapsed_button || stop.get() == index)
        .on_focus(move || {
            focused.set(true);
            if !collapsed_button {
                stop.set(index);
            }
        })
        .on_blur(move || focused.set(false))
        .on_click_event(move |e| {
            // Keyboard clicks have no button.
            if untrack(|| open.get()) {
                clicked.close();
            } else {
                clicked.show(index, e.button().is_none());
            }
        })
        .on_pointer_enter(move |_| {
            hovered.set(true);
            if !collapsed_button && over.showing().is_some_and(|i| i != index) {
                over.show(index, false);
            }
        })
        .on_pointer_leave(move |_| hovered.set(false))
        .on_key_down(move |e| {
            let Some(key) = e.key().map(|k| k.key.clone()) else {
                return;
            };
            let to = match crate::style::reading_key(&key, e.is_rtl()) {
                // With a menu open, Escape closes that first.
                Key::Escape if keys.entered.get() && keys.showing().is_none() => {
                    keys.leave(e);
                    None
                }
                Key::Tab => {
                    keys.forget();
                    return;
                }
                Key::ArrowDown => {
                    keys.show(index, true);
                    None
                }
                Key::ArrowRight if !collapsed_button => Some(keys.beside(index, true)),
                Key::ArrowLeft if !collapsed_button => Some(keys.beside(index, false)),
                Key::Home if !collapsed_button => Some(0),
                Key::End if !collapsed_button => Some(keys.count - 1),
                _ => return,
            };
            if let Some(to) = to {
                e.focus(keys.handles[to]);
            }
            e.prevent_default();
            e.stop_propagation();
        })
}

impl IntoElement for MenuBar {
    fn into_element(self) -> Element {
        let MenuBar {
            root,
            menus,
            content,
            title_view,
            collapsed_view,
            bar_view,
            looks,
        } = self;
        let cx = Scope::current().expect("menu_bar requires an active scope");
        let theme = use_theme();
        let count = menus.len();
        let natural = cx.signal(0.0_f32);
        let room = cx.signal(0.0_f32);
        let collapsed = cx.signal(false);
        cx.effect(move || {
            let (natural, room) = (natural.get(), room.get());
            let narrow = room > 0.0 && natural > room + 0.5;
            if untrack(|| collapsed.get()) != narrow {
                collapsed.set(narrow);
            }
        });
        let menus: Vec<(SharedStr, Rc<Vec<Entry>>)> = menus
            .into_iter()
            .map(|(name, items)| (name, Rc::new(items.0)))
            .collect();
        let bar = Rc::new(Bar {
            open: (0..=count).map(|_| cx.signal(false)).collect(),
            handles: (0..=count).map(|_| cx.focus_handle()).collect(),
            count,
            collapsed,
            focused: (0..=count).map(|_| cx.signal(false)).collect(),
            stop: cx.signal(0),
            by_key: Cell::new(false),
            before: cx.focus_handle(),
            entered: Cell::new(false),
            menus: menus.iter().map(|(_, entries)| entries.clone()).collect(),
        });
        // What is open belongs to the other layout.
        let closing = bar.clone();
        cx.effect(move || {
            collapsed.get();
            untrack(|| closing.close());
        });

        let titles: Vec<Element> = menus
            .iter()
            .enumerate()
            .map(|(index, (name, entries))| {
                title(
                    &bar,
                    theme,
                    index,
                    name.clone(),
                    entries.clone(),
                    &title_view,
                    looks.clone(),
                )
                .shrink(0.0)
            })
            .collect();
        // One menu holding all of them, for a bar without room.
        let all: Vec<Entry> = menus
            .iter()
            .map(|(name, entries)| {
                let inner = MenuItems(entries.to_vec());
                Entry::Item(menu_item(name.clone()).submenu(inner))
            })
            .collect();
        let button = title(
            &bar,
            theme,
            count,
            SharedStr::from_static("Menu"),
            Rc::new(all),
            &collapsed_view,
            looks,
        );
        let strip = row()
            .shrink(0.0)
            .gap(2.0)
            .visible_rx(move || !collapsed.get())
            .children(titles)
            .child(width_of(natural));
        let held = column()
            .min_width(0.0)
            .overflow(Overflow::Hidden)
            .align(Align::Start)
            .role(Role::MenuBar)
            .child(strip)
            .child(width_of(room))
            .child(mara_ui::show(collapsed, {
                let button = Cell::new(Some(button));
                move |_| {
                    column()
                        .absolute()
                        .start(0.0)
                        .top(0.0)
                        .children(button.take())
                }
            }));
        let bar_element = match &bar_view {
            Some(view) => view(held),
            None => bar_look(theme, held),
        };

        let (commands, released, pressing) = (bar.clone(), bar.clone(), bar.clone());
        root.child(bar_element.shrink(0.0))
            .child(content.map(|content| {
                content
                    .grow(1.0)
                    .min_height(0.0)
                    // A press out there takes the keyboard elsewhere.
                    .on_pointer_down_capture(move |_| pressing.forget())
            }))
            .on_key_down(move |e| commands.key(e))
            .on_key_up(move |e| released.released(e))
    }
}
