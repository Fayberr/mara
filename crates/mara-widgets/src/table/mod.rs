//! Tables of any length: only the rows in view exist.

mod body;
mod column;
mod header;
mod state;
mod view;

pub use column::{Column, ColumnWidth, table_column};
pub use state::{TableGrip, TableHeader, TableRow};

use crate::cursor::Run;
use crate::part::{Part, part};
use crate::style::token;
use crate::theme::use_theme;
use column::{Limit, sanitize, solve};
use mara_reactive::{Memo, Scope, Signal, memo, signal};
use mara_scene::Scene;
use mara_types::{Rect, Size};
use mara_ui::{
    AccessDetail, BoundsRef, Element, Interactive, IntoElement, Leaf, LeafCx, ListSignal, Overflow,
    Role, ScrollExt, ScrollHandle, StyleParts, Styled, column, show,
};
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

/// The room left and right of a cell's content.
const PAD: f32 = 10.0;

/// Which way a column is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// How many rows can be selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectMode {
    None,
    #[default]
    Single,
    /// Also Ctrl+click, Shift+click, Shift with the arrows and Ctrl+A.
    Multiple,
}

type Sorting = Signal<Option<(usize, SortDirection)>>;
/// What names a row for screen readers.
type Label<T> = Option<Rc<dyn Fn(&T) -> String>>;
/// The view of a part that wraps elements the table made.
type Wrap<S> = Option<Rc<dyn Fn(S, Element) -> Element>>;

/// A table over a [`ListSignal`]. Built by [`table`].
pub struct Table<T, K> {
    root: Element,
    rows: ListSignal<T>,
    key: Rc<dyn Fn(&T) -> K>,
    columns: Vec<Column<T>>,
    row_height: f32,
    header_height: f32,
    frozen: usize,
    mode: SelectMode,
    selection: Option<Signal<HashSet<K>>>,
    sorting: Option<Sorting>,
    order: Option<Signal<Vec<usize>>>,
    widths: Option<Signal<Vec<ColumnWidth>>>,
    on_sort: Run<(usize, SortDirection)>,
    on_activate: Run<K>,
    row_label: Label<T>,
    looks: Looks,
}

/// The views of the parts an app replaced; `None` is the themed look.
#[derive(Default)]
struct Looks {
    row: Wrap<TableRow>,
    header: Option<Part<TableHeader>>,
    bar: Wrap<bool>,
    grip: Option<Part<TableGrip>>,
    empty: Option<Part<()>>,
}

impl<T, K> std::fmt::Debug for Table<T, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Table")
            .field("columns", &self.columns.len())
            .finish_non_exhaustive()
    }
}

/// A table with one row for each item of `rows`, told apart by `key`. Add
/// columns with [`Table::column`] and give the table a height.
///
/// The header stays in place while the rows scroll, and everything scrolls
/// sideways when the columns are wider than the table. What a frame costs
/// depends on the rows in view, not on how many there are. For some rows of
/// text or a form, `mara_ui::cell_table` is simpler: its columns are as wide
/// as their content.
///
/// ```
/// use mara_reactive::{Scope, Signal};
/// use mara_ui::{ListExt, Styled, text_rx};
/// use mara_widgets::{table, table_column};
/// let cx = Scope::new_root();
/// # mara_reactive::with_owner(cx, || {
/// let files = cx.list_signal((0..100_000_u32).collect());
/// let view = table(files, |&id| id)
///     .column(table_column("Name", |_, id: Signal<u32>| {
///         text_rx(move || format!("file {}", id.get()))
///     }))
///     .height(400.0);
/// # });
/// ```
pub fn table<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static>(
    rows: ListSignal<T>,
    key: impl Fn(&T) -> K + 'static,
) -> Table<T, K> {
    let theme = use_theme();
    Table {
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
        rows,
        key: Rc::new(key),
        columns: Vec::new(),
        row_height: 30.0,
        header_height: 30.0,
        frozen: 0,
        mode: SelectMode::Single,
        selection: None,
        sorting: None,
        order: None,
        widths: None,
        on_sort: Run::default(),
        on_activate: Run::default(),
        row_label: None,
        looks: Looks::default(),
    }
}

impl<T: 'static, K: 'static> Table<T, K> {
    /// Adds a column after the ones there are. Its number, from 0, is how the
    /// table names it: in `order`, `widths` and `on_sort`.
    pub fn column(mut self, column: Column<T>) -> Self {
        self.columns.push(column);
        self
    }

    /// The height of every row in logical pixels, 30 by default.
    pub fn row_height(mut self, height: f32) -> Self {
        if height.is_finite() && height >= 1.0 {
            self.row_height = height;
        }
        self
    }

    /// The height of the header in logical pixels, 30 by default.
    pub fn header_height(mut self, height: f32) -> Self {
        if height.is_finite() && height >= 0.0 {
            self.header_height = height;
        }
        self
    }

    /// Keeps the first `columns` in place while the others scroll sideways.
    pub fn frozen(mut self, columns: usize) -> Self {
        self.frozen = columns;
        self
    }

    /// How many rows can be selected, one by default.
    pub fn select_mode(mut self, mode: SelectMode) -> Self {
        self.mode = mode;
        self
    }

    /// Keeps the keys of the selected rows in `selection`, to read or set.
    pub fn selection(mut self, selection: Signal<HashSet<K>>) -> Self {
        self.selection = Some(selection);
        self
    }

    /// Keeps the sorted column and direction in `sorting`, to read or set.
    pub fn sorting(mut self, sorting: Signal<Option<(usize, SortDirection)>>) -> Self {
        self.sorting = Some(sorting);
        self
    }

    /// Keeps the numbers of the columns, left to right, in `order`.
    pub fn order(mut self, order: Signal<Vec<usize>>) -> Self {
        self.order = Some(order);
        self
    }

    /// Keeps the width of each column, by its number, in `widths`: read it to
    /// save a layout, set it to restore one.
    pub fn widths(mut self, widths: Signal<Vec<ColumnWidth>>) -> Self {
        self.widths = Some(widths);
        self
    }

    /// Runs when the user asks to sort by a column. The table shows the arrow;
    /// sorting the list is up to the app.
    pub fn on_sort<R>(self, mut run: impl FnMut(usize, SortDirection) -> R + 'static) -> Self {
        *self.on_sort.borrow_mut() = Some(Box::new(move |(column, direction)| {
            run(column, direction);
        }));
        self
    }

    /// Runs when a row is double clicked or Enter is pressed on it.
    pub fn on_activate<R>(self, mut run: impl FnMut(K) -> R + 'static) -> Self {
        *self.on_activate.borrow_mut() = Some(Box::new(move |key| {
            run(key);
        }));
        self
    }

    /// Names a row for screen readers.
    pub fn row_label(mut self, label: impl Fn(&T) -> String + 'static) -> Self {
        self.row_label = Some(Rc::new(label));
        self
    }

    /// Replaces the look of a row. The view gets the element holding the cells
    /// and returns a row around it. With frozen columns it is called once for
    /// the frozen part and once for the rest.
    pub fn row_view<E: IntoElement>(
        mut self,
        view: impl Fn(TableRow, Element) -> E + 'static,
    ) -> Self {
        self.looks.row = Some(Rc::new(move |state, cells| {
            view(state, cells).into_element()
        }));
        self
    }

    /// Replaces the bar behind the headers. The view gets whether it holds the
    /// frozen columns, and the element with the headers.
    pub fn header_bar_view<E: IntoElement>(
        mut self,
        view: impl Fn(bool, Element) -> E + 'static,
    ) -> Self {
        self.looks.bar = Some(Rc::new(move |frozen, titles| {
            view(frozen, titles).into_element()
        }));
        self
    }

    /// Replaces what a header shows. The table gives the header its clicks,
    /// keys and dragging.
    pub fn header_view<E: IntoElement>(
        mut self,
        view: impl Fn(TableHeader) -> E + 'static,
    ) -> Self {
        self.looks.header = Some(part(view));
        self
    }

    /// Replaces the handle that resizes a column, at the right edge of its
    /// header. It is 8 logical pixels wide.
    pub fn grip_view<E: IntoElement>(mut self, view: impl Fn(TableGrip) -> E + 'static) -> Self {
        self.looks.grip = Some(part(view));
        self
    }

    /// Replaces what a table without rows shows.
    pub fn empty_view<E: IntoElement>(mut self, view: impl Fn() -> E + 'static) -> Self {
        self.looks.empty = Some(part(move |()| view()));
        self
    }
}

impl<T, K> Styled for Table<T, K> {
    fn style_parts(&mut self) -> &mut StyleParts {
        self.root.style_parts()
    }
}

impl<T, K> Interactive for Table<T, K> {
    fn element_mut(&mut self) -> &mut Element {
        self.root.element_mut()
    }
}

/// Where the columns are, for header and rows alike.
#[derive(Clone, Debug, PartialEq)]
struct Columns {
    /// The numbers of the columns, left to right.
    order: Vec<usize>,
    /// The width of each column, by number.
    widths: Vec<f32>,
    /// How wide a row is: all columns, and at least the view.
    row: f32,
}

/// What the header and the rows of one table share.
struct Grid {
    columns: Memo<Columns>,
    frozen: usize,
    order: Signal<Vec<usize>>,
    widths: Signal<Vec<ColumnWidth>>,
    declared: Vec<ColumnWidth>,
    limits: Vec<Limit>,
    /// The widest content seen in each column.
    fit: Vec<Signal<f32>>,
    /// Raised to measure content again.
    measure: Signal<u32>,
    scroll: ScrollHandle,
    /// How far the columns are scrolled sideways.
    across: Memo<f32>,
    bounds: BoundsRef,
}

impl Grid {
    /// The columns that stay in place, or the ones that scroll. Reactive.
    fn group(&self, frozen: bool) -> Vec<usize> {
        self.columns.with(|c| {
            let split = self.frozen.min(c.order.len());
            let (held, rest) = c.order.split_at(split);
            if frozen { held } else { rest }.to_vec()
        })
    }

    /// Where a column is, from the left. Reactive.
    fn position(&self, column: usize) -> usize {
        self.columns
            .with(|c| c.order.iter().position(|&i| i == column).unwrap_or(0))
    }

    /// How wide the frozen columns are together. Reactive.
    fn held_width(&self) -> f32 {
        self.columns.with(|c| {
            c.order
                .iter()
                .take(self.frozen)
                .map(|&i| c.widths.get(i).copied().unwrap_or(0.0))
                .sum()
        })
    }

    fn width_of(&self, column: usize) -> f32 {
        self.columns
            .with(|c| c.widths.get(column).copied().unwrap_or(0.0))
    }

    /// Gives a column a fixed width, within its limits.
    fn resize(&self, column: usize, width: f32) {
        let Some(limit) = self.limits.get(column) else {
            return;
        };
        let mut widths = self.widths.get_untracked();
        widths.resize(self.declared.len(), ColumnWidth::Share(1.0));
        let next = ColumnWidth::Px(limit.clamp(width).round());
        if widths[column] != next {
            widths[column] = next;
            self.widths.set(widths);
        }
    }

    /// Back to the declared width; content is measured again.
    fn refit(&self, column: usize) {
        let Some(&declared) = self.declared.get(column) else {
            return;
        };
        let mut widths = self.widths.get_untracked();
        widths.resize(self.declared.len(), ColumnWidth::Share(1.0));
        widths[column] = declared;
        self.widths.set(widths);
        if let Some(fit) = self.fit.get(column) {
            fit.set(0.0);
            self.measure.update(|n| *n = n.wrapping_add(1));
        }
    }

    /// Scrolls sideways so that a scrolling column shows whole.
    fn reveal(&self, column: usize) {
        let (left, width) = self.columns.with_untracked(|c| {
            let left: f32 = c
                .order
                .iter()
                .take_while(|&&i| i != column)
                .map(|&i| c.widths.get(i).copied().unwrap_or(0.0))
                .sum();
            (left, c.widths.get(column).copied().unwrap_or(0.0))
        });
        let held = mara_reactive::untrack(|| self.held_width());
        let info = mara_reactive::untrack(|| self.scroll.info());
        // Frozen columns are always in view.
        if left < held {
            return;
        }
        let x = if left - info.offset.x < held {
            left - held
        } else if left + width - info.offset.x > info.viewport.width {
            (left + width - info.viewport.width).min(left - held)
        } else {
            return;
        };
        self.scroll
            .jump_to(mara_types::Point::new(x, info.offset.y));
    }

    /// An element measuring its parent's width for a content column.
    fn gauge(&self, column: usize) -> Option<Element> {
        let fit = *self.fit.get(column)?;
        let measure = self.measure;
        Some(
            mara_ui::leaf(Gauge(fit), move || {
                measure.get();
            })
            .absolute()
            .inset(0.0)
            .pointer_events(false),
        )
    }

    /// Whether a column's width follows its content. Reactive.
    fn by_content(&self, column: usize) -> bool {
        self.widths
            .with(|w| w.get(column).or(self.declared.get(column)) == Some(&ColumnWidth::Content))
    }
}

struct Gauge(Signal<f32>);

impl Leaf for Gauge {
    fn measure(&mut self, _cx: &mut LeafCx<'_>, _width: Option<f32>) -> Size {
        Size::ZERO
    }

    fn paint(&mut self, cx: &mut LeafCx<'_>, rect: Rect, _out: &mut Scene) {
        let width = rect.width / cx.scale + 2.0 * PAD;
        if self.0.try_with(|&seen| width > seen + 0.5) == Some(true) {
            self.0.set(width);
        }
    }
}

impl<T: Clone + PartialEq + 'static, K: Clone + Hash + Eq + 'static> IntoElement for Table<T, K> {
    fn into_element(self) -> Element {
        let Table {
            root,
            rows,
            key,
            columns,
            row_height,
            header_height,
            frozen,
            mode,
            selection,
            sorting,
            order,
            widths,
            on_sort,
            on_activate,
            row_label,
            looks,
        } = self;
        let cx = Scope::current().expect("table requires an active scope");
        let count = columns.len();
        let declared: Vec<ColumnWidth> = columns.iter().map(|c| c.width).collect();
        let limits: Vec<Limit> = columns
            .iter()
            .map(|c| Limit {
                min: c.min,
                max: c.max,
            })
            .collect();
        let order = order.unwrap_or_else(|| signal((0..count).collect()));
        let widths = widths.unwrap_or_else(|| signal(declared.clone()));
        let fit: Vec<Signal<f32>> = (0..count).map(|_| cx.signal(0.0)).collect();
        let scroll = cx.scroll_handle();
        let viewport = memo(move || scroll.info().viewport.width);
        let across = memo(move || scroll.info().offset.x);

        let (fits, wants, keep) = (fit.clone(), declared.clone(), limits.clone());
        let solved = memo(move || {
            let order = order.with(|o| sanitize(o, count));
            let wanted: Vec<ColumnWidth> = widths.with(|w| {
                wants
                    .iter()
                    .enumerate()
                    .map(|(i, &fallback)| w.get(i).copied().unwrap_or(fallback))
                    .collect()
            });
            let fit: Vec<f32> = fits.iter().map(|f| f.get()).collect();
            let widths = solve(&wanted, &keep, &fit, viewport.get());
            let total: f32 = widths.iter().sum();
            Columns {
                order,
                row: total.max(viewport.get()),
                widths,
            }
        });
        let grid = Rc::new(Grid {
            columns: solved,
            frozen,
            order,
            widths,
            declared,
            limits,
            fit,
            measure: cx.signal(0),
            scroll,
            across,
            bounds: BoundsRef::default(),
        });
        let columns = Rc::new(columns);
        let looks = Rc::new(looks);
        let head = header::header(
            header::Head {
                grid: grid.clone(),
                sorting: sorting.unwrap_or_else(|| signal(None)),
                on_sort,
                height: header_height,
            },
            columns.clone(),
            looks.clone(),
        );
        let body = body::body(
            body::Body {
                grid: grid.clone(),
                rows,
                key,
                height: row_height,
                mode,
                selection: selection.unwrap_or_else(|| signal(HashSet::new())),
                on_activate,
                label: row_label,
            },
            columns,
            looks.clone(),
        );
        let theme = use_theme();
        let nothing = looks.empty.clone();
        let shape = grid.clone();
        root.role(Role::Table)
            .aria_detail_rx(move || {
                let mut detail = AccessDetail::default();
                // The header is the first row.
                detail.row_count = Some(rows.with(|rows| rows.len()) + 1);
                detail.column_count = Some(shape.columns.with(|c| c.order.len()));
                Arc::new(detail)
            })
            .bounds_into(&grid.bounds)
            .child(head)
            .child(body)
            .child(show(
                move || rows.is_empty(),
                move |_| match &nothing {
                    Some(view) => view(()),
                    None => view::empty(theme),
                },
            ))
    }
}
