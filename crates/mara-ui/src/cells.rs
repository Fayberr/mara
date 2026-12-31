//! Tables whose columns are as wide as their content: which column and row each cell takes, the
//! lines between cells, and the boxes of the rows.
//!
//! Taffy sizes the columns: it sees the cells of all rows as items of one grid. The rows are
//! real elements around their cells for everything else, such as painting, input and screen
//! readers, and get their boxes from where the cells ended up.

use crate::element::{BoxLayout, Element, Kind};
use crate::style::Computed;
use crate::tree::{NodeId, NodeKind, Tree};
use mara_types::Color;
use rustc_hash::FxHashMap;
use taffy::geometry::Line;
use taffy::style as ts;
use taffy::style::AlignItemsKeyword;

mod layout;

/// Rows of cells whose columns are as wide as their content needs. Its children are
/// [`cell_row`]s and [`header_row`]s; any other child gets a line of its own across all columns.
///
/// - Columns share the room that is left. With [`grid_columns`](crate::Styled::grid_columns)
///   they are fixed, weighted ([`fr`](crate::fr)) or limited
///   ([`track_between`](crate::track_between), [`track_up_to`](crate::track_up_to)).
/// - A cell takes several columns or rows with `.grid_column(grid_span(2))` and
///   `.grid_row(grid_span(2))`. It always fills its place, so its background does too.
/// - [`cell_lines`](crate::Styled::cell_lines) draws one line between neighbours, never two.
/// - [`align`](crate::Styled::align) says where what is in the cells stands vertically.
///
/// Every cell exists, so this is for text and forms of up to some hundred rows. For large data
/// use the `table` control of `mara-widgets`, which only keeps the rows in view.
///
/// ```
/// use mara_ui::prelude::*;
/// let line = Color::hex(0xcbd5e1);
/// let prices = cell_table()
///     .cell_lines(1.0, line)
///     .child(header_row().child("Item").child("Price"))
///     .child(cell_row().child("Tea").child(text("2.40").text_align(TextAlign::End)))
///     .child(cell_row().child(text("Closed on Sundays").grid_column(grid_span(2))));
/// ```
pub fn cell_table() -> Element {
    Element::new(Kind::Box(BoxLayout::Table))
}

/// A row of a [`cell_table`]. Each child is a cell, whatever element it is. The background of
/// the row lies behind its cells; borders and padding belong to the cells.
pub fn cell_row() -> Element {
    Element::new(Kind::Box(BoxLayout::CellRow))
}

/// Like [`cell_row`], for the titles of the columns: screen readers announce its cells as column
/// headers. With `.sticky_top(0.0)` it stays in view while the rows scroll.
pub fn header_row() -> Element {
    Element::new(Kind::Box(BoxLayout::HeaderRow))
}

/// The lines between the cells of a table, see [`cell_lines`](crate::Styled::cell_lines).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CellLines {
    pub width: f32,
    pub color: Color,
}

/// What a parent does with the style of its children.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Within {
    Other,
    Stack,
    /// A cell table, or one of its rows.
    Cells,
}

impl Within {
    pub fn of(kind: &NodeKind) -> Self {
        match kind {
            NodeKind::Box(BoxLayout::Stack) => Self::Stack,
            NodeKind::Box(BoxLayout::Table | BoxLayout::CellRow | BoxLayout::HeaderRow) => {
                Self::Cells
            }
            _ => Self::Other,
        }
    }
}

/// Width and color of a line. Without a color it is that of the text.
type Edge = (f32, Option<Color>);

const TOP: usize = 0;
const RIGHT: usize = 1;
const BOTTOM: usize = 2;
const LEFT: usize = 3;

/// What the style of a cell asks for.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    /// Counted from 0.
    column: Option<usize>,
    columns: usize,
    rows: usize,
    /// Top, right, bottom, left.
    edges: [Edge; 4],
    /// Held at an edge while its row scrolls past.
    sticks: bool,
    out_of_flow: bool,
}

/// What its table gives a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Given {
    pub column: usize,
    pub row: usize,
    columns: usize,
    rows: usize,
    /// In place of its own borders, where the table draws lines.
    edges: Option<[Edge; 4]>,
    align: ts::AlignItems,
    /// Not in a row, but a line of its own.
    pub whole: bool,
}

#[derive(Default)]
pub(crate) struct Cell {
    asked: Option<Asked>,
    pub given: Option<Given>,
}

/// A row, and which of the table's cells are in it.
struct RowBox {
    id: NodeId,
    cells: std::ops::Range<usize>,
}

#[derive(Default)]
struct Table {
    /// Of all rows, in the order of the code. What Taffy sees as the children of the table.
    cells: Vec<NodeId>,
    rows: Vec<RowBox>,
    /// Rows, columns.
    size: (usize, usize),
    /// Some cell reaches into the rows below its own.
    spans_rows: bool,
}

#[derive(Default)]
pub(crate) struct Tables {
    /// Cells came, went or ask for something else.
    pub stale: bool,
    pub cells: FxHashMap<NodeId, Cell>,
    tables: FxHashMap<NodeId, Table>,
}

impl Tables {
    pub fn remove(&mut self, id: NodeId) {
        if !self.tables.is_empty() {
            self.cells.remove(&id);
            self.tables.remove(&id);
        }
    }

    pub fn any(&self) -> bool {
        !self.tables.is_empty()
    }

    /// Rows and columns of a table.
    pub fn size(&self, id: NodeId) -> Option<(usize, usize)> {
        Some(self.tables.get(&id)?.size)
    }

    /// Whether later rows have to be painted first, so that their backgrounds do not cover the
    /// cells that reach down into them.
    pub fn paints_backwards(&self, id: NodeId) -> bool {
        self.tables.get(&id).is_some_and(|table| table.spans_rows)
    }
}

fn pixels(raw: ts::CompactLength) -> f32 {
    match raw.tag() {
        ts::CompactLength::LENGTH_TAG => raw.value(),
        _ => 0.0,
    }
}

fn borders(style: &Computed) -> [Edge; 4] {
    let (border, colors) = (style.layout.border, style.paint.border_colors);
    [
        (pixels(border.top.into_raw()), colors[TOP]),
        (pixels(border.right.into_raw()), colors[RIGHT]),
        (pixels(border.bottom.into_raw()), colors[BOTTOM]),
        (pixels(border.left.into_raw()), colors[LEFT]),
    ]
}

/// The line number and the length an item asks for on one axis.
fn placement(line: &Line<ts::GridPlacement>) -> (Option<usize>, usize) {
    use ts::GridPlacement as P;
    let number = |place: &P| match place {
        P::Line(line) => usize::try_from(line.as_i16() - 1).ok(),
        _ => None,
    };
    let start = number(&line.start);
    let length = match (&line.start, &line.end) {
        (_, P::Span(n)) | (P::Span(n), _) => usize::from(*n),
        _ => number(&line.end)
            .zip(start)
            .map_or(1, |(end, start)| end.saturating_sub(start)),
    };
    (start, length.max(1))
}

fn line_from(start: usize, length: usize) -> Line<ts::GridPlacement> {
    use taffy::style_helpers::TaffyGridLine;
    let line = |at: usize| ts::GridPlacement::from_line_index((at + 1).min(9000) as i16);
    Line {
        start: line(start),
        end: line(start + length),
    }
}

impl Asked {
    fn of(style: &Computed) -> Self {
        let (column, columns) = placement(&style.layout.grid_column);
        let (_, rows) = placement(&style.layout.grid_row);
        Self {
            column,
            columns,
            rows,
            edges: borders(style),
            sticks: style.paint.sticky().is_some(),
            out_of_flow: style.layout.position.is_out_of_flow(),
        }
    }
}

impl Cell {
    /// Notes what the cell asks for. Returns whether that is news.
    pub fn note(&mut self, style: &Computed) -> bool {
        let asked = Some(Asked::of(style));
        let news = self.asked != asked;
        self.asked = asked;
        news
    }

    /// Puts what the table gives into the style of the cell.
    pub fn apply(&self, kind: &NodeKind, style: &mut Computed) {
        let Some(given) = &self.given else { return };
        if style.layout.position.is_out_of_flow() {
            return;
        }
        if let Some(edges) = given.edges {
            let width = |side: usize| ts::LengthPercentage::length(edges[side].0);
            style.layout.border = taffy::geometry::Rect {
                left: width(LEFT),
                right: width(RIGHT),
                top: width(TOP),
                bottom: width(BOTTOM),
            };
            let colors = edges.map(|(_, color)| color);
            if style.paint.border_colors != colors {
                style.paint.border_colors = colors;
            }
        }
        let layout = &mut *style.layout;
        layout.grid_column = line_from(given.column, given.columns);
        layout.grid_row = line_from(given.row, given.rows);
        let fills = matches!(kind, NodeKind::Box(_) | NodeKind::Text(_));
        if !fills {
            return;
        }
        // The box fills the place, so what is in it moves instead.
        let align = layout.align_self.unwrap_or(given.align);
        layout.align_self = Some(ts::AlignItems::STRETCH);
        layout.justify_self = Some(ts::AlignItems::STRETCH);
        // A size is the least the column or the row gets.
        for (size, least) in [
            (&mut layout.size.width, &mut layout.min_size.width),
            (&mut layout.size.height, &mut layout.min_size.height),
        ] {
            let raw = size.into_raw();
            if raw.tag() == ts::CompactLength::LENGTH_TAG {
                *size = ts::Dimension::auto();
                if least.into_raw().is_auto() {
                    *least = ts::LengthPercentageAuto::length(raw.value());
                }
            }
        }
        let content = match align.keyword() {
            AlignItemsKeyword::Center => ts::AlignContent::CENTER,
            AlignItemsKeyword::End => ts::AlignContent::END,
            _ => return,
        };
        match kind {
            NodeKind::Box(BoxLayout::Row) if layout.align_items == ts::AlignItems::NORMAL => {
                layout.align_items = align;
            }
            NodeKind::Box(BoxLayout::Column | BoxLayout::ByWidth | BoxLayout::BySize)
                if layout.justify_content == ts::AlignContent::NORMAL =>
            {
                layout.justify_content = content;
            }
            NodeKind::Box(BoxLayout::Grid | BoxLayout::Stack | BoxLayout::Table)
                if layout.align_content == ts::AlignContent::NORMAL =>
            {
                layout.align_content = content;
            }
            _ => {}
        }
    }
}

/// One cell while its table is worked out.
struct Spot {
    id: NodeId,
    asked: Asked,
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
    /// Its row is held in view, so it keeps the line below it.
    held: bool,
    whole: bool,
}

/// Which spot covers each place, as an index and one more.
struct Plan {
    columns: usize,
    taken: Vec<Vec<usize>>,
}

impl Plan {
    fn at(&self, row: usize, column: usize) -> usize {
        let row = self.taken.get(row).map_or(&[][..], Vec::as_slice);
        row.get(column).copied().unwrap_or(0)
    }

    fn free(&self, row: usize, column: usize, columns: usize) -> bool {
        (column..column + columns).all(|at| self.at(row, at) == 0)
    }

    fn take(&mut self, spot: &Spot, index: usize) {
        let end = spot.column + spot.columns;
        self.columns = self.columns.max(end);
        for row in self.taken.iter_mut().skip(spot.row).take(spot.rows) {
            if row.len() < end {
                row.resize(end, 0);
            }
            for place in &mut row[spot.column..end] {
                if *place == 0 {
                    *place = index + 1;
                }
            }
        }
    }

    /// The spots along one edge of a spot, each once, and whether some place there is empty.
    fn beside(&self, places: impl Iterator<Item = (usize, usize)>) -> Vec<usize> {
        let mut found = Vec::new();
        for (row, column) in places {
            match self.at(row, column) {
                0 => {}
                index if found.last() == Some(&(index - 1)) => {}
                index => found.push(index - 1),
            }
        }
        found
    }
}

/// How many columns a cell can take at most.
const MOST: usize = 1000;

impl Tree {
    /// Gives every cell its place and its lines. Returns whether any has to be styled again.
    pub(crate) fn place_cells(&mut self) -> bool {
        self.tables.stale = false;
        let tables: Vec<NodeId> = self
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.kind, NodeKind::Box(BoxLayout::Table)))
            .map(|(id, _)| id)
            .collect();
        let mut changed = false;
        for id in tables {
            changed |= self.place_table(id);
        }
        changed
    }

    fn place_table(&mut self, id: NodeId) -> bool {
        let mut table = Table::default();
        let mut spots: Vec<Spot> = Vec::new();
        let children = self.nodes[id].layout_children.clone();
        let mut plan = Plan {
            columns: 0,
            taken: Vec::new(),
        };
        let asked = |tables: &Tables, id| tables.cells.get(&id).and_then(|c| c.asked.clone());
        let mut lines = Vec::new();
        for child in children {
            let Some(node) = self.nodes.get(child) else {
                continue;
            };
            let first = table.cells.len();
            let is_row = matches!(Within::of(&node.kind), Within::Cells)
                && !matches!(node.kind, NodeKind::Box(BoxLayout::Table));
            if is_row {
                table.cells.extend_from_slice(&node.layout_children);
            } else {
                table.cells.push(child);
            }
            let cells: Vec<_> = table.cells[first..]
                .iter()
                .filter_map(|&cell| Some((cell, asked(&self.tables, cell)?)))
                .filter(|(_, asked)| !asked.out_of_flow)
                .collect();
            if is_row {
                table.rows.push(RowBox {
                    id: child,
                    cells: first..table.cells.len(),
                });
            } else if cells.is_empty() {
                continue;
            }
            lines.push((is_row, node.computed.paint.sticky().is_some(), cells));
        }
        plan.taken = vec![Vec::new(); lines.len()];
        for (row, (is_row, held, cells)) in lines.into_iter().enumerate() {
            let mut column = 0;
            for (id, asked) in cells {
                let columns = asked.columns.min(MOST);
                match asked.column {
                    Some(at) if is_row => column = at.min(MOST),
                    _ => {
                        while is_row && !plan.free(row, column, columns) {
                            column += 1;
                        }
                    }
                }
                let spot = Spot {
                    id,
                    row,
                    column,
                    rows: asked.rows.min(plan.taken.len() - row),
                    columns,
                    held,
                    whole: !is_row,
                    asked,
                };
                column += columns;
                if is_row {
                    table.spans_rows |= spot.rows > 1;
                    plan.take(&spot, spots.len());
                }
                spots.push(spot);
            }
        }
        let style = &self.nodes[id].computed;
        // Columns that no cell stands in count as well.
        let count = plan
            .columns
            .max(style.layout.grid_template_columns.len())
            .max(1);
        for (index, spot) in spots.iter_mut().enumerate().filter(|(_, s)| s.whole) {
            (spot.columns, spot.rows) = (count, 1);
            plan.take(spot, index);
        }
        table.size = (plan.taken.len(), count);
        let given: Vec<Given> = (0..spots.len())
            .map(|index| Given {
                column: spots[index].column,
                row: spots[index].row,
                columns: spots[index].columns,
                rows: spots[index].rows,
                edges: meet(style, &plan, &spots, index),
                align: style.layout.align_items,
                whole: spots[index].whole,
            })
            .collect();
        let changed_cells = self
            .tables
            .tables
            .get(&id)
            .is_none_or(|old| old.cells != table.cells);
        self.tables.tables.insert(id, table);
        if changed_cells {
            self.invalidate_layout(id);
        }
        let mut changed = false;
        for (spot, given) in spots.iter().zip(given) {
            let Some(cell) = self.tables.cells.get_mut(&spot.id) else {
                continue;
            };
            if cell.given != Some(given) {
                cell.given = Some(given);
                self.mark_style(spot.id);
                changed = true;
            }
        }
        changed
    }
}

/// The borders of a cell in a table with lines. Two cells share the line between them: the later
/// one draws it, the wider of the two, unless the earlier one is held in view and has to take
/// its line along.
fn meet(table: &Computed, plan: &Plan, spots: &[Spot], index: usize) -> Option<[Edge; 4]> {
    let lines = table.paint.decor()?.cell_lines?;
    let (before, after) = match table.rtl {
        true => (RIGHT, LEFT),
        false => (LEFT, RIGHT),
    };
    let edge = |spot: &Spot, side: usize| match spot.asked.edges[side] {
        own if own.0 > 0.0 => own,
        _ => (lines.width, Some(lines.color)),
    };
    let around = borders(table);
    let gap = table.layout.gap;
    let apart = [gap.height, gap.width].map(|gap| pixels(gap.into_raw()) > 0.0);
    let spot = &spots[index];
    let (rows, columns) = (
        spot.row..spot.row + spot.rows,
        spot.column..spot.column + spot.columns,
    );
    let mut edges = [(0.0, None); 4];
    for (side, opposite, down, back) in [
        (TOP, BOTTOM, true, true),
        (BOTTOM, TOP, true, false),
        (before, after, false, true),
        (after, before, false, false),
    ] {
        let own = edge(spot, side);
        let (from, to, end) = match down {
            true => (rows.start, rows.end, plan.taken.len()),
            false => (columns.start, columns.end, plan.columns),
        };
        let outside = if back { from == 0 } else { to >= end };
        if outside {
            // The border of the table is this line, if it has one.
            if around[side].0 <= 0.0 || pixels(padding(table, side)) > 0.0 {
                edges[side] = own;
            }
            continue;
        }
        if apart[usize::from(!down)] {
            edges[side] = own;
            continue;
        }
        let line = if back { from - 1 } else { to };
        let beside = match down {
            true => plan.beside(columns.clone().map(|column| (line, column))),
            false => plan.beside(rows.clone().map(|row| (row, line))),
        };
        let keeps = |spot: &Spot| if down { spot.held } else { spot.asked.sticks };
        let mine = match (beside.is_empty(), back) {
            (true, _) => true,
            (false, true) => !beside.iter().all(|&other| keeps(&spots[other])),
            (false, false) => keeps(spot),
        };
        if mine {
            edges[side] = beside
                .iter()
                .map(|&other| edge(&spots[other], opposite))
                .fold(
                    own,
                    |most, other| if other.0 > most.0 { other } else { most },
                );
        }
    }
    Some(edges)
}

fn padding(style: &Computed, side: usize) -> ts::CompactLength {
    let padding = style.layout.padding;
    match side {
        TOP => padding.top,
        RIGHT => padding.right,
        BOTTOM => padding.bottom,
        _ => padding.left,
    }
    .into_raw()
}
