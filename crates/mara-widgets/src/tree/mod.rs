//! Trees of any size: only the rows in view exist.

mod body;
mod data;
mod drag;
mod row;
mod view;

pub use data::{DropPlace, TreeData, tree_data};
pub use row::TreeRow;

use crate::cursor::{Cursor, Run, run};
use crate::part::{Part, part};
use crate::style::token;
use crate::table::SelectMode;
use crate::theme::use_theme;
use body::{Body, CanDrop, Keys};
use drag::Drag;
use mara_reactive::{Scope, Signal, signal, untrack};
use mara_types::SharedStr;
use mara_ui::{
    BoundsRef, Element, Interactive, IntoElement, Overflow, Role, ScrollExt, StyleParts, Styled,
    column, show, virtual_list,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;

/// The view of a part that wraps elements the tree made.
type Wrap = Option<Rc<dyn Fn(TreeRow, Element) -> Element>>;
type ItemView<T> = Option<Rc<dyn Fn(Scope, Signal<T>) -> Element>>;

/// The views of the parts an app replaced; `None` is the themed look.
#[derive(Default)]
struct Looks {
    row: Wrap,
    toggle: Option<Part<TreeRow>>,
    guide: Option<Part<()>>,
    waiting: Option<Part<()>>,
    empty: Option<Part<()>>,
}

/// A tree over a [`TreeData`]. Built by [`tree`].
pub struct Tree<T, K> {
    root: Element,
    data: TreeData<T, K>,
    name: Rc<dyn Fn(&T) -> String>,
    item: ItemView<T>,
    label: Option<SharedStr>,
    row_height: f32,
    indent: f32,
    guides: bool,
    mode: SelectMode,
    selection: Option<Signal<HashSet<K>>>,
    on_activate: Run<K>,
    on_load: Run<K>,
    on_move: Run<(K, K, DropPlace)>,
    can_drop: CanDrop<K>,
    looks: Looks,
}

impl<T, K> std::fmt::Debug for Tree<T, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tree").finish_non_exhaustive()
    }
}

/// A tree of the nodes in `data`, each row showing `name` unless
/// [`item_view`](Tree::item_view) draws it. The name is also what a screen
/// reader says and what typing jumps to. Give the tree a height.
///
/// Only the rows in view exist. The arrows, Page Up, Page Down, Home and End
/// move; Left closes a node or goes to its parent, Right opens it or goes to
/// its first child; Enter activates, Space toggles the selection.
///
/// ```
/// use mara_reactive::Scope;
/// use mara_ui::Styled;
/// use mara_widgets::{tree, tree_data};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let files = tree_data(cx, |name: &&str| *name);
/// files.add(None, "src");
/// files.add(Some(&"src"), "main.rs");
/// let view = tree(files, |name| name.to_string()).height(300.0);
/// # });
/// ```
pub fn tree<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static>(
    data: TreeData<T, K>,
    name: impl Fn(&T) -> String + 'static,
) -> Tree<T, K> {
    let theme = use_theme();
    Tree {
        root: column()
            .min_width(0.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
            .bg_rx(token(theme, |t| t.colors.surface))
            .border_width(1.0)
            .radius_rx(token(theme, |t| t.radius.md))
            .border_color_rx(token(theme, |t| {
                mara_ui::BorderColors([t.colors.border; 4])
            })),
        data,
        name: Rc::new(name),
        item: None,
        label: None,
        row_height: 28.0,
        indent: 16.0,
        guides: false,
        mode: SelectMode::Single,
        selection: None,
        on_activate: Run::default(),
        on_load: Run::default(),
        on_move: Run::default(),
        can_drop: None,
        looks: Looks::default(),
    }
}

impl<T: 'static, K: 'static> Tree<T, K> {
    /// What a row shows after its indent and open button, instead of the name.
    pub fn item_view<E: IntoElement>(
        mut self,
        view: impl Fn(Scope, Signal<T>) -> E + 'static,
    ) -> Self {
        self.item = Some(Rc::new(move |cx, item| view(cx, item).into_element()));
        self
    }

    /// What a screen reader calls the tree.
    pub fn label(mut self, label: impl Into<SharedStr>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The height of every row in logical pixels, 28 by default.
    pub fn row_height(mut self, height: f32) -> Self {
        if height.is_finite() && height >= 1.0 {
            self.row_height = height;
        }
        self
    }

    /// How far each level is moved in, 16 by default.
    pub fn indent(mut self, indent: f32) -> Self {
        if indent.is_finite() && indent >= 0.0 {
            self.indent = indent;
        }
        self
    }

    /// Draws a line down each level of indent.
    pub fn guides(mut self, guides: bool) -> Self {
        self.guides = guides;
        self
    }

    /// How many rows can be selected, one by default.
    pub fn select_mode(mut self, mode: SelectMode) -> Self {
        self.mode = mode;
        self
    }

    /// Keeps the keys of the selected nodes in `selection`, to read or set.
    pub fn selection(mut self, selection: Signal<HashSet<K>>) -> Self {
        self.selection = Some(selection);
        self
    }

    /// Runs when a row is double clicked or Enter is pressed on it.
    pub fn on_activate<R>(self, mut run: impl FnMut(K) -> R + 'static) -> Self {
        *self.on_activate.borrow_mut() = Some(Box::new(move |key| {
            run(key);
        }));
        self
    }

    /// Runs when a node added with [`TreeData::add_later`] is first shown
    /// open. Answer with [`TreeData::load`], at once or later.
    pub fn on_load<R>(self, mut run: impl FnMut(K) -> R + 'static) -> Self {
        *self.on_load.borrow_mut() = Some(Box::new(move |key| {
            run(key);
        }));
        self
    }

    /// Lets rows be dragged. Runs with the dragged node, the node it was
    /// dropped on and where; [`TreeData::move_to`] does the move.
    pub fn on_move<R>(self, mut run: impl FnMut(K, K, DropPlace) -> R + 'static) -> Self {
        *self.on_move.borrow_mut() = Some(Box::new(move |(source, target, place)| {
            run(source, target, place);
        }));
        self
    }

    /// Says where a dragged node may go; everywhere outside itself by default.
    pub fn can_drop(mut self, ask: impl Fn(&K, &K, DropPlace) -> bool + 'static) -> Self {
        self.can_drop = Some(Rc::new(ask));
        self
    }

    /// Replaces the look of a row. The view gets the element holding the
    /// indent, the open button and the item, and returns a row around it.
    pub fn row_view<E: IntoElement>(
        mut self,
        view: impl Fn(TreeRow, Element) -> E + 'static,
    ) -> Self {
        self.looks.row = Some(Rc::new(move |state, parts| {
            view(state, parts).into_element()
        }));
        self
    }

    /// Replaces the arrow of a node with children. It has a 16 pixel wide
    /// place; the tree gives that place its clicks.
    pub fn toggle_view<E: IntoElement>(mut self, view: impl Fn(TreeRow) -> E + 'static) -> Self {
        self.looks.toggle = Some(part(view));
        self
    }

    /// Replaces the line of one level of indent, and turns guides on.
    pub fn guide_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.looks.guide = Some(part(move |()| view()));
        self.guides = true;
        self
    }

    /// Replaces what stands for children on their way.
    pub fn waiting_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.looks.waiting = Some(part(move |()| view()));
        self
    }

    /// Replaces what a tree without nodes shows.
    pub fn empty_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.looks.empty = Some(part(move |()| view()));
        self
    }
}

impl<T, K> Styled for Tree<T, K> {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl<T, K> Interactive for Tree<T, K> {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

impl<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static> IntoElement for Tree<T, K> {
    fn into_element(self) -> Element {
        let Tree {
            root,
            data,
            name,
            item,
            label,
            row_height,
            indent,
            guides,
            mode,
            selection,
            on_activate,
            on_load,
            on_move,
            can_drop,
            looks,
        } = self;
        let cx = Scope::current().expect("tree requires an active scope");
        let theme = use_theme();
        let item = item.unwrap_or_else(|| {
            let name = name.clone();
            Rc::new(move |_, item: Signal<T>| {
                let name = name.clone();
                mara_ui::text_rx(move || item.with(|item| name(item)))
            })
        });
        let scroll = cx.scroll_handle();
        let pick = Cursor::new(
            cx,
            Keys { data },
            mode,
            selection.unwrap_or_else(|| signal(HashSet::new())),
            scroll,
            row_height,
            on_activate,
        );
        let (focused, reported, list_focus) = (pick.focused, pick.reported, pick.list);
        let body = Rc::new(Body {
            data,
            name,
            item,
            pick,
            looks,
            indent,
            guides,
            on_move,
            can_drop,
            typed: RefCell::default(),
            drag: Drag::new(cx),
            bounds: BoundsRef::default(),
            toggled: Cell::new(false),
            theme,
        });
        let wanted = data.wanted;
        cx.effect(move || {
            if wanted.with(Vec::is_empty) {
                return;
            }
            let mut keys = Vec::new();
            wanted.update(|w| keys = std::mem::take(w));
            untrack(|| {
                for key in keys {
                    run(&on_load, key);
                }
            });
        });
        data.sync();

        let lines = body.clone();
        let (keys, moving, lifting, cancelled) =
            (body.clone(), body.clone(), body.clone(), body.clone());
        let mut list = virtual_list(
            data.shown,
            row_height,
            |row| (row.born, row.waiting),
            move |cx, shown| body::line(&lines, cx, shown),
        )
        .grow(1.0)
        .min_height(0.0)
        .scroll_handle(scroll)
        .focus_handle(list_focus)
        .focusable(true)
        .bounds_into(&body.bounds)
        .role(Role::Tree)
        .aria_active_descendant_rx(move || {
            focused
                .get()
                .then(|| reported.get().and_then(mara_ui::NodeRef::get))
                .flatten()
        })
        .on_focus(move || focused.set(true))
        .on_blur(move || focused.set(false))
        .on_key_down(move |e| keys.keys(e))
        .on_pointer_move(move |e| moving.drag_move(e))
        .on_pointer_up(move |_| lifting.drag_end(true))
        .on_pointer_cancel(move |_| cancelled.drag_end(false));
        if let Some(label) = label {
            list = list.aria_label(label);
        }
        // Made after the list, so that the list has its rows when this runs.
        let keeping = body.clone();
        cx.effect(move || {
            data.shown.with(|_| ());
            untrack(|| keeping.keep_cursor());
        });
        let [scroller, spring] = drag::helpers(&body);
        let nothing = body.looks.empty.clone();
        root.child(list)
            .child(show(
                move || data.shown.is_empty(),
                move |_| match &nothing {
                    Some(view) => view(()),
                    None => view::empty(theme),
                },
            ))
            .child(scroller)
            .child(spring)
    }
}
